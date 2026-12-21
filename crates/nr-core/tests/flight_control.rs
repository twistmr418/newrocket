//! Roll, and what OpenRocket calls simulation extensions, against the
//! flights OpenRocket 26.11 itself stored in its example files.

use nr_core::design::{Design, FlightBranch};
use nr_core::sim::{simulate, SimOptions, Trajectory};

fn example(name: &str) -> Design {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../validation/openrocket/examples")
        .join(name);
    nr_core::ork::read_file(&p).unwrap()
}

fn fly(d: &Design, sim: usize) -> Trajectory {
    let mut o = SimOptions::from_simulation(&d.simulations[sim]);
    o.turbulence = 0.0;
    simulate(d, &o).unwrap()
}

fn at(time: &[f64], v: &[f64], t: f64) -> f64 {
    let i = time.partition_point(|x| *x < t).clamp(1, time.len() - 1);
    let f = (t - time[i - 1]) / (time[i] - time[i - 1]);
    v[i - 1] + f * (v[i] - v[i - 1])
}

fn stored(b: &FlightBranch, column: &str, t: f64) -> f64 {
    at(b.column("time").unwrap(), b.column(column).unwrap(), t)
}

#[test]
fn canted_fins_spin_the_rocket_as_openrocket_says() {
    let d = example("Simulation extensions.ork");
    let ours = fly(&d, 0);
    for t in [2.0, 3.0, 4.5, 6.0, 9.0, 12.0, 15.0, 18.0] {
        let or = stored(&d.simulations[0].branches[0], "roll_rate", t);
        let us = at(&ours.time, &ours.roll_rate, t);
        println!("{t}: {us:.3} vs {or:.3}");
        assert!((us / or - 1.0).abs() < 0.05, "t={t}: {us} vs {or}");
    }
}

/// OpenRocket's stored flights with its roll controller, and with its roll
/// controller and air-start.
#[test]
fn roll_control_and_air_start_match_openrocket() {
    let d = example("Simulation extensions.ork");
    for sim in [1, 2] {
        let ours = fly(&d, sim);
        assert!(ours.warnings.is_empty(), "{:?}", ours.warnings);
        let apogee = d.simulations[sim].summary["maxaltitude"];
        println!("sim {sim}: apogee {:.0} vs {apogee:.0}", ours.apogee());
        assert!((ours.apogee() / apogee - 1.0).abs() < 0.02);
        for t in [1.5, 3.0, 6.0, 12.0] {
            let or = stored(&d.simulations[sim].branches[0], "roll_rate", t);
            let us = at(&ours.time, &ours.roll_rate, t);
            println!("  {t}: {us:.3} vs {or:.3}");
            assert!((us - or).abs() < 0.1, "t={t}: {us} vs {or}");
        }
    }
    let ours = fly(&d, 2);
    assert!(ours.altitude[0] > 100.0 && ours.airspeed[0] > 49.0);
}

/// The scripts in OpenRocket's example file run unchanged. The file keeps
/// them switched off (OpenRocket asks before it trusts a script), so its
/// stored flights are the ones without them.
#[test]
fn openrockets_own_scripts_run() {
    let mut d = example("Simulation scripting.ork");
    for sim in [1, 2] {
        let off = fly(&d, sim);
        let or = stored(&d.simulations[sim].branches[0], "roll_rate", 6.0);
        assert!((at(&off.time, &off.roll_rate, 6.0) / or - 1.0).abs() < 0.02);
        for e in &mut d.simulations[sim].extensions {
            e.entries.insert("enabled".into(), "true".into());
        }
        let on = fly(&d, sim);
        assert!(on.warnings.is_empty(), "{:?}", on.warnings);
        // The controller stops the spin.
        assert!(at(&on.time, &on.roll_rate, 6.0).abs() < 0.01 * or);
        if sim == 2 {
            assert!(on.altitude[0] > 100.0 && on.airspeed[0] > 49.0);
        }
    }
}

fn with_script(source: &str) -> Result<Trajectory, String> {
    let d = example("Dual parachute deployment.ork");
    let mut o = SimOptions::from_simulation(&d.simulations[0]);
    o.turbulence = 0.0;
    o.extensions = vec![nr_core::design::Extension {
        id: "info.openrocket.core.simulation.extension.impl.ScriptingExtension".into(),
        entries: [("script".to_string(), source.to_string())].into(),
    }];
    simulate(&d, &o)
}

#[test]
fn a_script_can_steer_the_flight() {
    let plain = with_script("function step(rocket) {}").unwrap();
    // Air brakes above 200 m.
    let braked = with_script(
        "function step(rocket) { rocket.setDrag(rocket.altitude > 200 && !rocket.pastApogee ? 3 : 1); }",
    )
    .unwrap();
    assert!(braked.apogee() < 0.95 * plain.apogee());
    let main = "Elliptical 12-Gore 42\\\" Parachute";
    let early = with_script(&format!(
        "let done = false; function step(rocket) {{ if (rocket.time > 3 && !done) {{ rocket.deploy(\"{main}\"); print('out at', rocket.time > 3); done = true; }} }}"
    ))
    .unwrap();
    let t = early.event_time("recoverydevicedeployment").unwrap();
    assert!((3.0..3.2).contains(&t), "{t}");
    assert_eq!(early.warnings, ["flight script: out at true"]);
    let stopped = with_script("function step(r) { if (r.time > 2) r.stop(); }").unwrap();
    assert!(*stopped.time.last().unwrap() < 2.2);
}

#[test]
fn mistakes_in_a_script_are_explained() {
    let says = |s: &str, part: &str| {
        let e = with_script(s).unwrap_err();
        assert!(e.contains(part), "{e}");
    };
    says("function step(rocket) { while (true) {} }", "never ends");
    says("function step(rocket { }", "script failed");
    says(
        "function step(rocket) { rocket.deploy('Nope'); }",
        "no parachute or streamer named 'Nope'",
    );
    says(
        "function step(rocket) { rocket.setCant('x', NaN); }",
        "needs a number",
    );
    says(
        "function postStep(status) { status.getEventQueue(); }",
        "doesn't have",
    );
    says("function preWindModel(status) {}", "doesn't call");
    says("var a = 1;", "step(rocket)");
}

#[test]
fn control_settings_survive_the_file() {
    use nr_core::design::Extension;
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../validation/openrocket/examples/Dual parachute deployment.ork");
    let mut f = nr_core::orkedit::OrkFile::open_path(&p).unwrap();
    let want = vec![
        Extension {
            id: "info.openrocket.core.simulation.extension.example.AirStart".into(),
            entries: [("launchAltitude".to_string(), "250".to_string())].into(),
        },
        Extension {
            id: "info.openrocket.core.simulation.extension.impl.ScriptingExtension".into(),
            entries: [
                ("enabled".to_string(), "true".to_string()),
                (
                    "script".to_string(),
                    "function step(r) { if (r.time < 1 && \"<&>\") r.setDrag(1); }".to_string(),
                ),
            ]
            .into(),
        },
    ];
    f.set_extensions(1, &want).unwrap();
    let d = nr_core::ork::read_bytes(&f.to_bytes()).unwrap();
    assert_eq!(d.simulations[1].extensions, want);
    assert!(
        d.simulations[1].branches.is_empty(),
        "stored flight dropped"
    );
    assert!(!d.simulations[0].branches.is_empty());
    assert!(fly(&d, 1).altitude[0] > 250.0);
    // A script that can't start is refused and changes nothing.
    let mut bad = want.clone();
    bad[1].entries.insert("script".into(), "function (".into());
    assert!(f.set_extensions(1, &bad).is_err());
    assert_eq!(f.design().unwrap().simulations[1].extensions, want);
    f.set_extensions(1, &[]).unwrap();
    assert!(f.design().unwrap().simulations[1].extensions.is_empty());
}
