//! RockSim files read by RocketCooker against the same files read by
//! OpenRocket 26 (source e91a3a29) and saved as .ork (validation/rocksim/*.or26.ork):
//! the same parts, in the same places, with the same masses.
//!
//! Known differences, where we keep what the RockSim file says:
//! - Launch lugs: OpenRocket sets the inner radius after a default 1 mm
//!   wall, so its lug is thicker than the file's OD and ID.
//! - Tube fins: OpenRocket allows at most 8 tubes.
//! - Trapezoid fins on a transition become freeform fins with a straight
//!   root here; OpenRocket's root follows the surface. Freeform fins on a
//!   sloping transition differ by up to 12 % in mass for the same reason.

use nr_core::design::Design;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../validation/rocksim")
}

fn summary(d: &Design) -> Vec<(String, f64, f64, f64)> {
    d.components
        .iter()
        .filter(|c| c.kind != "stage")
        .map(|c| (c.kind.clone(), c.x, c.length, c.mass))
        .collect()
}

#[test]
fn rocksim_files_read_as_openrocket_reads_them() {
    let mut worst = Vec::new();
    for e in std::fs::read_dir(dir()).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_none_or(|x| x != "rkt") {
            continue;
        }
        let stem = p.file_stem().unwrap().to_string_lossy().to_string();
        let ours = nr_core::rocksim::read(&std::fs::read_to_string(&p).unwrap())
            .unwrap_or_else(|e| panic!("{stem}: {e}"));
        let theirs = nr_core::ork::read_file(&dir().join(format!("{stem}.or26.ork"))).unwrap();
        let (a, b) = (summary(&ours), summary(&theirs));
        let kinds =
            |v: &Vec<(String, f64, f64, f64)>| v.iter().map(|x| x.0.clone()).collect::<Vec<_>>();
        if kinds(&a) != kinds(&b) {
            println!(
                "{stem}: parts differ\n ours   {:?}\n theirs {:?}",
                kinds(&a),
                kinds(&b)
            );
            worst.push(stem.clone());
            continue;
        }
        for ((k, xa, la, ma), (_, xb, lb, mb)) in a.iter().zip(&b) {
            let mass_tol = match k.as_str() {
                "launchlug" | "tubefinset" => f64::INFINITY,
                "freeformfinset" => 1e-4 + 0.15 * mb.abs(),
                _ => 1e-4 + 0.01 * mb.abs(),
            };
            let bad =
                (xa - xb).abs() > 1e-4 || (la - lb).abs() > 1e-4 || (ma - mb).abs() > mass_tol;
            if bad {
                println!("{stem}: {k} x {xa:.4}/{xb:.4} len {la:.4}/{lb:.4} mass {ma:.5}/{mb:.5}");
                worst.push(stem.clone());
            }
        }
    }
    assert!(worst.is_empty(), "differences in {worst:?}");
}

#[test]
fn rocksim_export_reads_back_the_same_rocket() {
    for e in std::fs::read_dir(dir()).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_none_or(|x| x != "rkt") {
            continue;
        }
        let stem = p.file_stem().unwrap().to_string_lossy().to_string();
        let (xml, _) = nr_core::rocksim::to_ork_xml(&std::fs::read_to_string(&p).unwrap()).unwrap();
        let first = nr_core::ork::parse_xml(&xml).unwrap();
        let rkt = nr_core::rocksim::from_ork(&xml, &first).unwrap();
        let again = nr_core::rocksim::read(&rkt).unwrap_or_else(|e| panic!("{stem}: {e}"));
        let (a, b) = (summary(&first), summary(&again));
        assert_eq!(
            a.iter().map(|x| &x.0).collect::<Vec<_>>(),
            b.iter().map(|x| &x.0).collect::<Vec<_>>(),
            "{stem}: parts"
        );
        for ((k, xa, la, ma), (_, xb, lb, mb)) in a.iter().zip(&b) {
            assert!(
                (xa - xb).abs() < 1e-6
                    && (la - lb).abs() < 1e-6
                    && (ma - mb).abs() < 1e-6 + 1e-4 * ma.abs(),
                "{stem} {k}: x {xa}/{xb} len {la}/{lb} mass {ma}/{mb}"
            );
        }
        let (ma, mb) = (first.motor_mounts.len(), again.motor_mounts.len());
        assert_eq!(ma, mb, "{stem}: motor mounts");
    }
}

#[test]
fn rocksim_simulations_bring_their_motors() {
    for f in ["rocksimTestRocket1.rkt", "TubeFins1.rkt"] {
        let d = nr_core::rocksim::read(&std::fs::read_to_string(dir().join(f)).unwrap()).unwrap();
        let motors: Vec<String> = d
            .motor_mounts
            .iter()
            .flat_map(|m| {
                m.motors
                    .values()
                    .map(|x| format!("{} {} {:?}", x.manufacturer, x.designation, x.delay))
            })
            .collect();
        println!(
            "{motors:?} sims {:?}",
            d.simulations.iter().map(|s| &s.name).collect::<Vec<_>>()
        );
        assert!(!motors.is_empty());
        assert_eq!(
            d.simulations.len(),
            d.motor_mounts.iter().map(|m| m.motors.len()).sum::<usize>()
        );
    }
}
