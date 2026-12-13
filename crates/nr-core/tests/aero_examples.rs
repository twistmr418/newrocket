//! Our normal-force model against the C_Nα and centre of pressure
//! OpenRocket computed for its example flights: 23.09 re-simulations
//! (`validation/openrocket/or2309`, made with `RunSims.java`) with the
//! Barrowman interference factor, and the 26.x example files
//! (`validation/openrocket/examples`) with the NACA 1307 model.

use nr_core::aero::{normal_force_with, Interference};
use nr_core::design::{Design, Geometry};
use nr_core::ork::read_file;
use std::f64::consts::PI;
use std::path::PathBuf;

/// Whether any fin set's lift depends on the wind's roll direction.
fn roll_dependent(d: &Design) -> bool {
    d.components
        .iter()
        .any(|c| matches!(c.geometry, Geometry::FinSet { count, .. } if count <= 2))
}

/// Compares every flight in `dir`; returns how many were compared exactly
/// and how many by range over roll.
fn compare(dir: &str, model: Interference) -> (usize, usize) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = root.join(dir);
    let normal_force = |d: &Design, m: f64, a: f64, roll: Option<f64>| {
        normal_force_with(d, m, a, roll, &[], model)
    };
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    let (mut exact, mut bracketed) = (0, 0);
    for path in entries {
        let d = read_file(&path).unwrap();
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        let asym = roll_dependent(&d);
        for sim in &d.simulations {
            let Some(b) = sim.branches.first() else {
                continue;
            };
            let (Some(cna), Some(cp), Some(mach), Some(aoa), Some(t)) = (
                b.column("cna"),
                b.column("cp_location"),
                b.column("mach_number"),
                b.column("aoa"),
                b.column("time"),
            ) else {
                continue;
            };
            // Only while the whole rocket is together.
            let split = b
                .events
                .iter()
                .filter(|e| e.kind.contains("separation") || e.kind.contains("deployment"))
                .map(|e| e.time)
                .fold(f64::INFINITY, f64::min);
            let (mut n, mut stored, mut ours, mut lo, mut hi, mut dcp) =
                (0, 0.0, 0.0, 0.0, 0.0, 0.0f64);
            for i in 0..t.len() {
                // C_Nα in these files is C_N/α: only clear at a clear angle.
                if t[i] >= split
                    || mach[i] <= 0.05
                    || !(2f64.to_radians()..10f64.to_radians()).contains(&aoa[i].abs())
                    || !cna[i].is_finite()
                    || !cp[i].is_finite()
                {
                    continue;
                }
                let (m, a) = (mach[i], aoa[i].abs());
                let l = normal_force(&d, m, a, None);
                stored += cna[i];
                ours += l.cna;
                if asym {
                    let v: Vec<f64> = (0..24)
                        .map(|k| normal_force(&d, m, a, Some(k as f64 * PI / 24.0)).cna)
                        .collect();
                    lo += v.iter().cloned().fold(f64::INFINITY, f64::min);
                    hi += v.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                } else {
                    dcp = dcp.max((l.cp - cp[i]).abs());
                }
                n += 1;
            }
            if n < 10 {
                continue;
            }
            println!(
                "{name:40} {:28} n={n:4} C_Nα ratio {:.3} worst CP {:.1} mm",
                sim.name,
                ours / stored,
                dcp * 1e3
            );
            if asym {
                // OpenRocket's value depends on a wind direction the file
                // does not store: it must lie within our range over roll.
                assert!(
                    stored > 0.97 * lo && stored < 1.03 * hi,
                    "{name}/{}: {stored} outside [{lo}, {hi}]",
                    sim.name
                );
                bracketed += 1;
            } else {
                // Stored C_Nα is C_N/α, so allow for its noise.
                let r = ours / stored;
                assert!(
                    (0.97..1.03).contains(&r),
                    "{name}/{}: C_Nα ratio {r}",
                    sim.name
                );
                assert!(dcp < 0.002, "{name}/{}: CP off by {dcp} m", sim.name);
                exact += 1;
            }
        }
    }
    (exact, bracketed)
}

#[test]
fn barrowman_matches_openrocket_2309() {
    let (exact, bracketed) = compare("validation/openrocket/or2309", Interference::Barrowman);
    assert!(exact >= 15, "only {exact} flights compared");
    assert!(
        bracketed >= 2,
        "only {bracketed} roll-dependent flights compared"
    );
}

#[test]
fn naca1307_matches_openrocket_26() {
    let (exact, _) = compare("validation/openrocket/examples", Interference::Naca1307);
    assert!(exact >= 15, "only {exact} flights compared");
}
