//! newrocket desktop app: open an OpenRocket design, run the survival check
//! and show the 3D heat and stress maps with the report.
//!
//! The window is a web page (`app/src`); these commands are its link to
//! the physics core.

// No console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use nr_core::check::{self, CheckOptions};
use nr_core::design::Design;
use nr_core::materials::{Aliases, Library};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::Manager;

/// The materials library and name rules, loaded once.
struct Materials {
    dir: PathBuf,
    lib: Library,
    aliases: Aliases,
}

type State = Arc<Materials>;

#[derive(Serialize)]
struct PartInfo {
    index: usize,
    name: String,
    kind: String,
    depth: usize,
    stage: usize,
    /// Material named in the design file.
    material: Option<String>,
    /// Library material it resolves to, if any.
    library_id: Option<String>,
}

#[derive(Serialize)]
struct SimulationInfo {
    index: usize,
    name: String,
    max_mach: Option<f64>,
    apogee: Option<f64>,
    /// OpenRocket stored flight data for it (otherwise we fly it).
    has_data: bool,
}

#[derive(Serialize)]
struct DesignInfo {
    path: String,
    name: String,
    designer: Option<String>,
    length: f64,
    max_diameter: f64,
    parts: Vec<PartInfo>,
    simulations: Vec<SimulationInfo>,
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct MaterialInfo {
    id: String,
    name: String,
    category: String,
    description: Option<String>,
}

#[derive(Serialize)]
struct CheckReply {
    /// The self-contained 3D viewer page.
    viewer: String,
    report: nr_core::report::Report,
    /// Full results, as `nr check --json` writes them.
    results: serde_json::Value,
    notes: Vec<String>,
}

fn read(path: &str) -> Result<(Design, Vec<String>), String> {
    let mut design = nr_core::ork::read_file(Path::new(path)).map_err(|e| e.to_string())?;
    let notes = nr_core::motordb::fill_missing(&mut design, &[]);
    Ok((design, notes))
}

fn info(path: &str, design: &Design, m: &Materials) -> DesignInfo {
    let parts = design
        .components
        .iter()
        .enumerate()
        .map(|(index, c)| {
            let mut depth = 0;
            let mut p = c.parent;
            while let Some(i) = p {
                depth += 1;
                p = design.components[i].parent;
            }
            let material = c.material.as_ref().map(|x| x.name.clone());
            PartInfo {
                index,
                name: c.name.clone(),
                kind: c.kind.clone(),
                depth,
                stage: c.stage,
                library_id: m
                    .aliases
                    .resolve_part(&c.name, material.as_deref())
                    .map(str::to_string),
                material,
            }
        })
        .collect();
    let simulations = design
        .simulations
        .iter()
        .enumerate()
        .map(|(index, s)| SimulationInfo {
            index,
            name: s.name.clone(),
            max_mach: s.summary.get("maxmach").copied(),
            apogee: s.summary.get("maxaltitude").copied(),
            has_data: s.branches.first().is_some_and(|b| !b.is_empty()),
        })
        .collect();
    DesignInfo {
        path: path.to_string(),
        name: design.name.clone(),
        designer: design.designer.clone(),
        length: design.length(),
        max_diameter: 2.0 * design.max_radius(),
        parts,
        simulations,
        warnings: design.warnings.clone(),
    }
}

#[tauri::command]
fn open_design(path: String, state: tauri::State<State>) -> Result<DesignInfo, String> {
    let (design, _) = read(&path)?;
    Ok(info(&path, &design, &state))
}

#[tauri::command]
fn library(state: tauri::State<State>) -> Vec<MaterialInfo> {
    state
        .lib
        .materials
        .values()
        .map(|m| MaterialInfo {
            id: m.id.clone(),
            name: m.name.clone(),
            category: m.category.clone(),
            description: m.description.clone(),
        })
        .collect()
}

/// A design named on the command line (`nr-app rocket.ork`, or "Open with").
#[tauri::command]
fn startup_file() -> Option<String> {
    std::env::args()
        .skip(1)
        .find(|a| !a.starts_with('-') && Path::new(a).is_file())
}

#[tauri::command]
fn materials_dir(state: tauri::State<State>) -> String {
    state.dir.display().to_string()
}

/// Run the check off the UI thread: with FE models it takes a minute.
#[tauri::command]
async fn run_check(
    path: String,
    options: CheckOptions,
    state: tauri::State<'_, State>,
) -> Result<CheckReply, String> {
    let m = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let (mut design, motor_notes) = read(&path)?;
        let mut options = options;
        options.notes.extend(
            motor_notes
                .iter()
                .filter(|n| n.contains("thrust curve from"))
                .cloned(),
        );
        let out = check::run(&mut design, &m.lib, &m.aliases, &options)?;
        let viewer = nr_core::viewer::render(
            &design,
            &out.report,
            &out.heating,
            out.strength.as_ref(),
            options.fs,
        );
        let mut notes = motor_notes;
        notes.extend(out.sim_notes.iter().cloned());
        Ok(CheckReply {
            viewer,
            results: out.to_json(),
            report: out.report,
            notes,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Where the materials library is: `NR_MATERIALS`, then the copy bundled
/// with the app, then the repository's (when run from a checkout).
fn find_materials(app: &tauri::App) -> Result<PathBuf, String> {
    let mut tried = Vec::new();
    let candidates = std::env::var("NR_MATERIALS")
        .ok()
        .map(PathBuf::from)
        .into_iter()
        .chain(app.path().resource_dir().ok().map(|d| d.join("materials")))
        .chain([Path::new(env!("CARGO_MANIFEST_DIR")).join("../../materials")]);
    for d in candidates {
        if d.join("library").is_dir() {
            return Ok(d);
        }
        tried.push(d.display().to_string());
    }
    Err(format!(
        "materials library not found (tried {})",
        tried.join(", ")
    ))
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = find_materials(app)?;
            let lib = Library::load_dir(&dir.join("library")).map_err(|e| e.to_string())?;
            let aliases = Aliases::load(&dir.join("aliases.toml")).map_err(|e| e.to_string())?;
            app.manage::<State>(Arc::new(Materials { dir, lib, aliases }));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            open_design,
            library,
            materials_dir,
            startup_file,
            run_check
        ])
        .run(tauri::generate_context!())
        .expect("error while running newrocket");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_design_lists_parts_flights_and_materials() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let m = Materials {
            lib: Library::load_dir(&root.join("materials/library")).unwrap(),
            aliases: Aliases::load(&root.join("materials/aliases.toml")).unwrap(),
            dir: root.join("materials"),
        };
        let path = root.join("validation/openrocket/examples/Dual parachute deployment.ork");
        let path = path.to_str().unwrap();
        let (design, _) = read(path).unwrap();
        let i = info(path, &design, &m);
        assert_eq!(i.parts.len(), 18);
        assert_eq!(i.simulations.len(), 6);
        let nose = &i.parts[0];
        assert_eq!(nose.kind, "nosecone");
        assert_eq!(nose.library_id.as_deref(), Some("generic-glass-epoxy"));
        assert!(i.parts.iter().any(|p| p.depth == 2));
        // The check the Run button makes, with a material picked for the fins.
        let (mut d, _) = read(path).unwrap();
        let opts = CheckOptions {
            sim: Some(2),
            assign: vec![("Trapezoidal fin set".into(), "al-6061-t6".into())],
            ..Default::default()
        };
        let out = check::run(&mut d, &m.lib, &m.aliases, &opts).unwrap();
        let fins = out
            .report
            .parts
            .iter()
            .find(|p| p.name == "Trapezoidal fin set")
            .unwrap();
        assert_eq!(fins.library_id.as_deref(), Some("al-6061-t6"));
        let page =
            nr_core::viewer::render(&d, &out.report, &out.heating, out.strength.as_ref(), 1.5);
        assert!(page.contains("Trapezoidal fin set"));
    }
}
