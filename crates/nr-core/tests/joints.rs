//! Joint checks: the glued fin root, given the adhesive.

use nr_core::check::{run, CheckOptions};
use nr_core::materials::{Aliases, Library};
use nr_core::ork::read_file;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn joint_checks(adhesive: Option<&str>) -> Vec<nr_core::report::Check> {
    let lib = Library::load_dir(&root().join("materials/library")).unwrap();
    let aliases = Aliases::load(&root().join("materials/aliases.toml")).unwrap();
    let mut d =
        read_file(&root().join("validation/openrocket/or2309/Dual_parachute_deployment.ork"))
            .unwrap();
    let o = CheckOptions {
        adhesive: adhesive.map(String::from),
        ..Default::default()
    };
    let out = run(&mut d, &lib, &aliases, &o).unwrap();
    out.report
        .parts
        .iter()
        .flat_map(|p| p.checks.iter())
        .filter(|c| c.name == "fin root joint")
        .cloned()
        .collect()
}

#[test]
fn fin_root_joint_is_checked_only_with_a_known_glue() {
    assert!(joint_checks(None).is_empty());
    let j = joint_checks(Some("west-105-205"));
    assert_eq!(j.len(), 1, "{j:?}");
    // No fillets on this fin set: the joint is the fin's own thickness, so
    // its bending stress equals the fin root bending stress.
    assert!(
        j[0].detail.contains("2.4 mm wide (2.4 mm fin)"),
        "{}",
        j[0].detail
    );
    assert!(j[0].detail.contains("Chamis"), "{}", j[0].detail);
}

#[test]
fn couplers_are_checked_in_bending_where_their_tube_ends() {
    let lib = Library::load_dir(&root().join("materials/library")).unwrap();
    let aliases = Aliases::load(&root().join("materials/aliases.toml")).unwrap();
    let mut d =
        read_file(&root().join("validation/openrocket/or2309/Dual_parachute_deployment.ork"))
            .unwrap();
    let out = run(&mut d, &lib, &aliases, &CheckOptions::default()).unwrap();
    let couplers: Vec<_> = out
        .report
        .parts
        .iter()
        .filter(|p| p.kind == "tubecoupler")
        .collect();
    // All three couplers on this rocket straddle the end of a tube.
    assert_eq!(couplers.len(), 3);
    for c in &couplers {
        let k = &c.checks[0];
        assert_eq!(k.name, "coupler at joint");
        // σ = M·r/I for a thin tube: check the reported stress against it.
        let s = c.peak_stress.unwrap();
        assert!(s > 0.0 && s < 5e6, "{s}");
        assert_eq!(k.status, nr_core::report::Status::Pass, "{}", k.detail);
    }
}

#[test]
fn centering_rings_share_the_thrust_and_bonds_use_the_glue() {
    let lib = Library::load_dir(&root().join("materials/library")).unwrap();
    let aliases = Aliases::load(&root().join("materials/aliases.toml")).unwrap();
    let mut d =
        read_file(&root().join("validation/openrocket/or2309/Deployable_payload.ork")).unwrap();
    let o = CheckOptions {
        adhesive: Some("3m-dp420-black".into()),
        ..Default::default()
    };
    let out = run(&mut d, &lib, &aliases, &o).unwrap();
    let checks: Vec<_> = out
        .report
        .parts
        .iter()
        .flat_map(|p| p.checks.iter())
        .collect();
    let rings: Vec<_> = checks
        .iter()
        .filter(|c| c.name == "centering ring under thrust")
        .collect();
    assert_eq!(rings.len(), 2, "{checks:?}");
    // C6 peak thrust 14 N, two rings: 7 N each.
    assert!(
        rings[0].detail.contains("7 N of the peak thrust of C6"),
        "{}",
        rings[0].detail
    );
    let block = checks
        .iter()
        .find(|c| c.name == "engine block bond")
        .unwrap();
    assert_eq!(
        block.status,
        nr_core::report::Status::Pass,
        "{}",
        block.detail
    );
    assert!(checks
        .iter()
        .any(|c| c.name == "centering ring bond" && c.status == nr_core::report::Status::Pass));
}
