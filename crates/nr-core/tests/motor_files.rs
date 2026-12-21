//! Thrust curves from files that hold more than one motor.

use nr_core::motordb::MotorDb;
use nr_core::ork;
use std::path::Path;

/// Two motors from one `.eng` file must each keep their own curve.
#[test]
fn motors_from_one_file_keep_their_own_curves() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut d = ork::read_file(
        &root.join("../../validation/openrocket/examples/A simple model rocket.ork"),
    )
    .unwrap();
    // Forget the curves the file carries, and write our own for each motor.
    d.motor_data.clear();
    let mut wanted = Vec::new();
    for m in d.motor_mounts.iter().flat_map(|m| m.motors.values()) {
        let row = (m.designation.clone(), m.diameter, m.length);
        if !wanted.contains(&row) {
            wanted.push(row);
        }
    }
    assert!(wanted.len() >= 2, "{wanted:?}");
    let text: String = wanted
        .iter()
        .enumerate()
        .map(|(i, (name, dia, len))| {
            format!(
                "{name} {:.1} {:.1} 0 0.01 0.02 Estes\n0.1 {}\n1.0 0\n",
                dia * 1000.0,
                len * 1000.0,
                10 * (i + 1)
            )
        })
        .collect();
    let file = std::env::temp_dir().join(format!("nr-two-motors-{}.eng", std::process::id()));
    std::fs::write(&file, text).unwrap();
    let mut db = MotorDb::default();
    db.add_path(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    d.fill_motors(&db);
    for m in d.motor_mounts.iter().flat_map(|m| m.motors.values()) {
        let i = wanted.iter().position(|w| w.0 == m.designation).unwrap();
        let curve = d.motor_for(m).expect("a curve");
        let peak = curve.thrust.iter().cloned().fold(0.0, f64::max);
        assert_eq!(curve.designation, m.designation);
        assert!((peak - 10.0 * (i + 1) as f64).abs() < 1e-9);
    }
}
