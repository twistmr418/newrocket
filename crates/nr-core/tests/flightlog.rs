//! Altimeter logs: a simulated flight written out as a baro log must come
//! back with the drag and parachute factors it was flown with.

use nr_core::flightlog::{compare, parse};
use nr_core::ork::read_file;
use nr_core::sim::{simulate, SimOptions};
use std::fmt::Write;
use std::path::PathBuf;

#[test]
fn calibration_recovers_the_factors_a_flight_was_flown_with() {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../validation/openrocket/examples/A simple model rocket.ork");
    let d = read_file(&p).unwrap();
    let base = SimOptions::from_simulation(&d.simulations[0]);
    let mut flown = base.clone();
    flown.variation.drag = 1.3;
    flown.variation.recovery_drag = 0.8;
    let t = simulate(&d, &flown).unwrap();
    // Written like an Eggtimer: feet, 20 samples a second, starting on the
    // pad 2 s before launch, with a few lines of preamble.
    let mut csv = String::from("Eggtimer Quantum\nFlight 2\nT,Alt (ft),Other\n");
    let t0 = t.event_time("launch").unwrap_or(0.0);
    let mut next = -2.0;
    while next < -0.01 {
        writeln!(csv, "{next:.2},0,0").unwrap();
        next += 0.05;
    }
    for i in 0..t.time.len() {
        let tt = t.time[i] - t0;
        if tt + 1e-9 >= next {
            writeln!(csv, "{tt:.3},{:.2},0", t.altitude[i] / 0.3048).unwrap();
            next += 0.05;
        }
    }
    let log = parse(&csv).unwrap();
    let c = compare(&d, &base, &log).unwrap();
    let f = c.drag_factor.unwrap();
    assert!((f - 1.3).abs() < 0.03, "drag factor {f}");
    // Drag ×1.3 acts under canopy too: the parachute's net drag is ×1.04.
    let r = c.recovery_factor.unwrap();
    assert!((r - 1.3 * 0.8).abs() < 0.04, "recovery factor {r}");
    assert!((c.calibrated.apogee / c.measured.apogee - 1.0).abs() < 0.005);
    assert!((c.calibrated.descent / c.measured.descent - 1.0).abs() < 0.03);
    assert!(c.simulated.apogee > c.measured.apogee);
}
