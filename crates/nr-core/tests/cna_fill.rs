//! C_Nα derived from C_N / α (for OpenRocket 23.09 files, which do not
//! store it) agrees with the C_Nα newer OpenRocket versions store.

use nr_core::ork::read_file;
use std::path::PathBuf;

#[test]
fn derived_cna_matches_stored_cna() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut compared = 0;
    for e in std::fs::read_dir(root.join("validation/openrocket/examples")).unwrap() {
        let d = read_file(&e.unwrap().path()).unwrap();
        for sim in &d.simulations {
            for b in &sim.branches {
                let (Some(stored), Some(_)) = (b.column("cna"), b.column("normal_force_coeff"))
                else {
                    continue;
                };
                let mut copy = b.clone();
                copy.columns.remove("cna");
                copy.fill_cna();
                let Some(derived) = copy.column("cna") else {
                    continue;
                };
                let aoa = b.column("aoa").unwrap();
                let mach = b.column("mach_number").unwrap();
                for i in 0..stored.len() {
                    // Compare where the angle is clear and the flow subsonic
                    // and moving (C_Nα is linear there).
                    if aoa[i].abs() > 2f64.to_radians()
                        && aoa[i].abs() < 10f64.to_radians()
                        && mach[i] > 0.1
                        && mach[i] < 0.8
                        && stored[i].is_finite()
                    {
                        let r = derived[i] / stored[i];
                        assert!((0.85..1.15).contains(&r), "ratio {r} at sample {i}");
                        compared += 1;
                    }
                }
            }
        }
    }
    assert!(compared > 100, "only {compared} samples compared");
}
