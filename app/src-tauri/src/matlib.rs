//! The materials library in the app: browse every entry with its sources,
//! and add your own materials. Added materials live as TOML files in the
//! app's data folder, in the same format as `materials/library`, and must
//! pass the same checks (every value sourced, units fixed, curves ordered)
//! plus a few more for new entries. They can be exported to share, or to
//! contribute to the project's library.

use crate::{library_of, mats, MaterialInfo, Materials, St};
use nr_core::materials::{Aliases, Library, Material, LIMIT_NAMES, PROPERTY_UNITS};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

impl Materials {
    /// The bundled library in `dir`, plus the user's materials in
    /// `user_dir` (created when first needed). A user file that does not
    /// load is skipped and reported, so one bad file never hides the rest.
    pub(crate) fn load(dir: PathBuf, user_dir: Option<PathBuf>) -> Result<Materials, String> {
        let mut lib = Library::load_dir(&dir.join("library")).map_err(|e| e.to_string())?;
        let aliases = Aliases::load(&dir.join("aliases.toml")).map_err(|e| e.to_string())?;
        let mut user_ids = std::collections::BTreeSet::new();
        let mut user_errors = Vec::new();
        if let Some(ud) = user_dir.as_deref().filter(|d| d.is_dir()) {
            let mut paths: Vec<PathBuf> = std::fs::read_dir(ud)
                .map_err(|e| e.to_string())?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "toml"))
                .collect();
            paths.sort();
            for p in paths {
                match read_user(&p) {
                    Ok(m) if lib.materials.contains_key(&m.id) => user_errors.push(format!(
                        "{}: '{}' is already in the library",
                        p.display(),
                        m.id
                    )),
                    Ok(m) => {
                        user_ids.insert(m.id.clone());
                        lib.materials.insert(m.id.clone(), m);
                    }
                    Err(e) => user_errors.push(e),
                }
            }
        }
        Ok(Materials {
            dir,
            lib,
            aliases,
            user_dir,
            user_ids,
            user_errors,
        })
    }
}

fn read_user(p: &Path) -> Result<Material, String> {
    let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let m = Material::from_toml(&text, &p.display().to_string()).map_err(|e| e.to_string())?;
    if p.file_stem().and_then(|s| s.to_str()) != Some(m.id.as_str()) {
        return Err(format!(
            "{}: file name must be '{}.toml'",
            p.display(),
            m.id
        ));
    }
    Ok(m)
}

/// Re-read everything after a change to the user's folder.
fn reload(state: &St) -> Result<Vec<MaterialInfo>, String> {
    let cur = mats(state);
    let m = Materials::load(cur.dir.clone(), cur.user_dir.clone())?;
    let out = library_of(&m);
    *state.materials.write().map_err(|e| e.to_string())? = Arc::new(m);
    Ok(out)
}

fn user_dir(m: &Materials) -> Result<PathBuf, String> {
    let d = m
        .user_dir
        .clone()
        .ok_or("this system gives the app no data folder for your materials")?;
    std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    Ok(d)
}

/// Everything about one material, as stored, plus whether it is the user's.
#[cfg_attr(feature = "desktop", tauri::command)]
pub(crate) fn material_detail(id: String, state: St) -> Result<Value, String> {
    detail(&mats(&state), &id)
}

pub(crate) fn detail(m: &Materials, id: &str) -> Result<Value, String> {
    let mat = m.lib.get(id).ok_or(format!("no material '{id}'"))?;
    let mut v = serde_json::to_value(mat).map_err(|e| e.to_string())?;
    v["user"] = m.user_ids.contains(id).into();
    Ok(v)
}

/// Property names with their units, limit names, bases and categories, for
/// the form that adds a material.
#[cfg_attr(feature = "desktop", tauri::command)]
pub(crate) fn material_schema(state: St) -> Value {
    schema(&mats(&state))
}

pub(crate) fn schema(m: &Materials) -> Value {
    let mut cats: Vec<&str> = m
        .lib
        .materials
        .values()
        .map(|m| m.category.as_str())
        .collect();
    cats.sort();
    cats.dedup();
    json!({
        "properties": PROPERTY_UNITS.iter().map(|(n, u)| json!({"name": n, "unit": u})).collect::<Vec<_>>(),
        "limits": LIMIT_NAMES,
        "bases": ["typical", "minimum", "a-basis", "b-basis", "derived"],
        "categories": cats,
        "user_errors": m.user_errors,
        "user_dir": m.user_dir.as_ref().map(|d| d.display().to_string()),
    })
}

/// Checks a new or edited material and writes it to the user's folder.
/// `replace` must be true to overwrite one of the user's own entries; a
/// bundled entry can never be replaced.
#[cfg_attr(feature = "desktop", tauri::command)]
pub(crate) fn save_material(
    material: Material,
    replace: bool,
    state: St,
) -> Result<Vec<MaterialInfo>, String> {
    let m = mats(&state);
    save_into(&m, &material, replace)?;
    reload(&state)
}

pub(crate) fn save_into(
    m: &Materials,
    material: &Material,
    replace: bool,
) -> Result<PathBuf, String> {
    material.validate_new().map_err(|e| e.to_string())?;
    let exists = m.lib.get(&material.id).is_some();
    if exists && !m.user_ids.contains(&material.id) {
        return Err(format!(
            "'{}' is a library material; give yours another id",
            material.id
        ));
    }
    if exists && !replace {
        return Err(format!("you already have a material '{}'", material.id));
    }
    let text = material.to_toml().map_err(|e| e.to_string())?;
    let path = user_dir(m)?.join(format!("{}.toml", material.id));
    std::fs::write(&path, header(material) + &text)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

fn header(m: &Material) -> String {
    format!(
        "# {} — added in the RocketCooker app. Every value names its source;\n# check them before sharing.\n\n",
        m.name
    )
}

/// Removes one of the user's own materials.
#[cfg_attr(feature = "desktop", tauri::command)]
pub(crate) fn delete_material(id: String, state: St) -> Result<Vec<MaterialInfo>, String> {
    let m = mats(&state);
    if !m.user_ids.contains(&id) {
        return Err(format!(
            "'{id}' is a library material and cannot be removed"
        ));
    }
    let path = user_dir(&m)?.join(format!("{id}.toml"));
    std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    reload(&state)
}

/// Adds a material from a TOML file someone shared.
#[cfg_attr(feature = "desktop", tauri::command)]
pub(crate) fn import_material(path: String, state: St) -> Result<Vec<MaterialInfo>, String> {
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    let mat = Material::from_toml(&text, &path).map_err(|e| e.to_string())?;
    let m = mats(&state);
    save_into(&m, &mat, false)?;
    reload(&state)
}

/// Writes any material (library or user) to a TOML file to share.
#[cfg_attr(feature = "desktop", tauri::command)]
pub(crate) fn export_material(id: String, path: String, state: St) -> Result<(), String> {
    let m = mats(&state);
    let mat = m.lib.get(&id).ok_or(format!("no material '{id}'"))?;
    let text = mat.to_toml().map_err(|e| e.to_string())?;
    std::fs::write(&path, header(mat) + &text).map_err(|e| format!("{path}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundled() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../materials")
    }

    fn g10() -> Material {
        serde_json::from_value(json!({
            "id": "acme-g10-sheet",
            "name": "Acme G10 sheet",
            "category": "composite",
            "sources": {"acme": {"title": "Acme Composites, G10/FR4 sheet data sheet, rev. C, 2024",
                                  "url": "https://example.com/acme-g10.pdf"}},
            "properties": {
                "density": {"unit": "kg/m^3", "value": 1850.0, "source": "acme"},
                "tensile_strength": {"unit": "Pa", "curve": [[293.15, 2.8e8], [373.15, 2.1e8]],
                                      "basis": "minimum", "source": "acme"}
            }
        }))
        .unwrap()
    }

    #[test]
    fn a_material_added_in_the_app_loads_with_the_library() {
        let tmp = std::env::temp_dir().join(format!("nr-matlib-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let m = Materials::load(bundled(), Some(tmp.clone())).unwrap();
        let n = m.lib.materials.len();
        let path = save_into(&m, &g10(), false).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("minimum"));
        let m2 = Materials::load(bundled(), Some(tmp.clone())).unwrap();
        assert_eq!(m2.lib.materials.len(), n + 1);
        assert!(m2.user_ids.contains("acme-g10-sheet"));
        let t = m2
            .lib
            .get("acme-g10-sheet")
            .unwrap()
            .property_at("tensile_strength", 333.15)
            .unwrap();
        assert!((t - 2.45e8).abs() < 1.0);
        // Saving again needs `replace`; a library id is refused outright.
        assert!(save_into(&m2, &g10(), false).is_err());
        save_into(&m2, &g10(), true).unwrap();
        let mut al = g10();
        al.id = "al-6061-t6".into();
        assert!(save_into(&m2, &al, true)
            .unwrap_err()
            .contains("library material"));
        // A broken file is reported, not fatal.
        std::fs::write(tmp.join("broken.toml"), "id = 3").unwrap();
        let m3 = Materials::load(bundled(), Some(tmp.clone())).unwrap();
        assert_eq!(m3.user_errors.len(), 1);
        assert!(m3.user_ids.contains("acme-g10-sheet"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
