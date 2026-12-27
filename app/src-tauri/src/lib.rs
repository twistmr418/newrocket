//! RocketCooker desktop app: open an OpenRocket design, run the survival check
//! and show the 3D heat and stress maps with the report.
//!
//! The window is a web page (`app/src`); these commands are its link to
//! the physics core.

use nr_core::check::{self, CheckOptions};
use nr_core::design::{Design, FlightBranch};
use nr_core::materials::{Aliases, Library};
use nr_core::orkedit::OrkFile;
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
#[cfg(feature = "desktop")]
use tauri::Manager;

mod matlib;
mod thrustcurve;
// The browser build (WebAssembly) has no Tauri and no ureq: small stand-ins
// with the same names keep the commands below unchanged.
#[cfg(not(feature = "desktop"))]
mod web_shim;
#[cfg(not(feature = "desktop"))]
use web_shim::tauri;
#[cfg(not(feature = "desktop"))]
pub mod web;

/// The materials library (bundled plus the user's own) and name rules.
pub(crate) struct Materials {
    dir: PathBuf,
    lib: Library,
    aliases: Aliases,
    /// Where the user's own materials live, and which ids are theirs.
    user_dir: Option<PathBuf>,
    user_ids: std::collections::BTreeSet<String>,
    /// User material files that failed to load, with the reason.
    user_errors: Vec<String>,
}

/// The open design, with undo and redo.
struct Session {
    path: PathBuf,
    /// The `.ork` being edited; `None` for a RocketCooker design file, which
    /// is checked here and edited in a text editor.
    file: Option<OrkFile>,
    design: Design,
    undo: Vec<OrkFile>,
    redo: Vec<OrkFile>,
    dirty: bool,
    /// Flights the user imported from CSV, kept across edits.
    imported: Vec<nr_core::design::Simulation>,
    /// Counts design changes, so a check's data sheet is kept only for the
    /// design it checked.
    revision: u64,
    /// The data sheet of the last check of this revision of the design.
    datasheet: Option<(u64, String)>,
}

impl Session {
    /// Puts a freshly read design in place, with the imported flights.
    fn set_design(&mut self, mut d: Design) {
        d.simulations.extend(self.imported.iter().cloned());
        self.design = d;
        self.revision += 1;
    }
}

struct AppState {
    materials: std::sync::RwLock<Arc<Materials>>,
    session: Mutex<Option<Session>>,
    /// Folder of Python plugins run after each check.
    plugin_dir: Option<PathBuf>,
    /// Set to stop a running optimization.
    stop_optimizer: Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Serialize)]
struct PartInfo {
    index: usize,
    id: String,
    name: String,
    kind: String,
    depth: usize,
    stage: usize,
    /// Material named in the design file.
    material: Option<String>,
    /// Library material it resolves to, if any.
    library_id: Option<String>,
    /// Editable properties as (OpenRocket element name, value as written).
    properties: Vec<(String, String)>,
    mass: f64,
    /// How the part is placed: (method, offset in m), as written.
    position: Option<(String, f64)>,
    /// The motor in this mount for the default configuration.
    motor: Option<String>,
    /// The motor in this mount for each flight configuration, by its id.
    motors: std::collections::BTreeMap<String, String>,
    /// A fin set's outline (m): root leading edge (0, 0) round to the root
    /// trailing edge, y outward.
    fin_points: Option<Vec<[f64; 2]>>,
    /// The fins sit on a tube of this radius (m), for drawing the body.
    fin_body_radius: Option<f64>,
    /// For a part imported from CAD: the STEP file and the CAD axis along
    /// the rocket.
    step: Option<(String, String)>,
    /// A parachute's shroud-line material, as written.
    line_material: Option<String>,
    /// The mass and drag overrides also stand for the parts inside.
    mass_covers_inside: bool,
    cd_covers_inside: bool,
}

#[derive(Serialize)]
struct SimulationInfo {
    index: usize,
    name: String,
    max_mach: Option<f64>,
    apogee: Option<f64>,
    /// The flight configuration (motors per mount) it flies.
    config: Option<String>,
    /// OpenRocket stored flight data for it (otherwise we fly it).
    has_data: bool,
    /// In-flight control: air-start, stop, roll control and scripts.
    extensions: Vec<nr_core::design::Extension>,
}

/// Everything the window shows about the open design.
#[derive(Serialize)]
struct Workspace {
    path: String,
    file_name: String,
    name: String,
    designer: Option<String>,
    length: f64,
    max_diameter: f64,
    parts: Vec<PartInfo>,
    simulations: Vec<SimulationInfo>,
    stability: nr_core::stability::Stability,
    /// Shapes for the 3D scene (see `nr_core::viewer::geometry`).
    geometry: Value,
    warnings: Vec<String>,
    dirty: bool,
    can_undo: bool,
    can_redo: bool,
    /// Parts can be edited here (an `.ork`), not only checked.
    editable: bool,
    /// Not saved anywhere yet (a new rocket).
    untitled: bool,
    /// Stages, for adding nose cones, body tubes and transitions.
    stages: Vec<StageInfo>,
    /// Hardware presets for mass components: (name, kg).
    hardware: Vec<(String, f64)>,
    /// Launch site of the first simulation (all are set together).
    launch: nr_core::orkedit::LaunchSite,
    /// The configuration flown when no flight is picked.
    default_config: Option<String>,
}

#[derive(Serialize)]
struct StageInfo {
    id: String,
    name: String,
    /// When it drops away (OpenRocket's event name) and the delay, s.
    separation: Option<(String, f64)>,
    /// A side-booster set (strapped on) rather than a stage below.
    parallel: bool,
}

#[derive(Serialize)]
pub(crate) struct MaterialInfo {
    id: String,
    name: String,
    category: String,
    description: Option<String>,
    density: Option<f64>,
    /// Rated breaking load, N (cords, lines, eye bolts).
    breaking_load: Option<f64>,
    /// Added by the user (editable), not from the bundled library.
    user: bool,
}

#[derive(Serialize)]
struct CheckReply {
    /// Per-part results for the 3D scene (see `nr_core::viewer::data`).
    scene: Value,
    report: nr_core::report::Report,
    /// The flight that was checked, for the replay.
    flight: Value,
    notes: Vec<String>,
    /// What each plugin did.
    plugins: Vec<nr_core::plugin::PluginRun>,
}

fn aliases(m: &Materials) -> Aliases {
    let mut a = m.aliases.clone();
    a.know_library(&m.lib);
    a
}

fn load(file: &OrkFile) -> Result<Design, String> {
    let mut design = file.design().map_err(|e| e.to_string())?;
    thrustcurve::fill(&mut design);
    Ok(design)
}

fn workspace(s: &Session, m: &Materials) -> Workspace {
    let design = &s.design;
    let al = aliases(m);
    let file = s.file.as_ref().map(OrkFile::without_flights);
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
                id: c.id.clone(),
                name: c.name.clone(),
                kind: c.kind.clone(),
                depth,
                stage: c.stage,
                library_id: al
                    .resolve_part(&c.name, material.as_deref())
                    .map(str::to_string),
                material,
                properties: file
                    .as_ref()
                    .and_then(|f| f.properties(&c.id).ok())
                    .unwrap_or_default(),
                mass: c.mass,
                position: file.as_ref().and_then(|f| f.position(&c.id)),
                motor: design
                    .motor_mounts
                    .iter()
                    .find(|m| m.component == index)
                    .and_then(|m| {
                        design
                            .default_config
                            .as_ref()
                            .and_then(|c| m.motors.get(c))
                            .or_else(|| m.motors.values().next())
                    })
                    .map(|mm| {
                        format!("{} {}", mm.manufacturer, mm.designation)
                            .trim()
                            .to_string()
                    }),
                motors: design
                    .motor_mounts
                    .iter()
                    .find(|m| m.component == index)
                    .map(|m| {
                        m.motors
                            .iter()
                            .map(|(k, mm)| {
                                let t = format!("{} {}", mm.manufacturer, mm.designation);
                                (k.clone(), t.trim().to_string())
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                fin_points: match &c.geometry {
                    nr_core::design::Geometry::FinSet { shape, .. } => {
                        Some(nr_core::viewer::fin_outline(shape))
                    }
                    _ => None,
                },
                fin_body_radius: c.parent.and_then(|p| match design.components[p].geometry {
                    nr_core::design::Geometry::Tube { outer_radius, .. } => Some(outer_radius),
                    _ => None,
                }),
                step: file.as_ref().and_then(|f| f.step_source(&c.id)),
                mass_covers_inside: c.overrides_children,
                cd_covers_inside: c.cd_override_children,
                line_material: (c.kind == "parachute")
                    .then(|| {
                        file.as_ref()
                            .and_then(|f| f.child_text(&c.id, "linematerial"))
                    })
                    .flatten(),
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
            config: s.motor_config.clone(),
            has_data: s.branches.first().is_some_and(|b| !b.is_empty()),
            extensions: s.extensions.clone(),
        })
        .collect();
    Workspace {
        path: s.path.display().to_string(),
        file_name: s
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        name: design.name.clone(),
        designer: design.designer.clone(),
        length: design.length(),
        max_diameter: 2.0 * design.max_radius(),
        parts,
        simulations,
        stability: nr_core::stability::at_launch(design, None, 0.3),
        geometry: nr_core::viewer::geometry(design, Some(&al)),
        untitled: s.path.as_os_str().is_empty(),
        stages: design
            .stages
            .iter()
            .map(|st| StageInfo {
                id: st.id.clone(),
                name: st.name.clone(),
                separation: st.separation.as_ref().map(|e| {
                    let d = e.get(design.default_config.as_deref());
                    (d.event.clone(), d.delay)
                }),
                parallel: st.parallel_to.is_some(),
            })
            .collect(),
        launch: nr_core::orkedit::LaunchSite::of(design.simulations.first()),
        default_config: design.default_config.clone(),
        hardware: nr_core::orkbuild::HARDWARE
            .iter()
            .map(|h| (h.0.to_string(), h.1))
            .collect(),
        warnings: design.warnings.clone(),
        dirty: s.dirty,
        can_undo: !s.undo.is_empty(),
        editable: s.file.is_some(),
        can_redo: !s.redo.is_empty(),
    }
}

pub(crate) type St<'a> = tauri::State<'a, AppState>;

/// The current materials (replaced when the user adds or removes one).
pub(crate) fn mats(state: &St) -> Arc<Materials> {
    Arc::clone(&state.materials.read().expect("materials lock"))
}

fn with_session<T>(
    state: &St,
    f: impl FnOnce(&mut Session, &Materials) -> Result<T, String>,
) -> Result<T, String> {
    let mut guard = state.session.lock().map_err(|e| e.to_string())?;
    let s = guard.as_mut().ok_or("no design is open")?;
    let m = mats(state);
    f(s, &m)
}

const NOT_EDITABLE: &str =
    "This is a RocketCooker design file: edit it in a text editor, or open the .ork to edit it here.";

fn cur_mut(s: &mut Session) -> Result<&mut OrkFile, String> {
    s.file.as_mut().ok_or_else(|| NOT_EDITABLE.to_string())
}

/// Apply an edit with undo: keep the old file, re-read the design.
fn edit(
    state: &St,
    f: impl FnOnce(&mut OrkFile, &Materials) -> Result<(), String>,
) -> Result<Workspace, String> {
    with_session(state, |s, m| {
        let cur = s.file.as_ref().ok_or(NOT_EDITABLE)?;
        let mut next = cur.clone();
        f(&mut next, m)?;
        let design = load(&next)?;
        let old = std::mem::replace(cur_mut(s)?, next);
        s.undo.push(old);
        s.redo.clear();
        s.set_design(design);
        s.dirty = true;
        Ok(workspace(s, m))
    })
}

/// Adds thrust curves (.eng, .rse, OpenRocket's motors.db) the user picked,
/// and gives the open design's motors their curves.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn add_motor_files(paths: Vec<String>, state: St<'_>) -> Result<Workspace, String> {
    thrustcurve::add_files(&paths)?;
    with_session(&state, |s, m| {
        s.design.warnings.retain(|w| !w.contains("thrust curve"));
        thrustcurve::fill(&mut s.design);
        Ok(workspace(s, m))
    })
}

/// A flight exported as CSV (OpenRocket's export, with its "#" header
/// comments), as a simulation of `design` named after the file.
fn imported_flight(design: &Design, p: &Path) -> Result<nr_core::design::Simulation, String> {
    let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let mut branch =
        nr_core::flightcsv::parse(&text).map_err(|e| format!("{}: {e}", p.display()))?;
    if branch.name.is_empty() {
        branch.name = "Sustainer".into();
    }
    let col_max = |n: &str| {
        branch
            .column(n)
            .map(|c| {
                c.iter()
                    .cloned()
                    .filter(|v| v.is_finite())
                    .fold(f64::NAN, f64::max)
            })
            .filter(|v| v.is_finite())
    };
    let mut summary = std::collections::BTreeMap::new();
    for (key, col) in [
        ("maxaltitude", "altitude"),
        ("maxmach", "mach_number"),
        ("maxvelocity", "velocity_total"),
    ] {
        if let Some(v) = col_max(col) {
            summary.insert(key.to_string(), v);
        }
    }
    Ok(nr_core::design::Simulation {
        name: format!(
            "Imported: {}",
            p.file_stem().unwrap_or_default().to_string_lossy()
        ),
        motor_config: design.default_config.clone(),
        summary,
        branches: vec![branch],
        ..Default::default()
    })
}

/// Adds a flight from CSV as one more flight to check along (the last in
/// the workspace's list), kept across edits.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn import_flight_csv(path: String, state: St<'_>) -> Result<Workspace, String> {
    with_session(&state, |s, m| {
        let sim = imported_flight(&s.design, Path::new(&path))?;
        s.imported.push(sim.clone());
        s.design.simulations.push(sim);
        Ok(workspace(s, m))
    })
}

fn is_rocksim(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("rkt"))
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn open_design(path: String, state: St<'_>) -> Result<Workspace, String> {
    let (file, design) = if nr_core::designfile::is_design_file(Path::new(&path)) {
        let mut d = nr_core::designfile::read_path(Path::new(&path))?;
        thrustcurve::fill(&mut d);
        (None, d)
    } else if is_rocksim(Path::new(&path)) {
        // A RockSim design opens as an OpenRocket design (Save writes a .ork).
        let rkt = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
        let (xml, warnings) = nr_core::rocksim::to_ork_xml(&String::from_utf8_lossy(&rkt))?;
        let file = OrkFile::open(xml.as_bytes()).map_err(|e| e.to_string())?;
        let mut design = load(&file)?;
        design.warnings.extend(warnings);
        (Some(file), design)
    } else {
        let file = OrkFile::open_path(Path::new(&path)).map_err(|e| e.to_string())?;
        let design = load(&file)?;
        (Some(file), design)
    };
    let s = Session {
        path: PathBuf::from(&path),
        file,
        design,
        undo: Vec::new(),
        redo: Vec::new(),
        dirty: false,
        imported: Vec::new(),
        revision: 0,
        datasheet: None,
    };
    let w = workspace(&s, &mats(&state));
    *state.session.lock().map_err(|e| e.to_string())? = Some(s);
    Ok(w)
}

/// A new rocket from the starter design, not yet saved anywhere.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn new_design(name: Option<String>, state: St<'_>) -> Result<Workspace, String> {
    let file = OrkFile::new_rocket(name.as_deref().unwrap_or("New rocket"));
    let design = load(&file)?;
    let s = Session {
        path: PathBuf::new(),
        file: Some(file),
        design,
        undo: Vec::new(),
        redo: Vec::new(),
        dirty: true,
        imported: Vec::new(),
        revision: 0,
        datasheet: None,
    };
    let w = workspace(&s, &mats(&state));
    *state.session.lock().map_err(|e| e.to_string())? = Some(s);
    Ok(w)
}

/// A decal image stored in the open design file.
#[cfg_attr(feature = "desktop", tauri::command)]
fn decal_image(name: String, state: St) -> Result<tauri::ipc::Response, String> {
    with_session(&state, |s, _| {
        let f = s.file.as_ref().ok_or(NOT_EDITABLE)?;
        f.entry(&name)
            .map(|b| tauri::ipc::Response::new(b.to_vec()))
            .ok_or_else(|| format!("the design file has no image {name}"))
    })
}

/// Sets a part's paint, shine and decal placement.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn set_appearance(
    id: String,
    appearance: Option<nr_core::design::Appearance>,
    state: St<'_>,
) -> Result<Workspace, String> {
    edit(&state, |f, _| match &appearance {
        Some(a) => f.set_appearance(&id, a),
        None => f.unset_appearance(&id),
    })
}

/// Puts an image file on a part as its decal, stored in the design file.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn add_decal(id: String, path: String, state: St<'_>) -> Result<Workspace, String> {
    let bytes = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
    let file = Path::new(&path)
        .file_name()
        .map(|n| n.to_string_lossy().replace(['/', '\\'], "_"))
        .unwrap_or_else(|| "decal.png".into());
    let name = format!("decals/{file}");
    edit(&state, |f, _| {
        let design = f.design().map_err(|e| e.to_string())?;
        let paint = design
            .components
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.appearance.as_ref())
            .map_or([255, 255, 255, 255], |a| a.paint);
        let shine = design
            .components
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.appearance.as_ref())
            .map_or(0.3, |a| a.shine);
        f.add_entry(&name, bytes);
        f.set_appearance(
            &id,
            &nr_core::design::Appearance {
                paint,
                shine,
                decal: Some(nr_core::design::Decal {
                    image: name.clone(),
                    rotation: 0.0,
                    edge: "STICKER".into(),
                    center: [0.0, 0.0],
                    offset: [0.0, 0.0],
                    scale: [1.0, 1.0],
                }),
            },
        )
    })
}

/// The bytes of a STEP file, meshed in the window by OpenCascade.
#[cfg_attr(feature = "desktop", tauri::command)]
fn read_step(path: String) -> Result<tauri::ipc::Response, String> {
    let bytes = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Adds a part imported from a STEP file, measured in the window.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn add_step_part(
    parent: String,
    name: String,
    part: nr_core::orkbuild::StepPart,
    state: St<'_>,
) -> Result<Workspace, String> {
    edit(&state, |f, _| {
        f.add_step_part(&parent, &name, &part).map(|_| ())
    })
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn add_part(
    parent: String,
    kind: String,
    label: Option<String>,
    state: St<'_>,
) -> Result<Workspace, String> {
    edit(&state, |f, _| {
        f.add_part(&parent, &kind, label.as_deref()).map(|_| ())
    })
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn remove_part(id: String, state: St<'_>) -> Result<Workspace, String> {
    edit(&state, |f, _| f.remove_part(&id))
}

/// Moves a part one place forward (-1) or aft (1) among its siblings.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn move_part(id: String, dir: i32, state: St<'_>) -> Result<Workspace, String> {
    edit(&state, |f, _| f.move_part(&id, dir))
}

/// Puts a part back to its recommended size for the tube it sits in.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn reset_size(id: String, state: St<'_>) -> Result<Workspace, String> {
    edit(&state, |f, _| f.reset_size(&id))
}

/// Through-the-wall fin tabs to the motor mount, on or off.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn set_fin_tabs(id: String, on: bool, state: St<'_>) -> Result<Workspace, String> {
    edit(&state, |f, _| f.set_fin_tabs(&id, on))
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn place_part(
    id: String,
    method: String,
    offset: f64,
    state: St<'_>,
) -> Result<Workspace, String> {
    edit(&state, |f, _| f.set_position(&id, &method, offset))
}

/// Motors matching `query` (a designation like "I211", or an impulse
/// class like "H"), from this computer and ThrustCurve.org.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn search_motors(
    query: String,
    diameter: Option<f64>,
    online: Option<bool>,
) -> Result<thrustcurve::MotorSearch, String> {
    tauri::async_runtime::spawn_blocking(move || {
        thrustcurve::find_motors(&query, diameter, online.unwrap_or(true))
    })
    .await
    .map_err(|e| e.to_string())
}

/// Puts a motor in a mount and fetches its thrust curve if needed. With
/// `best_of`, the ejection delay is the one of those that fires nearest
/// apogee in this flight (OpenRocket's optimum delay); `coast` in the
/// reply is the time from burnout to apogee it was picked for.
#[cfg_attr(feature = "desktop", tauri::command)]
#[allow(clippy::too_many_arguments)]
async fn set_motor(
    mount: String,
    manufacturer: String,
    designation: String,
    diameter: f64,
    length: f64,
    delay: Option<f64>,
    config: Option<String>,
    best_of: Option<Vec<f64>>,
    state: St<'_>,
) -> Result<MotorSet, String> {
    let mut coast = None;
    let mut chosen = delay;
    let w = edit(&state, |f, _| {
        let put = |f: &mut OrkFile, d: Option<f64>| {
            f.set_motor_in(
                &mount,
                &manufacturer,
                &designation,
                diameter,
                length,
                d,
                config.as_deref(),
            )
        };
        put(f, delay)?;
        let Some(choices) = best_of.filter(|c| !c.is_empty()) else {
            return Ok(());
        };
        let design = load(f)?;
        let cfg = config.clone().or_else(|| design.default_config.clone());
        let opts = design
            .simulations
            .iter()
            .find(|s| s.motor_config == cfg)
            .map(nr_core::sim::SimOptions::from_simulation)
            .unwrap_or_else(|| nr_core::sim::SimOptions {
                config: cfg.clone(),
                ..Default::default()
            });
        // A motor without a curve can't be flown: keep the asked delay.
        if let Ok(c) = nr_core::sim::coast_to_apogee(&design, &opts, &mount) {
            coast = Some(c);
            chosen = nr_core::sim::closest_delay(&choices, c);
            put(f, chosen)?;
        }
        Ok(())
    })?;
    Ok(MotorSet {
        workspace: w,
        coast,
        delay: chosen,
    })
}

#[derive(Serialize)]
struct MotorSet {
    workspace: Workspace,
    coast: Option<f64>,
    delay: Option<f64>,
}

#[derive(Serialize)]
struct CatalogueItem {
    index: usize,
    kind: String,
    manufacturer: String,
    part_number: String,
    description: String,
    material: Option<String>,
    diameter: Option<f64>,
    inside_diameter: Option<f64>,
    length: Option<f64>,
    mass: Option<f64>,
}

/// Catalogue parts that fit a design part, closest in size first, filtered
/// by words in the maker, part number or description.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn catalogue(id: String, query: String, state: St<'_>) -> Result<Value, String> {
    let (kind, size) = with_session(&state, |s, _| {
        let f = s.file.as_ref().ok_or(NOT_EDITABLE)?;
        let c = s
            .design
            .components
            .iter()
            .find(|c| c.id == id)
            .ok_or("no such part")?;
        let props = f.properties(&id).unwrap_or_default();
        let size = ["radius", "outerradius", "aftradius", "diameter"]
            .iter()
            .find_map(|k| props.iter().find(|p| p.0 == *k))
            .and_then(|(k, v)| {
                let n: f64 = v.trim_start_matches("auto").trim().parse().ok()?;
                Some(if k == "diameter" { n } else { 2.0 * n })
            });
        Ok((c.kind.clone(), size))
    })?;
    let words: Vec<String> = query.split_whitespace().map(|w| w.to_lowercase()).collect();
    let all = nr_core::presets::catalogue();
    let mut hits: Vec<(f64, usize)> = all
        .iter()
        .enumerate()
        .filter(|(_, p)| p.fits_kind(&kind))
        .filter(|(_, p)| {
            let hay =
                format!("{} {} {}", p.manufacturer, p.part_number, p.description).to_lowercase();
            words.iter().all(|w| hay.contains(w))
        })
        .map(|(i, p)| {
            let d = match (size, p.diameter()) {
                (Some(s), Some(d)) => (d - s).abs() / s.max(1e-3),
                _ => 1e3,
            };
            (d, i)
        })
        .collect();
    let total = hits.len();
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    let items: Vec<CatalogueItem> = hits
        .into_iter()
        .take(200)
        .map(|(_, i)| {
            let p = &all[i];
            CatalogueItem {
                index: i,
                kind: p.kind.clone(),
                manufacturer: p.manufacturer.clone(),
                part_number: p.part_number.clone(),
                description: p.description.clone(),
                material: p.material.as_ref().map(|m| m.0.clone()),
                diameter: p.diameter(),
                inside_diameter: p.get("insidediameter"),
                length: p.get("length"),
                mass: p.get("mass"),
            }
        })
        .collect();
    Ok(serde_json::json!({ "kind": kind, "size": size, "total": total, "items": items }))
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn apply_preset(id: String, index: usize, state: St<'_>) -> Result<Workspace, String> {
    let p = nr_core::presets::catalogue()
        .get(index)
        .ok_or("no such catalogue part")?;
    edit(&state, |f, _| f.apply_preset(&id, p))
}

/// Gives a fin set a freeform outline (converting trapezoidal and
/// elliptical fins).
#[cfg_attr(feature = "desktop", tauri::command)]
async fn set_fin_points(
    id: String,
    points: Vec<[f64; 2]>,
    state: St<'_>,
) -> Result<Workspace, String> {
    edit(&state, |f, _| f.set_fin_points(&id, &points))
}

/// Adds a flight (a simulation with its own motors), copied from flight
/// `from`.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn add_flight(name: String, from: usize, state: St<'_>) -> Result<Workspace, String> {
    edit(&state, |f, _| f.add_flight(&name, from).map(|_| ()))
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn rename_flight(index: usize, name: String, state: St<'_>) -> Result<Workspace, String> {
    edit(&state, |f, _| f.rename_flight(index, &name))
}

/// Sets how a flight is controlled in the air (see `nr_core::control`).
#[cfg_attr(feature = "desktop", tauri::command)]
async fn set_flight_control(
    index: usize,
    extensions: Vec<nr_core::design::Extension>,
    state: St<'_>,
) -> Result<Workspace, String> {
    edit(&state, |f, _| f.set_extensions(index, &extensions))
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn remove_flight(index: usize, state: St<'_>) -> Result<Workspace, String> {
    edit(&state, |f, _| f.remove_flight(index))
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn edit_part(
    id: String,
    property: String,
    value: String,
    state: St<'_>,
) -> Result<Workspace, String> {
    edit(&state, |f, _| f.set(&id, &property, &value))
}

/// Each part's lift and the rocket's drag against Mach, as OpenRocket's
/// component analysis.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn component_analysis(
    mach: f64,
    max_mach: Option<f64>,
    state: St<'_>,
) -> Result<nr_core::analysis::Analysis, String> {
    let design = with_session(&state, |s, _| Ok(s.design.clone()))?;
    Ok(nr_core::analysis::run(
        &design,
        mach.clamp(0.01, 5.0),
        max_mach.unwrap_or(2.0).clamp(0.3, 5.0),
    ))
}

/// A size or mass the optimizer can change.
#[derive(Serialize)]
struct Tunable {
    part: String,
    name: String,
    property: String,
    label: String,
    value: f64,
    /// A mass (kg) rather than a length (m).
    mass: bool,
}

/// The sizes and masses of the design the optimizer can change.
#[cfg_attr(feature = "desktop", tauri::command)]
fn tunables(state: St) -> Result<Vec<Tunable>, String> {
    with_session(&state, |s, _| {
        let f = s.file.as_ref().ok_or(NOT_EDITABLE)?;
        let mut out = Vec::new();
        for c in &s.design.components {
            let props: &[(&str, &str)] = match c.kind.as_str() {
                "nosecone" | "transition" => &[("length", "Length")],
                "bodytube" => &[("length", "Length")],
                "trapezoidfinset" => &[
                    ("height", "Fin span"),
                    ("rootchord", "Fin root chord"),
                    ("tipchord", "Fin tip chord"),
                    ("sweeplength", "Fin sweep"),
                ],
                "ellipticalfinset" => &[("height", "Fin span"), ("rootchord", "Fin root chord")],
                "tubefinset" => &[("length", "Tube fin length")],
                "masscomponent" => &[("mass", "Mass")],
                _ => &[],
            };
            let Ok(have) = f.properties(&c.id) else {
                continue;
            };
            for (p, label) in props {
                let Some(v) = have
                    .iter()
                    .find(|(k, _)| k == p)
                    .and_then(|(_, t)| t.parse::<f64>().ok())
                else {
                    continue;
                };
                out.push(Tunable {
                    part: c.id.clone(),
                    name: c.name.clone(),
                    property: p.to_string(),
                    label: label.to_string(),
                    value: v,
                    mass: *p == "mass",
                });
            }
        }
        Ok(out)
    })
}

/// Searches for the sizes and masses that best meet a flight goal within
/// the stability limits, keeping every part passing the check when asked.
/// Sends each trial as an `optimize-progress` event.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn optimize(
    options: nr_core::optimize::Options,
    app: tauri::AppHandle,
    state: St<'_>,
) -> Result<nr_core::optimize::Outcome, String> {
    use std::sync::atomic::Ordering;
    use tauri::Emitter;
    let m = mats(&state);
    let file = with_session(&state, |s, _| Ok(s.file.clone().ok_or(NOT_EDITABLE)?))?;
    let stop = state.stop_optimizer.clone();
    stop.store(false, Ordering::SeqCst);
    tauri::async_runtime::spawn_blocking(move || {
        let check = |d: &mut Design| {
            let o = CheckOptions {
                sim: Some(options.sim),
                simulate: false,
                fly_missing: false,
                ..Default::default()
            };
            let out = check::run(d, &m.lib, &m.aliases, &o)?;
            Ok(serde_json::to_value(out.report.status)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default())
        };
        let mut progress =
            |t: &nr_core::optimize::Trial, b: &nr_core::optimize::Trial, n: usize| {
                let _ = app.emit(
                    "optimize-progress",
                    serde_json::json!({ "trial": t, "best": b, "flights": n }),
                );
                !stop.load(Ordering::SeqCst)
            };
        nr_core::optimize::run(&file, &options, &load, &check, &mut progress).map(|(o, _)| o)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg_attr(feature = "desktop", tauri::command)]
fn stop_optimize(state: St) {
    state
        .stop_optimizer
        .store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Writes the optimizer's values into the design, as one undo step.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn apply_values(
    variables: Vec<nr_core::optimize::Variable>,
    values: Vec<f64>,
    state: St<'_>,
) -> Result<Workspace, String> {
    edit(&state, |f, _| {
        *f = nr_core::optimize::apply(f, &variables, &values)?;
        Ok(())
    })
}

/// Scales every size and position of the design (motors keep theirs).
#[cfg_attr(feature = "desktop", tauri::command)]
async fn scale_design(factor: f64, state: St<'_>) -> Result<Workspace, String> {
    edit(&state, |f, _| f.scale(factor))
}

/// Removes a property so the computed value applies again (a cleared
/// override, say).
#[cfg_attr(feature = "desktop", tauri::command)]
async fn clear_property(id: String, property: String, state: St<'_>) -> Result<Workspace, String> {
    edit(&state, |f, _| f.unset(&id, &property))
}

/// Whether a mass or drag override also stands for the parts inside.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn set_override_children(
    id: String,
    property: String,
    on: bool,
    state: St<'_>,
) -> Result<Workspace, String> {
    edit(&state, |f, _| f.set_override_children(&id, &property, on))
}

/// A name without its rating: a trailing "[library-id]" tag or "..., 500 lb".
fn unrated(name: &str) -> String {
    let mut n = name.trim().to_string();
    if n.ends_with(']') {
        if let Some(i) = n.rfind('[') {
            n.truncate(i);
        }
    }
    let lower = n.to_lowercase();
    for unit in [" lbs", " lbf", " lb"] {
        if lower.trim_end().ends_with(unit) {
            let body = n.trim_end()[..n.trim_end().len() - unit.len()].trim_end();
            if let Some(i) = body.rfind(|c: char| !(c.is_ascii_digit() || c == '.')) {
                if i + 1 < body.len() {
                    n = body[..=i].to_string();
                }
            }
            break;
        }
    }
    n.trim_end_matches([',', ' ']).trim().to_string()
}

/// Gives a cord, a parachute's shroud lines or a piece of recovery
/// hardware its rated strength: a rated library entry (`library_id`), or
/// a breaking load the user read off the label (`rating_lb`, pounds).
/// It is written where OpenRocket keeps the material (or, for hardware
/// stored as a mass, in the part's name), so it survives saving.
/// Sets the launch site, air and rail for every simulation of the design.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn set_launch_site(
    site: nr_core::orkedit::LaunchSite,
    state: St<'_>,
) -> Result<Workspace, String> {
    if !(site.altitude.is_finite() && (-500.0..9000.0).contains(&site.altitude)) {
        return Err("Give a site altitude between -500 and 9000 m.".into());
    }
    if site
        .temperature
        .is_some_and(|t| !(203.15..=343.15).contains(&t))
    {
        return Err("Give an air temperature between -70 and 70 °C.".into());
    }
    if !(site.wind_speed >= 0.0 && site.rod_length > 0.0 && (0.0..=45.0).contains(&site.rod_angle))
    {
        return Err(
            "Wind can't be negative, the rail needs a length and its angle is 0 to 45°.".into(),
        );
    }
    edit(&state, |f, _| f.set_launch_site(&site))
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn set_rating(
    id: String,
    library_id: Option<String>,
    rating_lb: Option<f64>,
    state: St<'_>,
) -> Result<Workspace, String> {
    edit(&state, |f, m| {
        let kind = {
            let d = f.design().map_err(|e| e.to_string())?;
            d.components
                .iter()
                .find(|c| c.id == id)
                .map(|c| (c.kind.clone(), c.name.clone()))
                .ok_or("no such part")?
        };
        let (element, current) = match kind.0.as_str() {
            "shockcord" => (
                "material",
                f.child_text(&id, "material").unwrap_or_default(),
            ),
            "parachute" => (
                "linematerial",
                f.child_text(&id, "linematerial").unwrap_or_default(),
            ),
            "masscomponent" | "nosecone" => ("name", kind.1.clone()),
            other => return Err(format!("a {other} has no rated strength")),
        };
        let new = match (&library_id, rating_lb) {
            (Some(lid), _) => {
                let mat = m
                    .lib
                    .get(lid)
                    .ok_or(format!("'{lid}' is not in the materials library"))?;
                if element == "name" {
                    format!("{} [{}]", unrated(&current), mat.id)
                } else {
                    format!("{} [{}]", mat.name, mat.id)
                }
            }
            (None, Some(lb)) if lb.is_finite() && lb > 0.0 => {
                let base = unrated(&current);
                let base = if base.is_empty() {
                    "Line".to_string()
                } else {
                    base
                };
                let lb = (lb * 10.0).round() / 10.0;
                if kind.0 == "nosecone" {
                    let base = base.trim_end_matches("held").trim_end_matches([',', ' ']);
                    format!("{base}, held {lb} lb")
                } else {
                    format!("{base}, {lb} lb")
                }
            }
            _ => return Err("give a rated library entry or a breaking load".into()),
        };
        if element == "name" {
            f.rename(&id, &new)
        } else {
            f.set_material_of(&id, element, &new, None)
        }
    })
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn rename_part(id: String, name: String, state: St<'_>) -> Result<Workspace, String> {
    edit(&state, |f, _| {
        // Keep a rated library tag ("... [eye-bolt-forged-1-4]") the app
        // shows without.
        let old = f
            .design()
            .ok()
            .and_then(|d| {
                d.components
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.name.clone())
            })
            .unwrap_or_default();
        let tag = old
            .trim()
            .strip_suffix(']')
            .and_then(|s| s.rsplit_once('['))
            .map(|(_, t)| format!(" [{t}]"));
        match tag {
            Some(t) if !name.trim().ends_with(']') => f.rename(&id, &format!("{}{t}", name.trim())),
            _ => f.rename(&id, &name),
        }
    })
}

/// Give a part a library material; it is written into the design as
/// "Name [id]" with the library density, so it survives saving.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn set_part_material(
    id: String,
    library_id: String,
    state: St<'_>,
) -> Result<Workspace, String> {
    edit(&state, |f, m| {
        let mat = m
            .lib
            .get(&library_id)
            .ok_or(format!("'{library_id}' is not in the materials library"))?;
        // Without a library density (generic laminates vary), the part
        // keeps the density in the file and only the material changes.
        let density = mat.property_at("density", 293.15).ok();
        f.set_material(&id, &format!("{} [{}]", mat.name, mat.id), density)
    })
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn undo(state: St<'_>) -> Result<Workspace, String> {
    with_session(&state, |s, m| {
        let prev = s.undo.pop().ok_or("nothing to undo")?;
        s.set_design(load(&prev)?);
        let old = std::mem::replace(cur_mut(s)?, prev);
        s.redo.push(old);
        s.dirty = true;
        Ok(workspace(s, m))
    })
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn redo(state: St<'_>) -> Result<Workspace, String> {
    with_session(&state, |s, m| {
        let next = s.redo.pop().ok_or("nothing to redo")?;
        s.set_design(load(&next)?);
        let old = std::mem::replace(cur_mut(s)?, next);
        s.undo.push(old);
        s.dirty = true;
        Ok(workspace(s, m))
    })
}

/// Save to `path`, or over the open file when `None`.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn save_design(path: Option<String>, state: St<'_>) -> Result<Workspace, String> {
    with_session(&state, |s, m| {
        let to = path.map(PathBuf::from).unwrap_or_else(|| s.path.clone());
        if to.as_os_str().is_empty() {
            return Err("choose where to save this new design (Save as)".into());
        }
        if nr_core::designfile::is_design_file(&to) {
            // Exporting as a design file keeps the .ork open for editing.
            let mut d = s.design.clone();
            for sim in &mut d.simulations {
                sim.branches.clear();
            }
            let text = nr_core::designfile::to_toml(&d)?;
            std::fs::write(&to, text).map_err(|e| format!("{}: {e}", to.display()))?;
            if s.file.is_none() {
                s.path = to;
                s.dirty = false;
            }
            return Ok(workspace(s, m));
        }
        let file = s.file.as_ref().ok_or(
            "RocketCooker can't write a .ork from a design file yet; save it as a .nr.toml",
        )?;
        if is_rocksim(&to) {
            // A RockSim copy; the design stays open as it was.
            let text = nr_core::rocksim::from_ork(file.xml(), &s.design)?;
            std::fs::write(&to, text).map_err(|e| format!("{}: {e}", to.display()))?;
            return Ok(workspace(s, m));
        }
        std::fs::write(&to, file.to_bytes()).map_err(|e| format!("{}: {e}", to.display()))?;
        s.path = to;
        s.dirty = false;
        Ok(workspace(s, m))
    })
}

#[cfg_attr(feature = "desktop", tauri::command)]
fn library(state: St) -> Vec<MaterialInfo> {
    library_of(&mats(&state))
}

pub(crate) fn library_of(lib: &Materials) -> Vec<MaterialInfo> {
    lib.lib
        .materials
        .values()
        .map(|m| MaterialInfo {
            id: m.id.clone(),
            name: m.name.clone(),
            category: m.category.clone(),
            description: m.description.clone(),
            density: m.property_at("density", 293.15).ok(),
            breaking_load: m.property_at("breaking_load", 293.15).ok(),
            user: lib.user_ids.contains(&m.id),
        })
        .collect()
}

#[cfg_attr(feature = "desktop", tauri::command)]
fn materials_dir(state: St) -> String {
    mats(&state).dir.display().to_string()
}

/// A design named on the command line (`nr-app rocket.ork`, or "Open with").
#[cfg_attr(feature = "desktop", tauri::command)]
fn startup_file() -> Option<String> {
    std::env::args()
        .skip(1)
        .find(|a| !a.starts_with('-') && Path::new(a).is_file())
}

/// A flight for the replay without a check; flights OpenRocket left
/// without data are flown by our simulator.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn flight(sim: usize, state: St<'_>) -> Result<Value, String> {
    let mut design = with_session(&state, |s, _| Ok(s.design.clone()))?;
    tauri::async_runtime::spawn_blocking(move || {
        nr_core::sim::fill_flights(&mut design, false);
        Ok(nr_core::viewer::flight(&design, sim, 800))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The flown branches of a simulation, with every variable it recorded,
/// stability added, ready to plot: values in the chosen units, thinned
/// to about 1500 points.
fn flight_branches(design: &mut Design, sim: usize) -> Result<Vec<FlightBranch>, String> {
    nr_core::sim::fill_flights(design, false);
    let refd = 2.0 * design.max_radius();
    let s = design
        .simulations
        .get(sim)
        .ok_or("That flight is not in the design.")?;
    let mut out = s.branches.clone();
    for b in &mut out {
        if !b.columns.contains_key("stability") && refd > 0.0 {
            if let (Some(cp), Some(cg)) =
                (b.columns.get("cp_location"), b.columns.get("cg_location"))
            {
                let st = cp.iter().zip(cg).map(|(p, g)| (p - g) / refd).collect();
                b.columns.insert("stability".into(), st);
            }
        }
    }
    if out
        .first()
        .is_none_or(|b| b.columns.get("time").is_none_or(|t| t.is_empty()))
    {
        return Err("This flight has no data yet. Run the check to fly it.".into());
    }
    Ok(out)
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn flight_data(sim: usize, imperial: bool, state: St<'_>) -> Result<Value, String> {
    let mut design = with_session(&state, |s, _| Ok(s.design.clone()))?;
    tauri::async_runtime::spawn_blocking(move || {
        use nr_core::flightcsv::{from_si, label_for, unit_for};
        let branches = flight_branches(&mut design, sim)?;
        let out: Vec<Value> = branches
            .iter()
            .map(|b| {
                let n = b.columns.get("time").map_or(0, Vec::len);
                let step = (n / 1500).max(1);
                let columns: serde_json::Map<String, Value> = b
                    .columns
                    .iter()
                    .filter(|(_, v)| v.iter().any(|x| x.is_finite()))
                    .map(|(k, v)| {
                        let unit = unit_for(k, imperial);
                        let vals: Vec<Option<f64>> = v
                            .iter()
                            .step_by(step)
                            .map(|x| x.is_finite().then(|| from_si(*x, unit)))
                            .collect();
                        (
                            k.clone(),
                            serde_json::json!({"label": label_for(k), "unit": unit, "values": vals}),
                        )
                    })
                    .collect();
                serde_json::json!({
                    "name": b.name,
                    "events": b.events.iter().map(|e| serde_json::json!({"time": e.time, "kind": e.kind})).collect::<Vec<_>>(),
                    "columns": columns,
                })
            })
            .collect();
        Ok(Value::Array(out))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Writes chosen variables of one branch of a flight as CSV, at full
/// resolution, in OpenRocket's export layout.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn export_flight_csv(
    sim: usize,
    branch: usize,
    keys: Vec<String>,
    imperial: bool,
    path: String,
    state: St<'_>,
) -> Result<usize, String> {
    let mut design = with_session(&state, |s, _| Ok(s.design.clone()))?;
    tauri::async_runtime::spawn_blocking(move || {
        let branches = flight_branches(&mut design, sim)?;
        let b = branches.get(branch).ok_or("No such branch.")?;
        let title = format!("{} ({})", design.simulations[sim].name, b.name);
        let text = nr_core::flightcsv::write(b, &keys, imperial, &title);
        std::fs::write(&path, &text).map_err(|e| format!("{path}: {e}"))?;
        Ok(text.len())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A flight log (altimeter CSV) to lay over the simulated flight, with the
/// measured-versus-simulated comparison and drag/recovery calibration.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn load_log(path: String, sim: usize, state: St<'_>) -> Result<Value, String> {
    let design = with_session(&state, |s, _| Ok(s.design.clone()))?;
    tauri::async_runtime::spawn_blocking(move || {
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
        log_overlay(&design, sim, &text)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn log_overlay(design: &Design, sim: usize, text: &str) -> Result<Value, String> {
    use nr_core::flightlog::{self, Summary};
    use nr_core::sim::SimOptions;
    let log = flightlog::parse(text)?;
    let opts = design
        .simulations
        .get(sim)
        .map(SimOptions::from_simulation)
        .unwrap_or_default();
    let log = log.corrected(&opts);
    let summary = |s: &Summary| {
        serde_json::json!({
            "apogee": s.apogee, "time_to_apogee": s.time_to_apogee,
            "max_velocity": s.max_velocity, "descent": s.descent,
            "drogue_descent": s.drogue_descent, "flight_time": s.flight_time,
        })
    };
    // Already corrected: a second pass would do it twice.
    let cmp = flightlog::compare_corrected(design, &opts, &log).ok();
    Ok(serde_json::json!({
        "time": log.time,
        "altitude": log.height,
        "speed": log.velocity,
        "acceleration": log.acceleration,
        "states": log.states,
        "notes": log.notes,
        "measured": cmp.as_ref().map(|c| summary(&c.measured)),
        "simulated": cmp.as_ref().map(|c| summary(&c.simulated)),
        "drag_factor": cmp.as_ref().and_then(|c| c.drag_factor),
        "recovery_factor": cmp.as_ref().and_then(|c| c.recovery_factor),
        "comparison_notes": cmp.map(|c| c.notes).unwrap_or_default(),
    }))
}

/// Monte Carlo landings for one simulation: the file's own uncertainties
/// when it has them, else the typical club-launch spreads (our assumption,
/// said so in the reply).
#[cfg_attr(feature = "desktop", tauri::command)]
async fn disperse(sim: usize, runs: Option<usize>, state: St<'_>) -> Result<Value, String> {
    let design = with_session(&state, |s, _| Ok(s.design.clone()))?;
    tauri::async_runtime::spawn_blocking(move || Ok(landings(&design, sim, runs)))
        .await
        .map_err(|e| e.to_string())?
}

fn landings(design: &Design, sim: usize, runs: Option<usize>) -> Value {
    use nr_core::montecarlo::{self, Settings};
    use nr_core::sim::SimOptions;
    let s = design.simulations.get(sim);
    let base = s.map(SimOptions::from_simulation).unwrap_or_default();
    let from_file = s.and_then(|s| s.dispersion.clone());
    let assumed = from_file.is_none();
    let mut settings = from_file.unwrap_or_else(Settings::typical);
    if let Some(n) = runs {
        settings.runs = n.max(1);
    }
    let mut v = nr_core::viewer::landings(&montecarlo::run(design, &base, &settings));
    v["assumed_spreads"] = Value::Bool(assumed);
    v["seed"] = settings.seed.into();
    v
}

/// Run the check on the design as edited, off the UI thread: with FE
/// models it takes a minute.
/// The plugins folder and the plugins in it.
#[cfg_attr(feature = "desktop", tauri::command)]
fn plugins(state: St<'_>) -> Value {
    let files: Vec<String> = state
        .plugin_dir
        .as_deref()
        .filter(|d| d.is_dir())
        .map(nr_core::plugin::discover)
        .unwrap_or_default()
        .iter()
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    serde_json::json!({
        "dir": state.plugin_dir.as_ref().map(|d| d.display().to_string()),
        "files": files,
        "python": nr_core::plugin::python(),
    })
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn run_check(
    options: CheckOptions,
    use_plugins: Option<bool>,
    state: St<'_>,
) -> Result<CheckReply, String> {
    let m = mats(&state);
    let (mut design, revision) = with_session(&state, |s, _| Ok((s.design.clone(), s.revision)))?;
    let plugins = match (&state.plugin_dir, use_plugins.unwrap_or(true)) {
        (Some(d), true) if d.is_dir() => nr_core::plugin::discover(d),
        _ => Vec::new(),
    };
    let reply = tauri::async_runtime::spawn_blocking(move || {
        let mut out = check::run(&mut design, &m.lib, &m.aliases, &options)?;
        let plugins = nr_core::plugin::run_all(&plugins, &design, &mut out);
        let site =
            nr_core::orkedit::LaunchSite::of(design.simulations.get(options.sim.unwrap_or(0)));
        let sheet = nr_core::datasheet::markdown(&design, Some(&out), &site);
        Ok::<_, String>((check_reply(&design, out, plugins, options.fs), sheet))
    })
    .await
    .map_err(|e| e.to_string())??;
    let (reply, sheet) = reply;
    with_session(&state, |s, _| {
        if s.revision == revision {
            s.datasheet = Some((revision, sheet));
        }
        Ok(())
    })?;
    Ok(reply)
}

fn check_reply(
    design: &Design,
    out: check::CheckOutput,
    plugins: Vec<nr_core::plugin::PluginRun>,
    fs: f64,
) -> CheckReply {
    let mut scene =
        nr_core::viewer::data(design, &out.report, &out.heating, out.strength.as_ref(), fs);
    scene["fields"] = out.fields;
    CheckReply {
        scene,
        flight: nr_core::viewer::flight(design, out.sim, 800),
        report: out.report,
        notes: out.sim_notes,
        plugins,
    }
}

/// The OpenRocket nose shape closest to a profile measured from a CAD
/// model: (distance from the tip, radius) pairs in m.
#[cfg_attr(feature = "desktop", tauri::command)]
fn fit_nose(profile: Vec<[f64; 2]>) -> Result<nr_core::nosefit::NoseFit, String> {
    nr_core::nosefit::fit(&profile)
        .ok_or_else(|| "The model has no nose-like profile to match.".into())
}

/// Gives a nose cone a fitted shape, length and base radius (and the
/// shoulder found behind the base), as one undo step.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn apply_nose_fit(
    id: String,
    shape: String,
    parameter: f64,
    length: f64,
    radius: f64,
    shoulder: Option<[f64; 2]>,
    state: St<'_>,
) -> Result<Workspace, String> {
    edit(&state, |f, _| {
        f.set(&id, "shape", &shape)?;
        f.set(
            &id,
            "shapeparameter",
            &format!("{:.4}", parameter.clamp(0.0, 1.0)),
        )?;
        f.set(&id, "length", &format!("{length:.6}"))?;
        f.set(&id, "aftradius", &format!("{radius:.6}"))?;
        if let Some([l, r]) = shoulder {
            f.set(&id, "aftshoulderlength", &format!("{l:.6}"))?;
            f.set(&id, "aftshoulderradius", &format!("{r:.6}"))?;
        }
        Ok(())
    })
}

/// Writes the rocket's solid parts as a STEP file for CAD; returns the
/// names of the parts with no solid shape to write.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn export_step(path: String, state: St<'_>) -> Result<Vec<String>, String> {
    let design = with_session(&state, |s, _| Ok(s.design.clone()))?;
    let out = nr_core::stepexport::export(&design);
    if out.solids.is_empty() {
        return Err("This design has no solid parts to export yet.".into());
    }
    std::fs::write(&path, out.text).map_err(|e| format!("{path}: {e}"))?;
    Ok(out.skipped)
}

/// Writes printable building templates (fins, rings, fin-line guide) at
/// true scale, as an HTML page to print from a browser.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn export_templates(path: String, state: St<'_>) -> Result<(), String> {
    let design = with_session(&state, |s, _| Ok(s.design.clone()))?;
    let page =
        nr_core::templates::html(&design).ok_or("This design has no fins or rings to cut yet.")?;
    std::fs::write(&path, page).map_err(|e| format!("{path}: {e}"))
}

/// Writes a Markdown data sheet of the design for a person or an AI
/// assistant to review: the last check's results when it checked this
/// version of the design, otherwise the design and launch site alone.
/// Returns whether the check results were included.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn export_datasheet(path: String, state: St<'_>) -> Result<bool, String> {
    let (text, checked) = with_session(&state, |s, _| {
        Ok(match &s.datasheet {
            Some((r, text)) if *r == s.revision => (text.clone(), true),
            _ => {
                let site = nr_core::orkedit::LaunchSite::of(s.design.simulations.first());
                (nr_core::datasheet::markdown(&s.design, None, &site), false)
            }
        })
    })?;
    std::fs::write(&path, text).map_err(|e| format!("{path}: {e}"))?;
    Ok(checked)
}

/// Saves the 2D drawing the window drew. Only an .svg file, so the
/// window cannot write anything else through this.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn save_svg(path: String, svg: String) -> Result<(), String> {
    if !path.to_ascii_lowercase().ends_with(".svg") || !svg.starts_with("<svg") {
        return Err("Only an SVG drawing can be saved here.".into());
    }
    std::fs::write(&path, svg).map_err(|e| format!("{path}: {e}"))
}

/// Saves a picture or film the window made of the 3D view, sent as base64.
/// Only files that really are one, so the window cannot write anything else
/// through this.
/// (The browser preview downloads them itself.)
#[cfg(feature = "desktop")]
#[tauri::command]
async fn save_media(path: String, data: String, more: bool) -> Result<(), String> {
    let bytes = decode_base64(&data).ok_or("The picture did not arrive whole.")?;
    let name = path.to_ascii_lowercase();
    if more {
        // The next piece of a film that was begun just before.
        use std::io::{Read, Write};
        let mut f = std::fs::OpenOptions::new()
            .read(true)
            .append(true)
            .open(&path)
            .map_err(|e| format!("{path}: {e}"))?;
        let mut head = [0; 8];
        let begun =
            name.ends_with(".mp4") && f.read_exact(&mut head).is_ok() && &head[4..] == b"ftyp";
        if !begun {
            return Err("Only a film being saved can be added to.".into());
        }
        return f.write_all(&bytes).map_err(|e| format!("{path}: {e}"));
    }
    let png = name.ends_with(".png") && bytes.starts_with(b"\x89PNG\r\n\x1a\n");
    let mp4 = name.ends_with(".mp4") && bytes.get(4..8) == Some(b"ftyp");
    if !png && !mp4 {
        return Err("Only a PNG picture or an MP4 film can be saved here.".into());
    }
    std::fs::write(&path, bytes).map_err(|e| format!("{path}: {e}"))
}

/// Standard base64, padded.
#[cfg(feature = "desktop")]
fn decode_base64(s: &str) -> Option<Vec<u8>> {
    let s = s.trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for &c in s {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = (acc << 6 | u32::from(v)) & 0xff_ffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

/// Where the materials library is: `NR_MATERIALS`, then the copy bundled
/// with the app, then the repository's (when run from a checkout).
#[cfg(feature = "desktop")]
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

/// The app's identifier before it was called RocketCooker, which named the
/// folder its data was kept in.
#[cfg(feature = "desktop")]
const OLD_IDENTIFIER: &str = "org.newrocket.app";

/// Copy the person's own materials, motors and plugins from the folder used
/// before the app was called RocketCooker. The old folder is left alone, and
/// anything already in the new one wins.
#[cfg(feature = "desktop")]
fn bring_old_data(old: &Path, new: &Path) {
    fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            let to = to.join(e.file_name());
            if e.path().is_dir() {
                copy(&e.path(), &to)?;
            } else {
                std::fs::copy(e.path(), &to)?;
            }
        }
        Ok(())
    }
    for name in ["materials", "motors", "plugins"] {
        let (from, to) = (old.join(name), new.join(name));
        if !from.is_dir() || to.exists() {
            continue;
        }
        // Under another name until it is complete, so a copy cut short is
        // made again at the next start.
        let part = new.join(format!("{name}.part"));
        if let Err(e) = copy(&from, &part).and_then(|()| std::fs::rename(&part, &to)) {
            eprintln!("could not bring {} over: {e}", from.display());
        }
    }
}

/// Starts the desktop app.
#[cfg(feature = "desktop")]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            if let Ok(d) = app.path().app_data_dir() {
                bring_old_data(&d.with_file_name(OLD_IDENTIFIER), &d);
            }
            let dir = find_materials(app)?;
            let user_dir = app.path().app_data_dir().ok().map(|d| d.join("materials"));
            let m = Materials::load(dir, user_dir)?;
            if let Ok(d) = app.path().app_data_dir() {
                let _ = thrustcurve::MOTOR_DIR.set(d.join("motors"));
            }
            let plugin_dir = app.path().app_data_dir().ok().map(|d| d.join("plugins"));
            if let Some(d) = &plugin_dir {
                let _ = std::fs::create_dir_all(d);
            }
            app.manage(AppState {
                materials: std::sync::RwLock::new(Arc::new(m)),
                session: Mutex::new(None),
                plugin_dir,
                stop_optimizer: Arc::default(),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            decal_image,
            set_appearance,
            add_decal,
            tunables,
            optimize,
            stop_optimize,
            apply_values,
            open_design,
            set_rating,
            set_launch_site,
            export_datasheet,
            save_svg,
            save_media,
            export_step,
            export_templates,
            fit_nose,
            clear_property,
            scale_design,
            component_analysis,
            set_override_children,
            apply_nose_fit,
            move_part,
            reset_size,
            set_fin_tabs,
            read_step,
            add_step_part,
            add_motor_files,
            import_flight_csv,
            add_flight,
            set_fin_points,
            catalogue,
            apply_preset,
            flight_data,
            export_flight_csv,
            rename_flight,
            set_flight_control,
            remove_flight,
            new_design,
            add_part,
            remove_part,
            place_part,
            search_motors,
            set_motor,
            disperse,
            load_log,
            edit_part,
            rename_part,
            set_part_material,
            undo,
            redo,
            save_design,
            library,
            materials_dir,
            plugins,
            matlib::material_detail,
            matlib::material_schema,
            matlib::save_material,
            matlib::delete_material,
            matlib::import_material,
            matlib::export_material,
            startup_file,
            flight,
            run_check
        ])
        .run(tauri::generate_context!())
        .expect("error while running RocketCooker");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "desktop")]
    #[test]
    fn data_from_before_the_rename_is_brought_over_once() {
        let root = std::env::temp_dir().join(format!("nr-old-data-{}", std::process::id()));
        let (old, new) = (root.join(OLD_IDENTIFIER), root.join("org.rocketcooker.app"));
        let read = |p: &str| std::fs::read_to_string(new.join(p)).unwrap();
        std::fs::create_dir_all(old.join("materials/library")).unwrap();
        std::fs::create_dir_all(old.join("plugins")).unwrap();
        std::fs::write(old.join("materials/library/mine.toml"), "mine").unwrap();
        std::fs::write(old.join("plugins/rules.py"), "old").unwrap();
        bring_old_data(&old, &new);
        assert_eq!(read("materials/library/mine.toml"), "mine");
        assert_eq!(read("plugins/rules.py"), "old");
        assert!(!new.join("motors").exists());
        // Changes made since are kept, and the old folder is untouched.
        std::fs::write(new.join("plugins/rules.py"), "new").unwrap();
        bring_old_data(&old, &new);
        assert_eq!(read("plugins/rules.py"), "new");
        assert!(old.join("plugins/rules.py").is_file());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn pictures_arrive_whole_and_nothing_else_is_written() {
        assert_eq!(decode_base64("iVBORw0KGgo=").unwrap(), b"\x89PNG\r\n\x1a\n");
        assert_eq!(decode_base64("AAEC/w==").unwrap(), [0, 1, 2, 255]);
        assert!(decode_base64("a b").is_none());
        let dir = std::env::temp_dir().join("nr-save-media");
        std::fs::create_dir_all(&dir).unwrap();
        let save = |name: &str, data: &str, more: bool| {
            let path = dir.join(name).to_string_lossy().into_owned();
            tauri::async_runtime::block_on(save_media(path, data.into(), more))
        };
        assert!(save("a.png", "iVBORw0KGgo=", false).is_ok());
        assert!(save("a.sh", "iVBORw0KGgo=", false).is_err());
        assert!(save("b.png", "AAEC/w==", false).is_err());
        assert!(save("a.png", "AAEC/w==", true).is_err());
        assert!(save("c.mp4", "AAAAGGZ0eXA=", false).is_ok());
        assert!(save("c.mp4", "AAEC", true).is_ok());
        assert_eq!(
            std::fs::read(dir.join("c.mp4")).unwrap(),
            b"\0\0\0\x18ftyp\0\x01\x02"
        );
    }

    pub(super) fn materials() -> Materials {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        Materials::load(root.join("materials"), None).unwrap()
    }

    pub(super) fn session() -> Session {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../validation/openrocket/examples/Dual parachute deployment.ork");
        let file = OrkFile::open_path(&path).unwrap();
        Session {
            design: load(&file).unwrap(),
            path,
            file: Some(file),
            undo: Vec::new(),
            redo: Vec::new(),
            dirty: false,
            imported: Vec::new(),
            revision: 0,
            datasheet: None,
        }
    }

    #[test]
    fn workspace_lists_parts_flights_materials_and_shapes() {
        let m = materials();
        let w = workspace(&session(), &m);
        assert_eq!(w.parts.len(), 18);
        assert_eq!(w.simulations.len(), 6);
        let nose = &w.parts[0];
        assert_eq!(nose.kind, "nosecone");
        assert_eq!(nose.library_id.as_deref(), Some("generic-glass-epoxy"));
        assert!(nose.properties.iter().any(|(k, _)| k == "length"));
        assert!(w.parts.iter().any(|p| p.depth == 2));
        assert!(w.stability.margin_calibers > 1.0);
        assert_eq!(w.geometry["parts"].as_array().unwrap().len(), 18);
        assert_eq!(w.geometry["motors"].as_array().unwrap().len(), 1);
    }

    /// A baro log (Eggtimer style, feet) of the example flown with 20 %
    /// more drag than the design says.
    pub(super) fn synthetic_log(d: &Design, sim: usize) -> String {
        use nr_core::sim::{simulate, SimOptions};
        use std::fmt::Write;
        let mut opts = SimOptions::from_simulation(&d.simulations[sim]);
        opts.variation.drag = 1.2;
        let t = simulate(d, &opts).unwrap();
        let t0 = t.event_time("launch").unwrap_or(0.0);
        let mut csv = String::from("Eggtimer Quantum\nFlight 7\nT,Alt (ft),Other\n");
        let mut next = 0.0;
        for i in 0..t.time.len() {
            let tt = t.time[i] - t0;
            if tt + 1e-9 >= next {
                writeln!(csv, "{tt:.3},{:.2},0", t.altitude[i] / 0.3048).unwrap();
                next += 0.05;
            }
        }
        csv
    }

    #[test]
    fn imported_csv_flight_is_checked_like_a_stored_one() {
        let m = materials();
        let mut s = session();
        let csv = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../validation/openrocket/flights/dual-parachute-si.csv");
        let sim = imported_flight(&s.design, &csv).unwrap();
        assert!(sim.summary["maxaltitude"] > 100.0);
        s.imported.push(sim.clone());
        s.design.simulations.push(sim);
        let n = s.design.simulations.len();
        // The flight survives a re-read of the design after an edit.
        let fresh = load(s.file.as_ref().unwrap()).unwrap();
        s.set_design(fresh);
        assert_eq!(s.design.simulations.len(), n);
        let w = workspace(&s, &m);
        assert!(w.simulations.last().unwrap().has_data);
        let mut d = s.design.clone();
        let out = check::run(
            &mut d,
            &m.lib,
            &m.aliases,
            &CheckOptions {
                sim: Some(n - 1),
                fly_missing: false,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(out.sim, n - 1);
        assert!(!out.report.parts.is_empty());
    }

    #[test]
    fn log_overlay_reads_the_log_and_finds_the_extra_drag() {
        let d = session().design;
        let v = log_overlay(&d, 2, &synthetic_log(&d, 2)).unwrap();
        assert!(v["time"].as_array().unwrap().len() > 100);
        let f = v["drag_factor"].as_f64().unwrap();
        assert!((f - 1.2).abs() < 0.05, "drag factor {f}");
        assert!(
            v["measured"]["apogee"].as_f64().unwrap() < v["simulated"]["apogee"].as_f64().unwrap()
        );
    }

    #[test]
    fn landing_map_has_every_landing_and_an_ellipse_per_body() {
        let v = landings(&session().design, 2, Some(12));
        assert_eq!(v["runs"], 12);
        assert_eq!(v["assumed_spreads"], true);
        let pts = v["points"].as_array().unwrap();
        let bodies = v["bodies"].as_array().unwrap();
        assert!(!bodies.is_empty());
        let n: u64 = bodies.iter().map(|b| b["n"].as_u64().unwrap()).sum();
        assert_eq!(n as usize, pts.len());
        let b = &bodies[0];
        assert!(b["r95"].as_f64().unwrap() >= b["r50"].as_f64().unwrap());
        assert!(b["sigma_major"].as_f64().unwrap() >= b["sigma_minor"].as_f64().unwrap());
    }

    #[test]
    fn library_material_survives_save_and_check() {
        let m = materials();
        let mut s = session();
        let fins = s
            .design
            .components
            .iter()
            .find(|c| c.kind == "trapezoidfinset")
            .unwrap()
            .id
            .clone();
        let al = m.lib.get("al-6061-t6").unwrap();
        s.file
            .as_mut()
            .unwrap()
            .set_material(&fins, &format!("{} [{}]", al.name, al.id), Some(2700.0))
            .unwrap();
        let mut d = nr_core::ork::read_bytes(&s.file.as_ref().unwrap().to_bytes()).unwrap();
        let out = check::run(
            &mut d,
            &m.lib,
            &m.aliases,
            &CheckOptions {
                sim: Some(2),
                ..Default::default()
            },
        )
        .unwrap();
        let p = out
            .report
            .parts
            .iter()
            .find(|p| p.name == "Trapezoidal fin set")
            .unwrap();
        assert_eq!(p.library_id.as_deref(), Some("al-6061-t6"));
        let f = nr_core::viewer::flight(&d, out.sim, 800);
        let alt = f["branches"][0]["columns"]["altitude"].as_array().unwrap();
        assert!(alt.len() <= 801 && alt.len() > 100);
    }
}

/// Writes the replies the front end gets for the example design, so the UI
/// can be previewed in a plain browser with a mocked backend:
/// `NR_FIXTURES=/tmp/fx cargo test -p nr-app dump_fixtures -- --ignored`.
#[cfg(test)]
mod fixtures {
    use super::tests::{materials, session};
    use super::*;

    #[test]
    fn unrated_strips_tags_and_ratings() {
        assert_eq!(
            unrated("Eye bolt, 1/4 in forged [eye-bolt-forged-1-4]"),
            "Eye bolt, 1/4 in forged"
        );
        assert_eq!(
            unrated("Quick link, 3/16 in, 880 lb"),
            "Quick link, 3/16 in"
        );
        assert_eq!(unrated("Nylon 1/8 in 110 lbs"), "Nylon 1/8 in");
        assert_eq!(unrated("Swivel"), "Swivel");
        assert_eq!(unrated("Quick link, 3/16 in"), "Quick link, 3/16 in");
    }

    #[test]
    #[ignore]
    fn dump_fixtures() {
        let dir = PathBuf::from(std::env::var("NR_FIXTURES").unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        let m = materials();
        let s = session();
        let write = |name: &str, v: &dyn erased::Ser| {
            std::fs::write(dir.join(name), v.json()).unwrap();
        };
        write("workspace.json", &workspace(&s, &m));
        let file = OrkFile::new_rocket("New rocket");
        let fresh = Session {
            path: PathBuf::new(),
            design: load(&file).unwrap(),
            file: Some(file),
            undo: Vec::new(),
            redo: Vec::new(),
            dirty: true,
            imported: Vec::new(),
            revision: 0,
            datasheet: None,
        };
        write("new.json", &workspace(&fresh, &m));
        // The starter rocket with a 3D-printed av-bay sled from a STEP file.
        if let Ok(step) = std::env::var("NR_STEP") {
            let mut fresh = fresh;
            let f = fresh.file.as_mut().unwrap();
            let d = f.design().unwrap();
            let body = d.components.iter().find(|c| c.kind == "bodytube").unwrap();
            let part = nr_core::orkbuild::StepPart {
                path: step,
                axis: "-z".into(),
                mass: 0.046,
                length: 0.12,
                radius: 0.0305,
                cg: 0.06,
            };
            let id = f
                .add_step_part(&body.id.clone(), "Av-bay sled", &part)
                .unwrap();
            f.set_position(&id, "top", 0.05).unwrap();
            fresh.design = load(fresh.file.as_ref().unwrap()).unwrap();
            write("new_step.json", &workspace(&fresh, &m));
        }
        let lib: Vec<MaterialInfo> = library_of(&m);
        write("library.json", &lib);
        write("material.json", &matlib::detail(&m, "al-6061-t6").unwrap());
        write("schema.json", &matlib::schema(&m));
        let mut d = s.design.clone();
        nr_core::sim::fill_flights(&mut d, false);
        write("flight.json", &nr_core::viewer::flight(&d, 2, 800));
        let options = CheckOptions {
            sim: Some(2),
            around: 9,
            ..Default::default()
        };
        let mut d = s.design.clone();
        let mut out = check::run(&mut d, &m.lib, &m.aliases, &options).unwrap();
        // The example plugin, when a Python with the RocketCooker module is named.
        let examples = if std::env::var("NR_PYTHON").is_ok() {
            nr_core::plugin::discover(
                &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins"),
            )
        } else {
            Vec::new()
        };
        let plugins = nr_core::plugin::run_all(&examples, &d, &mut out);
        write("check.json", &check_reply(&d, out, plugins, options.fs));
        write("landings.json", &landings(&s.design, 2, Some(60)));
        let log = super::tests::synthetic_log(&s.design, 2);
        write("log.json", &log_overlay(&s.design, 2, &log).unwrap());
    }

    /// What the desktop app answers for every example rocket, along its
    /// stored flight and flown by RocketCooker, for `npm run check:wasm`.
    #[test]
    #[ignore]
    fn dump_examples() {
        let dir = PathBuf::from(std::env::var("NR_ANSWERS").unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        let m = materials();
        let from =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../validation/openrocket/examples");
        let run = |d: &Design, simulate: bool| -> Result<CheckReply, String> {
            let options = CheckOptions {
                sim: Some(0),
                simulate,
                around: 5,
                ..Default::default()
            };
            let mut d = d.clone();
            let out = check::run(&mut d, &m.lib, &m.aliases, &options)?;
            Ok(check_reply(&d, out, Vec::new(), options.fs))
        };
        let answer = |path: PathBuf| {
            let file = OrkFile::open_path(&path).unwrap();
            let design = load(&file).unwrap();
            let answers = serde_json::json!({
                "stored": run(&design, false),
                "flown": run(&design, true),
            });
            let name = format!("{}.json", path.file_stem().unwrap().to_string_lossy());
            std::fs::write(dir.join(name), answers.to_string()).unwrap();
        };
        std::thread::scope(|s| {
            for e in std::fs::read_dir(from).unwrap() {
                let (path, answer) = (e.unwrap().path(), &answer);
                s.spawn(move || answer(path));
            }
        });
    }

    mod erased {
        pub trait Ser {
            fn json(&self) -> String;
        }
        impl<T: serde::Serialize> Ser for T {
            fn json(&self) -> String {
                serde_json::to_string(self).unwrap()
            }
        }
    }
}
