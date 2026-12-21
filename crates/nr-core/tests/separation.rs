//! The pull on a nose cone's joint as the rocket slows down.

use nr_core::loads::{self, LoadOptions, LoadResult};
use nr_core::report::Status;
use nr_core::{ork, separation};
use std::path::Path;

fn load() -> (nr_core::design::Design, LoadResult) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../validation/openrocket/examples/Airstart timing.ork");
    let d = ork::read_file(&path).unwrap();
    let l = loads::analyse(&d, 0, &LoadOptions::default()).unwrap();
    (d, l)
}

/// The rocket's nose cone carries a heavy payload, so it keeps going while
/// drag holds the rest back. The pull is the payload's inertia less the
/// drag on the nose cone itself.
#[test]
fn a_heavy_nose_is_pulled_off_after_burnout() {
    let (d, l) = load();
    let p = separation::nose_pull(&d, &l).unwrap();
    let s = l.samples.iter().find(|s| s.time == p.time).unwrap();
    assert!(s.thrust < 1.0, "the worst pull comes after burnout");
    let front = s.mass - p.weight_behind / 9.80665;
    let inertia = front * s.drag / s.mass;
    assert!(p.force > 0.0 && p.force < inertia, "{p:?} vs {inertia}");
    // The nose cone's own drag is a minor part of the whole rocket's.
    assert!(inertia - p.force < 0.4 * s.drag);
}

#[test]
fn the_joint_is_judged_by_what_it_holds() {
    let (mut d, l) = load();
    let p = separation::nose_pull(&d, &l).unwrap();
    assert_eq!(separation::check(&d, &p, 1.5).status, Status::Marginal);
    d.components[p.component].name = "Nose cone, held 40 lb".into();
    assert_eq!(separation::check(&d, &p, 1.5).status, Status::Pass);
    d.components[p.component].name = "Nose cone, held 5 lb".into();
    assert_eq!(separation::check(&d, &p, 1.5).status, Status::Fail);
}

/// While the motor pushes, the nose cone is pressed on, not pulled off.
#[test]
fn thrust_holds_the_nose_on() {
    let (d, mut l) = load();
    l.samples.retain(|s| s.thrust > s.drag);
    let p = separation::nose_pull(&d, &l).unwrap();
    assert!(p.force <= 0.0, "{p:?}");
    assert_eq!(separation::check(&d, &p, 1.5).status, Status::Pass);
}
