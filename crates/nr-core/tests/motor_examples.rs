//! Thrust curves read from the example files reproduce the thrust and
//! motor mass OpenRocket 23.09 recorded at lift-off.

use nr_core::ork::read_file;
use std::path::PathBuf;

#[test]
fn motors_match_openrocket_2309() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut compared = 0;
    let mut entries: Vec<_> = std::fs::read_dir(root.join("validation/openrocket/or2309"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        let d = read_file(&path).unwrap();
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        assert!(!d.motor_data.is_empty(), "{name}: no thrust curves read");
        for sim in &d.simulations {
            let config = sim.motor_config.as_deref().or(d.default_config.as_deref());
            // Motors lit at launch.
            let lit: Vec<_> = d
                .motor_mounts
                .iter()
                .filter_map(|m| {
                    let mm = m.motors.get(config?)?;
                    let ign = mm.ignition.as_ref().unwrap_or(&m.ignition);
                    let at_launch = matches!(ign.event.as_str(), "automatic" | "launch")
                        && ign.delay == 0.0
                        && d.components[m.component].stage == d.stages.len() - 1;
                    at_launch.then(|| (m.count as f64 * d.copies(m.component), d.motor_for(mm)))
                })
                .collect();
            if lit.is_empty() || lit.iter().any(|(_, m)| m.is_none()) {
                continue;
            }
            let Some(b) = sim.branches.first() else {
                continue;
            };
            let (Some(t), Some(thrust)) = (b.column("time"), b.column("thrust_force")) else {
                continue;
            };
            // Loaded motor mass at lift-off, where every motor lights at
            // launch (the file rounds masses to the gram).
            let all_motors = d
                .motor_mounts
                .iter()
                .filter(|m| config.is_some_and(|c| m.motors.contains_key(c)))
                .count();
            if let (Some(mm), true) = (b.column("motor_mass"), all_motors == lit.len()) {
                let ours: f64 = lit.iter().map(|(n, m)| n * m.unwrap().mass_at(t[0])).sum();
                assert!(
                    (ours - mm[0]).abs() < 0.0006 + 0.005 * mm[0],
                    "{name}/{}: motor mass {ours} vs {}",
                    sim.name,
                    mm[0]
                );
            }
            // Early burn only: OpenRocket stores a thrust averaged over each step.
            for i in 1..t.len() {
                if t[i] > 0.3 * lit[0].1.unwrap().burn_time() {
                    break;
                }
                let ours: f64 = lit
                    .iter()
                    .map(|(n, m)| n * m.unwrap().average_thrust(t[i - 1], t[i]))
                    .sum();
                let theirs = thrust[i];
                if theirs > 5.0 {
                    let r = ours / theirs;
                    assert!(
                        (r - 1.0).abs() < 0.01,
                        "{name}/{} t={:.3}: thrust ratio {r}",
                        sim.name,
                        t[i]
                    );
                    compared += 1;
                }
            }
        }
    }
    assert!(compared > 20, "only {compared} samples");
}
