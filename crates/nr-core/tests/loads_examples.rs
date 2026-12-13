//! Checks of the load model on every OpenRocket example: the free-body
//! diagram must close (the tail carries the thrust axially and no bending
//! moment), and the modelled centre of pressure must sit near OpenRocket's.

use nr_core::loads::{analyse, LoadOptions};
use nr_core::ork::read_file;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn loads_close_and_cp_matches_openrocket() {
    let mut cp_errors = Vec::new();
    let mut analysed = 0;
    for e in std::fs::read_dir(root().join("validation/openrocket/examples")).unwrap() {
        let path = e.unwrap().path();
        let d = read_file(&path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        for (si, sim) in d.simulations.iter().enumerate() {
            if sim.branches.first().is_none_or(|b| b.is_empty()) {
                continue;
            }
            let r = match analyse(&d, si, &LoadOptions::default()) {
                Ok(r) => r,
                Err(e) => panic!("{name} sim {si}: {e}"),
            };
            analysed += 1;
            let m_max = r
                .samples
                .iter()
                .flat_map(|s| s.moment.iter().map(|m| m.abs()))
                .fold(0.0, f64::max);
            for s in &r.samples {
                let tail_n = *s.axial.last().unwrap();
                assert!(
                    (tail_n - s.thrust).abs() <= 1e-6 * s.thrust.max(1.0) + 1e-6,
                    "{name}: tail axial {tail_n} vs thrust {}",
                    s.thrust
                );
                let tail_m = s.moment.last().unwrap().abs();
                assert!(
                    tail_m <= 1e-6 * m_max.max(1e-3) + 1e-9,
                    "{name} t={}: tail moment {tail_m} (max {m_max})",
                    s.time
                );
            }
            // Centre of pressure at maximum dynamic pressure.
            let s = r.samples.iter().max_by(|a, b| a.q.total_cmp(&b.q)).unwrap();
            if let (Some(a), Some(b)) = (s.cp_model, s.cp_openrocket) {
                cp_errors.push((
                    (a - b).abs() / d.length(),
                    format!("{name} sim {si}: cp {a:.3} vs OpenRocket {b:.3} m"),
                ));
            }
        }
    }
    cp_errors.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (e, s) in &cp_errors {
        eprintln!("{:5.1} % of length  {s}", 100.0 * e);
    }
    assert!(analysed > 20, "only {analysed} simulations analysed");
    let within = cp_errors.iter().filter(|e| e.0 < 0.05).count();
    assert!(
        within as f64 >= 0.8 * cp_errors.len() as f64,
        "modelled CP more than 5 % of length from OpenRocket's in too many cases"
    );
}
