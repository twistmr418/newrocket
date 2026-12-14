//! Monte Carlo dispersion on OpenRocket's example designs.

use nr_core::montecarlo::{run, Distribution, Parameter, Settings};
use nr_core::ork::read_file;
use nr_core::sim::{simulate, SimOptions};
use std::path::PathBuf;

fn example(name: &str) -> nr_core::design::Design {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../validation/openrocket/examples")
        .join(format!("{name}.ork"));
    read_file(&p).unwrap()
}

#[test]
fn zero_spread_repeats_the_nominal_flight() {
    let d = example("A simple model rocket");
    // Without turbulence: every run is the nominal flight.
    let mut base = SimOptions::from_simulation(&d.simulations[0]);
    base.turbulence = 0.0;
    let nominal = simulate(&d, &base).unwrap();
    let s = Settings {
        runs: 3,
        seed: 5,
        uncertainties: vec![],
    };
    let r = run(&d, &base, &s);
    for x in &r.runs {
        assert!(x.error.is_none());
        assert_eq!(x.apogee, nominal.apogee());
        assert_eq!(x.landings[0].east, nominal.position_en[0]);
    }
    // With it, each run meets its own gusts: landings differ a little.
    base.turbulence = 0.2;
    let r = run(&d, &base, &s);
    let east: Vec<f64> = r.runs.iter().map(|x| x.landings[0].east).collect();
    assert!(east[0] != east[1] && east[1] != east[2], "{east:?}");
    for x in &r.runs {
        assert!((x.apogee - nominal.apogee()).abs() < 0.03 * nominal.apogee());
    }
}

#[test]
fn variations_move_the_flight_the_right_way() {
    let d = example("A simple model rocket");
    let base = SimOptions::from_simulation(&d.simulations[0]);
    let nominal = simulate(&d, &base).unwrap().apogee();
    let one = |p: Parameter, v: f64| {
        let s = Settings {
            runs: 1,
            seed: 1,
            uncertainties: vec![(p, Distribution::Uniform, 1e-12)],
        };
        let mut sample = nr_core::montecarlo::samples(&s).remove(0);
        sample
            .values
            .iter_mut()
            .for_each(|x| x.1 = if x.0 == p { v } else { 0.0 });
        simulate(&d, &sample.apply(&base)).unwrap()
    };
    assert!(one(Parameter::Thrust, 0.1).apogee() > nominal * 1.05);
    assert!(one(Parameter::AxialDrag, 0.2).apogee() < nominal);
    assert!(one(Parameter::TotalMass, 0.2).apogee() < nominal);
    assert!(one(Parameter::AirDensity, -0.2).apogee() > nominal);
    let slow = one(Parameter::RecoveryDrag, -0.3);
    let base_t = simulate(&d, &base).unwrap();
    assert!(-slow.velocity_z.last().unwrap() > -base_t.velocity_z.last().unwrap() * 1.1);
    let late = one(Parameter::DeploymentDelay, 1.0);
    assert!(
        late.event_time("recoverydevicedeployment").unwrap()
            > base_t.event_time("recoverydevicedeployment").unwrap() + 0.99
    );
    // Stronger wind carries the rocket further.
    let windy = one(Parameter::WindSpeed, 2.0);
    let r = |t: &nr_core::sim::Trajectory| t.position_en[0].hypot(t.position_en[1]);
    assert!(r(&windy) > r(&base_t));
}

#[test]
fn dispersion_of_a_parallel_booster_flight() {
    let d = example("Parallel booster staging");
    let base = SimOptions::from_simulation(&d.simulations[0]);
    let nominal = simulate(&d, &base).unwrap().apogee();
    let mut s = Settings::typical();
    s.runs = 40;
    let a = run(&d, &base, &s);
    let b = run(&d, &base, &s);
    assert_eq!(a.failed(), 0);
    let ap = a.apogee().unwrap();
    assert_eq!(ap, b.apogee().unwrap(), "same seed, same results");
    assert!(
        (ap.mean / nominal - 1.0).abs() < 0.03,
        "{} vs {nominal}",
        ap.mean
    );
    assert!(ap.sd > 0.01 * nominal && ap.sd < 0.1 * nominal);
    let bodies: Vec<_> = a.dispersions().into_iter().map(|d| (d.body, d.n)).collect();
    assert_eq!(bodies.len(), 2, "{bodies:?}");
    assert!(bodies.iter().all(|b| b.1 == 40));
}
