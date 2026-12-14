//! The optimizer on OpenRocket's simple example rocket.

use nr_core::optimize::{run, Goal, Options, Variable};
use nr_core::orkedit::OrkFile;
use std::path::Path;

const FILE: &str = "../../validation/openrocket/examples/A simple model rocket.ork";
const TUBE: &str = "23676342-cab1-4180-bdc3-645af8cec2ca";
const FINS: &str = "9acd3480-76fb-4d48-b203-ce394d8c3d8e";
const WADDING: &str = "9e56185b-6429-41e9-ab4d-7f869ee1a86b";

fn file() -> OrkFile {
    OrkFile::open_path(&Path::new(env!("CARGO_MANIFEST_DIR")).join(FILE)).unwrap()
}

fn load(f: &OrkFile) -> Result<nr_core::design::Design, String> {
    f.design().map_err(|e| e.to_string())
}

fn options(goal: Goal, vars: Vec<Variable>) -> Options {
    Options {
        variables: vars,
        goal,
        sim: 2,
        min_stability: Some(1.0),
        max_stability: None,
        must_pass: false,
        max_evaluations: 80,
    }
}

fn var(part: &str, property: &str, min: f64, max: f64) -> Variable {
    Variable {
        part: part.into(),
        property: property.into(),
        min,
        max,
    }
}

#[test]
fn reaches_a_target_apogee_with_ballast() {
    let f = file();
    // Ballast in the wadding slot: more mass, lower apogee.
    let o = options(
        Goal::TargetApogee(200.0),
        vec![var(WADDING, "mass", 0.0, 0.1)],
    );
    let (out, best) = run(&f, &o, &load, &|_| Ok("pass".into()), &mut |_, _, _| true).unwrap();
    println!(
        "{:?} -> {:?} ({} flights) {}",
        out.start.apogee, out.best.apogee, out.trials, out.stopped
    );
    assert!(out.start.apogee > 250.0);
    assert!((out.best.apogee - 200.0).abs() < 5.0, "{}", out.best.apogee);
    // The returned file has the chosen value written in.
    let m = nr_core::optimize::current(&best, &o.variables[0]).unwrap();
    assert!((m - out.best.values[0]).abs() < 1e-9);
}

#[test]
fn keeps_the_stability_floor() {
    let f = file();
    // Smaller fins fly higher, until the margin floor stops them.
    let mut o = options(Goal::MaxApogee, vec![var(FINS, "height", 0.01, 0.08)]);
    o.min_stability = Some(1.5);
    let (out, _) = run(&f, &o, &load, &|_| Ok("pass".into()), &mut |_, _, _| true).unwrap();
    println!(
        "stab {} -> {}, apogee {} -> {}",
        out.start.stability, out.best.stability, out.start.apogee, out.best.apogee
    );
    assert!(out.best.stability >= 1.5 - 1e-9);
    assert!(out.best.apogee >= out.start.apogee);
}

#[test]
fn never_trades_a_passing_design_for_a_failing_one() {
    let f = file();
    // A stand-in check: designs longer than 0.4 m "fail".
    let check = |d: &mut nr_core::design::Design| {
        Ok(if d.length() > 0.4 {
            "fail".into()
        } else {
            "pass".into()
        })
    };
    let mut o = options(Goal::MaxApogee, vec![var(TUBE, "length", 0.15, 0.6)]);
    o.must_pass = true;
    let (out, best) = run(&f, &o, &load, &check, &mut |_, _, _| true).unwrap();
    let d = best.design().unwrap();
    println!(
        "length {} verdict {:?} checks {}",
        d.length(),
        out.best.verdict,
        out.checks
    );
    assert_eq!(out.best.verdict.as_deref(), Some("pass"));
    assert!(d.length() <= 0.4);
}
