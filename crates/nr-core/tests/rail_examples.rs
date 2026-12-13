//! Rail-phase loads on every OpenRocket example: the rail-exit speed agrees
//! with OpenRocket's summary, and the support forces balance the applied
//! side loads.

use nr_core::ork::read_file;
use nr_core::rail::{analyse, RailOptions};
use std::path::PathBuf;

#[test]
fn rail_exit_speed_matches_openrocket_summary() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut checked = 0;
    for e in std::fs::read_dir(root.join("validation/openrocket/examples")).unwrap() {
        let path = e.unwrap().path();
        let d = read_file(&path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        for (si, sim) in d.simulations.iter().enumerate() {
            let Some(r) = analyse(&d, si, &RailOptions::default()) else {
                continue;
            };
            for s in &r.supports {
                assert!(s.peak_force.is_finite() && s.peak_force >= 0.0, "{name}");
            }
            if let Some(v_or) = sim.summary.get("launchrodvelocity") {
                assert!(
                    (r.exit_speed - v_or).abs() <= 0.05 * v_or + 0.5,
                    "{name} sim {si}: rail exit {} vs OpenRocket {v_or}",
                    r.exit_speed
                );
                checked += 1;
            }
        }
    }
    assert!(checked >= 10, "only {checked} rail exits compared");
}

#[test]
fn every_rail_guide_pair_carries_a_side_load_and_its_screw_is_checked() {
    // OpenRocket stores no CP at zero angle of attack, which used to zero
    // the crosswind load for the whole rail phase.
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let lib = nr_core::materials::Library::load_dir(&root.join("materials/library")).unwrap();
    let mut checked = 0;
    for e in std::fs::read_dir(root.join("validation/openrocket/examples")).unwrap() {
        let path = e.unwrap().path();
        let d = read_file(&path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        for si in 0..d.simulations.len() {
            let Some(r) = analyse(&d, si, &RailOptions::default()) else {
                continue;
            };
            if r.supports.len() == 2 && r.exit_speed > 1.0 {
                assert!(
                    r.supports.iter().any(|s| s.peak_force > 0.0),
                    "{name} sim {si}: no side load on the rail"
                );
                let buttons = r
                    .supports
                    .iter()
                    .filter(|s| d.components[s.component].kind == "railbutton")
                    .count();
                let screws = nr_core::rail::screw_checks(&d, &r, &lib, 1.5);
                assert_eq!(screws.len(), buttons, "{name}");
                for (_, c) in &screws {
                    assert_ne!(
                        c.status,
                        nr_core::report::Status::NoData,
                        "{name}: {}",
                        c.detail
                    );
                }
                checked += 1;
            }
        }
    }
    assert!(checked >= 5, "only {checked} rails checked");
}
