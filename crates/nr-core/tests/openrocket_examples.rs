//! Cross-code check: every part's absolute position and length, as read by
//! our .ork reader, must match what OpenRocket itself computes for the same
//! file. Reference values in `validation/openrocket/positions.csv` were
//! produced by OpenRocket 26.11.beta.01 with `DumpPositionsTest.java`.

use nr_core::design::Geometry;
use nr_core::ork::read_file;
use std::collections::HashMap;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../validation/openrocket")
}

#[test]
fn positions_match_openrocket() {
    let csv = std::fs::read_to_string(dir().join("positions.csv")).unwrap();
    let mut by_file: HashMap<String, Vec<(String, String, f64, f64)>> = HashMap::new();
    for line in csv.lines().skip(1) {
        let f: Vec<&str> = line.split(',').collect();
        by_file.entry(f[0].into()).or_default().push((
            f[1].into(),
            f[2].into(),
            f[3].parse().unwrap(),
            f[4].parse().unwrap(),
        ));
    }
    assert!(by_file.len() >= 16);
    let mut failures = Vec::new();
    let mut checked = 0;
    for (file, rows) in &by_file {
        let d =
            read_file(&dir().join("examples").join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        for (id, kind, x, len) in rows {
            let ours = if kind == "AxialStage" {
                d.stages
                    .iter()
                    .find(|s| &s.id == id)
                    .map(|s| (s.x, s.length))
            } else {
                d.components.iter().find(|c| &c.id == id).map(|c| {
                    // OpenRocket reports a canted fin set's location after
                    // rotating it about its mid-chord: x + c/2 (1 − cos δ).
                    let shift = match &c.geometry {
                        Geometry::FinSet { cant, .. } => 0.5 * c.length * (1.0 - cant.cos()),
                        _ => 0.0,
                    };
                    (c.x + shift, c.length)
                })
            };
            match ours {
                None => failures.push(format!("{file}: {kind} {id} missing")),
                Some((ox, ol)) => {
                    checked += 1;
                    if (ox - x).abs() > 1e-6 || (ol - len).abs() > 1e-6 {
                        failures.push(format!(
                            "{file}: {kind} {id}: x {ox:.6} vs {x:.6}, length {ol:.6} vs {len:.6}"
                        ));
                    }
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {checked} parts differ from OpenRocket:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn every_example_has_flight_data() {
    for e in std::fs::read_dir(dir().join("examples")).unwrap() {
        let p = e.unwrap().path();
        let d = read_file(&p).unwrap();
        let sim = d
            .simulations
            .iter()
            .find(|s| s.branches.iter().any(|b| !b.is_empty()));
        let sim = sim.unwrap_or_else(|| panic!("{}: no stored flight", p.display()));
        let b = &sim.branches[0];
        for col in [
            "time",
            "altitude",
            "velocity_total",
            "mach_number",
            "aoa",
            "air_temperature",
            "air_pressure",
        ] {
            assert!(
                b.column(col).is_some(),
                "{}: missing column {col}",
                p.display()
            );
        }
        let apogee = b.max("altitude").unwrap();
        let stored = sim.summary["maxaltitude"];
        assert!(
            (apogee - stored).abs() < 0.01 * stored.max(1.0),
            "{}: apogee {apogee} vs summary {stored}",
            p.display()
        );
    }
}

/// The same stored flight exported by OpenRocket as CSV, in SI and in
/// imperial units, must read back to the values stored in the .ork file.
#[test]
fn csv_exports_match_stored_flight() {
    let d = read_file(&dir().join("examples/Dual parachute deployment.ork")).unwrap();
    let stored = &d.simulations[0].branches[0];
    for (file, rel) in [
        ("dual-parachute-si.csv", 1e-5),
        ("dual-parachute-imperial.csv", 1e-4),
    ] {
        let text = std::fs::read_to_string(dir().join("flights").join(file)).unwrap();
        let b = nr_core::flightcsv::parse(&text).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(b.len(), stored.len(), "{file}: row count");
        assert!(
            b.events.iter().any(|e| e.kind == "apogee"),
            "{file}: apogee event"
        );
        for col in [
            "altitude",
            "velocity_total",
            "acceleration_total",
            "mach_number",
            "aoa",
            "air_temperature",
            "air_pressure",
            "mass",
            "drag_force",
            "thrust_force",
        ] {
            let (a, s) = (b.column(col).unwrap(), stored.column(col).unwrap());
            let scale = s
                .iter()
                .copied()
                .filter(|v| v.is_finite())
                .fold(0.0_f64, |m, v| m.max(v.abs()))
                .max(1e-9);
            for (i, (x, y)) in a.iter().zip(s).enumerate() {
                if y.is_finite() {
                    assert!(
                        (x - y).abs() <= rel * scale + 2e-6 * scale.max(1.0),
                        "{file} {col}[{i}]: {x} vs {y}"
                    );
                }
            }
        }
    }
}

/// Our mass estimates against OpenRocket's own, part by part, for parts
/// that matter structurally. Reports the spread; fails on gross errors.
#[test]
fn masses_match_openrocket() {
    let csv = std::fs::read_to_string(dir().join("positions.csv")).unwrap();
    let mut worst: Vec<(f64, String)> = Vec::new();
    let mut total = (0.0, 0.0);
    for line in csv.lines().skip(1) {
        let f: Vec<&str> = line.split(',').collect();
        let (file, id, kind) = (f[0], f[1], f[2]);
        let (mass, cg): (f64, f64) = (f[5].parse().unwrap(), f[6].parse().unwrap());
        if kind == "AxialStage" || mass < 1e-4 {
            continue;
        }
        let d = read_file(&dir().join("examples").join(file)).unwrap();
        let Some(c) = d.components.iter().find(|c| c.id == id) else {
            continue;
        };
        total.0 += mass;
        total.1 += c.mass;
        let rel = (c.mass - mass).abs() / mass;
        worst.push((
            rel,
            format!(
                "{file}: {kind} '{}' ours {:.4} kg vs {:.4} kg, cg {:.4} vs {:.4}",
                c.name, c.mass, mass, c.cg, cg
            ),
        ));
    }
    worst.sort_by(|a, b| b.0.total_cmp(&a.0));
    let report: Vec<String> = worst
        .iter()
        .take(15)
        .map(|(r, s)| format!("{:5.1}% {s}", r * 100.0))
        .collect();
    let within_5 = worst.iter().filter(|(r, _)| *r <= 0.05).count();
    eprintln!(
        "{within_5} of {} parts within 5 %; total {:.3} vs {:.3} kg\n{}",
        worst.len(),
        total.1,
        total.0,
        report.join("\n")
    );
    assert!(
        (total.1 - total.0).abs() / total.0 < 0.02,
        "total mass off by more than 2 %"
    );
    assert!(
        within_5 as f64 >= 0.97 * worst.len() as f64,
        "fewer than 97 % of parts within 5 %"
    );
}
