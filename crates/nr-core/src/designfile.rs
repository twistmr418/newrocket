//! RocketCooker's own design file: the design as TOML, one table per part.
//!
//! Made to sit in version control beside (or instead of) a `.ork`: plain
//! text, one `[[components]]` block per part in nose-to-tail order, parents
//! and motor mounts named by part id rather than by position in the list, so
//! adding a part changes only the lines of that part. Flight data is not
//! stored; `nr check` flies the design again. Thrust curves carried by the
//! `.ork` are kept at the end of the file so the design opens anywhere.
//!
//! Units are SI (m, kg, rad, s) and positions are absolute from the nose
//! tip, as in [`crate::design`].

use crate::design::Design;
use std::collections::HashMap;
use std::path::Path;
use toml::Value;

/// Format name written at the top of every file.
pub const FORMAT: &str = "rocketcooker-design";
/// The name files carried before the app was called RocketCooker; still read.
const OLD_FORMAT: &str = "newrocket-design";
/// Current version. Older versions are read; newer ones are refused.
pub const VERSION: i64 = 1;

/// Whether a path names a RocketCooker design file (by extension).
pub fn is_design_file(path: &Path) -> bool {
    let n = path.to_string_lossy().to_ascii_lowercase();
    n.ends_with(".nr.toml") || n.ends_with(".toml")
}

/// The design as TOML.
pub fn to_toml(design: &Design) -> Result<String, String> {
    let mut v = Value::try_from(design).map_err(|e| e.to_string())?;
    let t = v.as_table_mut().unwrap();
    // Name relations by id, not by index.
    let comp_ids: Vec<String> = design.components.iter().map(|c| c.id.clone()).collect();
    let stage_ids: Vec<String> = design.stages.iter().map(|s| s.id.clone()).collect();
    relink(t, "components", "parent", |i| comp_ids.get(i).cloned())?;
    relink(t, "motor_mounts", "component", |i| comp_ids.get(i).cloned())?;
    relink(t, "stages", "parallel_to", |i| stage_ids.get(i).cloned())?;
    let mut root = toml::map::Map::new();
    root.insert("format".into(), Value::String(FORMAT.into()));
    root.insert("version".into(), Value::Integer(VERSION));
    // Small things first, thrust curves last.
    let order = [
        "name",
        "designer",
        "default_config",
        "configs",
        "stages",
        "components",
        "motor_mounts",
        "simulations",
        "motor_data",
    ];
    for k in order {
        if let Some(x) = t.remove(k) {
            root.insert(k.into(), x);
        }
    }
    for (k, x) in std::mem::take(t) {
        root.insert(k, x);
    }
    let body = toml::to_string(&Value::Table(root)).map_err(|e| e.to_string())?;
    Ok(format!(
        "# {} — RocketCooker design file. Units: m, kg, s, rad; x is from the nose tip.\n# Flight data is not stored: `nr check` flies the design.\n\n{body}",
        design.name
    ))
}

/// Read a design file.
pub fn from_toml(text: &str) -> Result<Design, String> {
    let mut v: Value = text
        .parse::<Value>()
        .map_err(|e| format!("not valid TOML: {e}"))?;
    let t = v.as_table_mut().ok_or("not a TOML table")?;
    match t.remove("format").as_ref().and_then(Value::as_str) {
        Some(FORMAT | OLD_FORMAT) => {}
        Some(f) => return Err(format!("this is a '{f}' file, not a RocketCooker design")),
        None => {
            return Err(format!(
                "no `format = \"{FORMAT}\"` line; not a RocketCooker design file"
            ))
        }
    }
    let version = t
        .remove("version")
        .and_then(|x| x.as_integer())
        .unwrap_or(1);
    if version > VERSION {
        return Err(format!(
            "written by a newer RocketCooker (format {version}); this one reads up to {VERSION}"
        ));
    }
    let comp_ids = ids(t, "components")?;
    let stage_ids = ids(t, "stages")?;
    unlink(t, "components", "parent", &comp_ids, "part")?;
    unlink(t, "motor_mounts", "component", &comp_ids, "part")?;
    unlink(t, "stages", "parallel_to", &stage_ids, "stage")?;
    let d: Design = v.try_into().map_err(|e: toml::de::Error| e.to_string())?;
    for (i, c) in d.components.iter().enumerate() {
        if c.stage >= d.stages.len() {
            return Err(format!(
                "part '{}' is in stage {}, but there are {} stages",
                c.name,
                c.stage,
                d.stages.len()
            ));
        }
        if c.parent.is_some_and(|p| p >= i) {
            return Err(format!(
                "part '{}' comes before its parent; list parents first",
                c.name
            ));
        }
    }
    Ok(d)
}

/// Read a design from a `.ork` or a RocketCooker design file.
pub fn read_path(path: &Path) -> Result<Design, String> {
    if is_design_file(path) {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        from_toml(&text).map_err(|e| format!("{}: {e}", path.display()))
    } else if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("rkt"))
    {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        crate::rocksim::read(&String::from_utf8_lossy(&bytes))
            .map_err(|e| format!("{}: {e}", path.display()))
    } else {
        crate::ork::read_file(path).map_err(|e| e.to_string())
    }
}

fn relink(
    t: &mut toml::map::Map<String, Value>,
    list: &str,
    key: &str,
    id_of: impl Fn(usize) -> Option<String>,
) -> Result<(), String> {
    let Some(Value::Array(items)) = t.get_mut(list) else {
        return Ok(());
    };
    for it in items.iter_mut().filter_map(Value::as_table_mut) {
        if let Some(Value::Integer(i)) = it.get(key) {
            let id = id_of(*i as usize).ok_or(format!("{list}: {key} {i} is out of range"))?;
            it.insert(key.into(), Value::String(id));
        }
    }
    Ok(())
}

fn ids(t: &toml::map::Map<String, Value>, list: &str) -> Result<HashMap<String, usize>, String> {
    let mut m = HashMap::new();
    if let Some(Value::Array(items)) = t.get(list) {
        for (i, it) in items.iter().enumerate() {
            let id = it
                .get("id")
                .and_then(Value::as_str)
                .ok_or(format!("{list} #{} has no id", i + 1))?;
            if m.insert(id.to_string(), i).is_some() {
                return Err(format!("two {list} have the id '{id}'"));
            }
        }
    }
    Ok(m)
}

fn unlink(
    t: &mut toml::map::Map<String, Value>,
    list: &str,
    key: &str,
    ids: &HashMap<String, usize>,
    what: &str,
) -> Result<(), String> {
    let Some(Value::Array(items)) = t.get_mut(list) else {
        return Ok(());
    };
    for it in items.iter_mut().filter_map(Value::as_table_mut) {
        if let Some(Value::String(id)) = it.get(key) {
            let i = *ids
                .get(id)
                .ok_or(format!("{list}: no {what} with id '{id}'"))?;
            it.insert(key.into(), Value::Integer(i as i64));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn examples() -> Vec<std::path::PathBuf> {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../validation/openrocket/examples");
        let mut v: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "ork"))
            .collect();
        v.sort();
        v
    }

    fn without_flights(mut d: Design) -> Design {
        for s in &mut d.simulations {
            s.branches.clear();
        }
        d.warnings.clear();
        d
    }

    #[test]
    fn every_example_design_round_trips() {
        let files = examples();
        assert!(files.len() >= 10);
        for f in files {
            let d = without_flights(crate::ork::read_file(&f).unwrap());
            let text = to_toml(&d).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            let back = from_toml(&text).unwrap_or_else(|e| {
                panic!("{}: {e}\n{}", f.display(), &text[..2000.min(text.len())])
            });
            assert_eq!(back, d, "{}", f.display());
        }
    }

    #[test]
    fn a_round_tripped_design_flies_the_same() {
        let f = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../validation/openrocket/examples/Dual parachute deployment.ork");
        let mut a = without_flights(crate::ork::read_file(&f).unwrap());
        let mut b = from_toml(&to_toml(&a).unwrap()).unwrap();
        crate::sim::fill_flights(&mut a, false);
        crate::sim::fill_flights(&mut b, false);
        let apogee = |d: &Design| d.simulations[0].branches[0].max("altitude").unwrap();
        assert_eq!(apogee(&a), apogee(&b));
    }

    #[test]
    fn parts_are_linked_by_id_so_inserting_one_is_a_local_change() {
        let f = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../validation/openrocket/examples/Dual parachute deployment.ork");
        let d = without_flights(crate::ork::read_file(&f).unwrap());
        let text = to_toml(&d).unwrap();
        assert!(text.starts_with("# "));
        assert!(text.contains("format = \"rocketcooker-design\""));
        let child = d.components.iter().find(|c| c.parent.is_some()).unwrap();
        let parent_id = &d.components[child.parent.unwrap()].id;
        assert!(text.contains(&format!("parent = \"{parent_id}\"")));
        assert!(!text.contains("columns"), "flight data must not be stored");
    }

    #[test]
    fn files_from_before_the_rename_still_open() {
        let f = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../validation/openrocket/examples/Dual parachute deployment.ork");
        let d = without_flights(crate::ork::read_file(&f).unwrap());
        let text = to_toml(&d).unwrap();
        let old = text.replacen(FORMAT, "newrocket-design", 1);
        assert_ne!(old, text);
        assert_eq!(to_toml(&from_toml(&old).unwrap()).unwrap(), text);
    }

    #[test]
    fn bad_files_say_what_is_wrong() {
        assert!(from_toml("name = 1").unwrap_err().contains("format"));
        assert!(from_toml("format = \"x\"").unwrap_err().contains("'x'"));
        assert!(from_toml("format = \"rocketcooker-design\"\nversion = 99")
            .unwrap_err()
            .contains("newer"));
        let f = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../validation/openrocket/examples/Dual parachute deployment.ork");
        let d = without_flights(crate::ork::read_file(&f).unwrap());
        let text = to_toml(&d).unwrap();
        let parent_id = d.components[d.components[1].parent.unwrap()].id.clone();
        let broken = text.replacen(&format!("parent = \"{parent_id}\""), "parent = \"nope\"", 1);
        assert!(from_toml(&broken)
            .unwrap_err()
            .contains("no part with id 'nope'"));
    }
}
