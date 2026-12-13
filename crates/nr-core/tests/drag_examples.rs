//! Our zero-lift drag against the friction, pressure and base drag
//! OpenRocket 23.09 computed for its example flights
//! (`validation/openrocket/or2309`).

use nr_core::drag::{drag, kinematic_viscosity};
use nr_core::ork::read_file;
use std::path::PathBuf;

#[test]
fn drag_matches_openrocket_2309() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::var("AERO_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| root.join("validation/openrocket/or2309"));
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    let mut compared = 0;
    let mut worst = 0.0f64;
    for path in entries {
        let d = read_file(&path).unwrap();
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        for sim in &d.simulations {
            let Some(b) = sim.branches.first() else {
                continue;
            };
            let col = |k: &str| b.column(k);
            let (Some(t), Some(mach), Some(temp), Some(pres)) = (
                col("time"),
                col("mach_number"),
                col("air_temperature"),
                col("air_pressure"),
            ) else {
                continue;
            };
            let (Some(cf), Some(cp), Some(cb), Some(cd)) = (
                col("friction_drag_coefficient"),
                col("pressure_drag_coefficient"),
                col("base_drag_coefficient"),
                col("drag_coefficient"),
            ) else {
                continue;
            };
            let split = b
                .events
                .iter()
                .filter(|e| e.kind.contains("separation") || e.kind.contains("deployment"))
                .map(|e| e.time)
                .fold(f64::INFINITY, f64::min);
            let mut sums = [0.0f64; 8];
            let mut n = 0;
            for i in 0..t.len() {
                if t[i] >= split || mach[i] < 0.05 || !cd[i].is_finite() {
                    continue;
                }
                let speed = mach[i] * (1.4 * 287.053 * temp[i]).sqrt();
                let ours = drag(
                    &d,
                    mach[i],
                    speed,
                    kinematic_viscosity(temp[i], pres[i]),
                    &[],
                );
                for (k, (a, b)) in [
                    (ours.friction, cf[i]),
                    (ours.pressure, cp[i]),
                    (ours.base, cb[i]),
                    (ours.total(), cd[i]),
                ]
                .into_iter()
                .enumerate()
                {
                    sums[2 * k] += a;
                    sums[2 * k + 1] += b;
                }
                n += 1;
            }
            if n < 10 {
                continue;
            }
            let r = |k: usize| sums[2 * k] / sums[2 * k + 1];
            println!(
                "{name:40} {:28} n={n:4} friction {:.3} pressure {:.3} base {:.3} total {:.3}",
                sim.name,
                r(0),
                r(1),
                r(2),
                r(3)
            );
            for (k, what) in ["friction", "pressure", "base", "total"].iter().enumerate() {
                assert!(
                    (r(k) - 1.0).abs() < 0.01,
                    "{name}/{}: {what} drag ratio {}",
                    sim.name,
                    r(k)
                );
            }
            worst = worst.max((r(3) - 1.0).abs());
            compared += 1;
        }
    }
    println!("worst total drag error {:.1} %", worst * 100.0);
    assert!(compared >= 15, "only {compared} flights compared");
}
