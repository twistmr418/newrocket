//! Runs every reference case in `validation/cases` and every material in
//! `materials/library`. A failing case prints expected vs actual.

use nr_core::materials::Library;
use nr_core::validation::{run_case, Case};
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn all_reference_cases_pass() {
    let dir = repo_root().join("validation/cases");
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    paths.sort();
    let mut failures = Vec::new();
    let mut count = 0;
    for path in paths
        .iter()
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
    {
        let text = std::fs::read_to_string(path).unwrap();
        let case: Case =
            toml::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        match run_case(&case) {
            Ok(checks) => {
                for c in checks {
                    count += 1;
                    if !c.passed {
                        failures.push(format!(
                            "{} {}: expected {} got {}",
                            case.id, c.output, c.expected, c.actual
                        ));
                    }
                }
            }
            Err(e) => failures.push(e),
        }
    }
    assert!(count > 0, "no reference checks found in {}", dir.display());
    assert!(
        failures.is_empty(),
        "{} of {count} checks failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn material_library_is_valid() {
    let lib = Library::load_dir(&repo_root().join("materials/library")).unwrap();
    assert!(lib.materials.len() >= 4);
    let epoxy = lib.get("west-105-205").unwrap();
    assert!(epoxy.limit("glass_transition").unwrap() > 330.0);
    // Room-temperature data must refuse to answer for a hot part.
    assert!(epoxy.property_at("tensile_strength", 360.0).is_err());
}
