//! `nr check --fea` on an OpenRocket example: every body tube and fin set
//! gets FE checks, and where the FE model and the closed-form checks solve
//! the same problem (stress in a tube under end load and moment) they agree.

use nr_core::fea::ccx;
use nr_core::loads::{self, LoadOptions};
use nr_core::materials::{Aliases, Library};
use nr_core::ork::read_file;
use nr_core::strength::{self, StrengthOptions};
use std::path::PathBuf;

#[test]
fn fea_part_checks_match_closed_form() {
    if !ccx::available() {
        assert!(
            std::env::var("NR_REQUIRE_CCX").is_err(),
            "CalculiX required"
        );
        eprintln!("skipped: CalculiX not installed");
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let d = read_file(&root.join("validation/openrocket/examples/Two stage high power rocket.ork"))
        .unwrap();
    let lib = Library::load_dir(&root.join("materials/library")).unwrap();
    let aliases = Aliases::load(&root.join("materials/aliases.toml")).unwrap();
    let si = d
        .simulations
        .iter()
        .position(|s| s.branches.first().is_some_and(|b| !b.is_empty()))
        .unwrap();
    let l = loads::analyse(&d, si, &LoadOptions::default()).unwrap();
    let opts = StrengthOptions {
        fea: true,
        ..Default::default()
    };
    let st = strength::analyse(&d, &l, None, &lib, &aliases, &opts);
    let (mut tubes, mut fins) = (0, 0);
    for p in &st.parts {
        let get = |n: &str| p.checks.iter().find(|c| c.name == n);
        if let Some(fe) = get("FE tube stress") {
            tubes += 1;
            assert!(get("FE tube buckling").is_some());
            // Both details start "… stress X.X MPa"; compare the numbers.
            let num = |s: &str| -> f64 {
                let i = s.find(" MPa").unwrap();
                s[..i].rsplit(' ').next().unwrap().parse().unwrap()
            };
            let closed = num(&get("airframe stress").unwrap().detail);
            let fe = num(&fe.detail);
            assert!(
                (fe / closed - 1.0).abs() < 0.05,
                "{}: FE {fe} vs {closed}",
                d.components[p.component].name
            );
        }
        if p.checks.iter().any(|c| c.name == "FE fin flutter") {
            fins += 1;
            assert!(get("FE fin stress").is_some());
        }
    }
    assert!(tubes >= 6 && fins == 2, "{tubes} tubes, {fins} fin sets");
}
