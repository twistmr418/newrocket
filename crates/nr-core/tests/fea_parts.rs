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

/// A thin plastic nose carrying its load as surface pressure. The closed
/// form takes only the axial (meridional) stress; real pressure also
/// squeezes the cone round its circumference, with a hoop stress about
/// twice as large, so the FE von Mises stress is up to √3 times higher.
#[test]
fn fea_nose_follows_closed_form() {
    if !ccx::available() {
        assert!(
            std::env::var("NR_REQUIRE_CCX").is_err(),
            "CalculiX required"
        );
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let d = read_file(&root.join("validation/openrocket/examples/Clustered motors.ork")).unwrap();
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
    let nose = st
        .parts
        .iter()
        .find(|p| d.components[p.component].kind == "nosecone")
        .unwrap();
    let get = |n: &str| nose.checks.iter().find(|c| c.name == n).unwrap();
    let num = |s: &str| -> f64 {
        let i = s.find(" MPa").unwrap();
        s[..i].rsplit(' ').next().unwrap().parse().unwrap()
    };
    let (fe, closed) = (
        num(&get("FE nose stress").detail),
        nose.peak_stress.unwrap() / 1e6,
    );
    assert!(
        fe > 0.9 * closed && fe < 2.2 * closed,
        "FE {fe} vs closed form {closed}"
    );
    assert!(get("FE nose buckling").detail.contains("buckling factor"));
    assert!(!nose.fe_map.is_empty());
}

/// `--fea --conduction` on the supersonic example with aluminium parts
/// (the library has 6061-T6 strength, modulus and expansion when hot):
/// every tube, the nose and the fin set get a thermal-stress check. Tubes
/// and noses are free to expand, so their nearly even temperatures give
/// almost no stress; fins are held at the root, so they carry about
/// E α ΔT.
#[test]
fn thermal_stress_on_aluminium_example() {
    use nr_core::heating::{self, HeatingOptions};
    if !ccx::available() {
        assert!(
            std::env::var("NR_REQUIRE_CCX").is_err(),
            "CalculiX required"
        );
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let d = read_file(&root.join("validation/openrocket/examples/Dual parachute deployment.ork"))
        .unwrap();
    let lib = Library::load_dir(&root.join("materials/library")).unwrap();
    let mut aliases = Aliases::load(&root.join("materials/aliases.toml")).unwrap();
    for part in ["Nose cone", "Body tube", "Trapezoidal fin set"] {
        aliases.parts.push((part.into(), "al-6061-t6".into()));
    }
    // The Mach 1.13 flight.
    let si = d
        .simulations
        .iter()
        .position(|s| s.name == "Simulation 3")
        .unwrap();
    let heat = heating::analyse(
        &d,
        si,
        &lib,
        &aliases,
        &HeatingOptions {
            fin_conduction: true,
            nose_conduction: true,
            ..Default::default()
        },
    )
    .unwrap();
    let l = loads::analyse(&d, si, &LoadOptions::default()).unwrap();
    let opts = StrengthOptions {
        fea: true,
        ..Default::default()
    };
    let st = strength::analyse(&d, &l, Some(&heat), &lib, &aliases, &opts);
    let num = |s: &str| -> f64 {
        let i = s.find(" MPa").unwrap();
        s[..i].rsplit(' ').next().unwrap().parse().unwrap()
    };
    let mut seen = std::collections::BTreeMap::new();
    for p in &st.parts {
        for c in p
            .checks
            .iter()
            .filter(|c| c.name.contains("thermal stress"))
        {
            let s = num(&c.detail);
            eprintln!("{}: {} {s} MPa", c.name, d.components[p.component].name);
            *seen.entry(c.name.clone()).or_insert(0) += 1;
            match c.name.as_str() {
                "FE tube thermal stress" | "FE nose thermal stress" => {
                    assert!(s < 2.0, "{}", c.detail)
                }
                "FE fin thermal stress" => {
                    // E α ΔT for ΔT 20–60 K.
                    assert!((30.0..100.0).contains(&s), "{}", c.detail)
                }
                other => panic!("unexpected {other}"),
            }
        }
    }
    assert_eq!(seen.get("FE tube thermal stress"), Some(&4), "{seen:?}");
    assert_eq!(seen.get("FE nose thermal stress"), Some(&1), "{seen:?}");
    assert_eq!(seen.get("FE fin thermal stress"), Some(&1), "{seen:?}");
}
