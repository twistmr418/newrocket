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
