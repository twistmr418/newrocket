//! Recovery loads on every OpenRocket example: the forces follow from the
//! stored flight, and the deployment and ground-hit speeds agree with the
//! values OpenRocket writes in its flight summary.

use nr_core::materials::{Aliases, Library};
use nr_core::ork::read_file;
use nr_core::recovery::{analyse, RecoveryOptions};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn recovery_speeds_match_openrocket_summary() {
    let lib = Library::load_dir(&root().join("materials/library")).unwrap();
    let aliases = Aliases::load(&root().join("materials/aliases.toml")).unwrap();
    let opts = RecoveryOptions::default();
    let (mut deploy_checked, mut land_checked) = (0, 0);
    for e in std::fs::read_dir(root().join("validation/openrocket/examples")).unwrap() {
        let path = e.unwrap().path();
        let d = read_file(&path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        for (si, sim) in d.simulations.iter().enumerate() {
            let Some(first) = sim.branches.first() else {
                continue;
            };
            if first.is_empty() {
                continue;
            }
            let r = analyse(&d, si, &lib, &aliases, &opts);
            for dep in &r.deployments {
                assert!(dep.steady_force >= 0.0 && dep.peak_force.is_finite());
                assert!(
                    (dep.peak_force - opts.opening_shock_factor * dep.steady_force).abs() < 1e-9,
                    "{name}: peak force must be the shock factor times steady drag"
                );
            }
            // OpenRocket keeps the speed at the last deployment in the sustainer branch.
            if let (Some(v_or), Some(dep)) = (
                sim.summary.get("deploymentvelocity"),
                r.deployments
                    .iter()
                    .filter(|x| x.branch == first.name)
                    .max_by(|a, b| a.time.total_cmp(&b.time)),
            ) {
                assert!(
                    (dep.velocity - v_or).abs() <= 0.05 * v_or.abs() + 0.5,
                    "{name} sim {si}: deployment speed {} vs OpenRocket {v_or}",
                    dep.velocity
                );
                deploy_checked += 1;
            }
            if let (Some(v_or), Some(l)) = (
                sim.summary.get("groundhitvelocity"),
                r.landings.iter().find(|l| l.branch == first.name),
            ) {
                assert!(
                    (l.velocity - v_or).abs() <= 0.05 * v_or.abs() + 0.5,
                    "{name} sim {si}: ground-hit speed {} vs OpenRocket {v_or}",
                    l.velocity
                );
                land_checked += 1;
            }
        }
    }
    assert!(
        deploy_checked >= 10,
        "only {deploy_checked} deployments compared"
    );
    assert!(land_checked >= 10, "only {land_checked} landings compared");
}
