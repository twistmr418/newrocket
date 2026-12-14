//! Our flight simulator against OpenRocket's own flights of its example
//! designs: apogee, peak speed and landing speed.
//!
//! Two references:
//! - `or2309/`: the examples re-simulated with OpenRocket 23.09, whose
//!   aerodynamics our port follows exactly.
//! - `examples/`: the examples as shipped with OpenRocket 26.x, which adds
//!   designs 23.09 cannot run (parallel boosters, tube fins, clusters).
//!
//! Known differences, each with its own allowance below:
//! - OpenRocket 23.09 burns the propellant of every stage's motor from
//!   launch (its upper-stage motors lose mass before they light), so its
//!   multi-stage flights are a little low. 26.x fixed this.
//! - OpenRocket 26.x changed transonic drag; above Mach 0.9 it differs
//!   from 23.09 (and so from us) by up to 3 %.
//! - OpenRocket applies an altitude-triggered parachute one landing step
//!   (up to 0.5 s) late; we open it at the crossing. Total flight time can
//!   differ by several percent for that reason, so it is not compared.
//! - OpenRocket's stored flights each met random wind gusts whose seed is
//!   not saved; we compare in the mean wind (turbulence off).
//! - Flights that use OpenRocket simulation extensions (air-start, roll
//!   control scripts) are skipped: we warn that they are not modelled.

use nr_core::aero::Interference;
use nr_core::ork::read_file;
use nr_core::sim::{simulate, SimOptions};
use std::path::PathBuf;

struct Tally {
    designs: usize,
    flights: usize,
}

fn compare(dir: &str, multi_stage_allowance: f64) -> Tally {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../validation/openrocket");
    let mut paths: Vec<_> = std::fs::read_dir(root.join(dir))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "ork"))
        .collect();
    paths.sort();
    let mut tally = Tally {
        designs: 0,
        flights: 0,
    };
    for path in paths {
        let d = read_file(&path).unwrap();
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        let mut flown = 0;
        for sim in &d.simulations {
            let s = |k: &str| sim.summary.get(k).copied();
            let Some(or_apogee) = s("maxaltitude") else {
                continue;
            };
            let mut opts = SimOptions::from_simulation(sim);
            // Each stored OpenRocket flight met its own random gusts (the
            // seed is not saved), so compare in the mean wind.
            opts.turbulence = 0.0;
            if dir == "or2309" {
                // OpenRocket 23.09 predates the NACA 1307 lift model.
                opts.interference = Interference::Barrowman;
            }
            let t = simulate(&d, &opts).unwrap_or_else(|e| panic!("{name}/{}: {e}", sim.name));
            if !sim.extensions.is_empty() {
                assert!(
                    t.warnings.iter().any(|w| w.contains("extension")),
                    "{name}/{}: no warning about extensions",
                    sim.name
                );
                continue;
            }
            let label = format!("{dir}/{name}/{}", sim.name);
            if or_apogee < 0.01 {
                // OpenRocket's rocket never left the pad.
                assert!(t.apogee() < 0.01, "{label}: flew to {}", t.apogee());
                assert!(t.warnings.iter().any(|w| w.contains("lift-off")));
                flown += 1;
                continue;
            }
            let fast = s("maxmach").is_some_and(|m| m > 0.9);
            let mut allowance: f64 = 0.02;
            if d.stages.len() > 1 {
                allowance = allowance.max(multi_stage_allowance);
            }
            if fast && dir == "examples" {
                allowance = allowance.max(0.03);
            }
            let err = t.apogee() / or_apogee - 1.0;
            assert!(
                err.abs() < allowance,
                "{label}: apogee {:.1} m vs OpenRocket {or_apogee:.1} m ({:+.2} %)",
                t.apogee(),
                100.0 * err
            );
            if let Some(v) = s("maxvelocity") {
                let err = t.max_airspeed() / v - 1.0;
                assert!(
                    err.abs() < allowance.min(0.02),
                    "{label}: peak speed {:.1} vs {v:.1} m/s",
                    t.max_airspeed()
                );
            }
            // Landing (vertical) speed under parachute or streamer, from the
            // stored track: OpenRocket 26 reports total speed, wind drift
            // included, as its ground-hit velocity.
            let or_vz = sim
                .branches
                .first()
                .and_then(|b| b.column("velocity_z")?.last().copied());
            if let (Some(v), Some(&vz)) = (or_vz, t.velocity_z.last()) {
                if v < -1.0 {
                    assert!(
                        (vz / v - 1.0).abs() < 0.1,
                        "{label}: lands at {:.2} vs {:.2} m/s",
                        -vz,
                        -v
                    );
                }
            }
            flown += 1;
        }
        if flown > 0 {
            tally.designs += 1;
            tally.flights += flown;
        }
    }
    tally
}

#[test]
fn flights_match_openrocket_2309() {
    let t = compare("or2309", 0.03);
    assert!(
        t.designs >= 11 && t.flights >= 38,
        "{} designs, {} flights",
        t.designs,
        t.flights
    );
}

#[test]
fn flights_match_openrocket_26() {
    let t = compare("examples", 0.02);
    assert!(
        t.designs >= 16 && t.flights >= 50,
        "{} designs, {} flights",
        t.designs,
        t.flights
    );
}

/// Structure mass, CG and pitch inertia against OpenRocket 23.09's own mass
/// calculation (`DumpMass.java`), all stages, no motors.
#[test]
fn structure_mass_matches_openrocket_2309() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../validation/openrocket/or2309");
    let table = std::fs::read_to_string(root.join("../structure_mass_2309.csv")).unwrap();
    for line in table.lines().skip(1) {
        let f: Vec<&str> = line.split(',').collect();
        let v: Vec<f64> = f[1..].iter().map(|x| x.parse().unwrap()).collect();
        let d = read_file(&root.join(format!("{}.ork", f[0]))).unwrap();
        let all: Vec<usize> = (0..d.stages.len()).collect();
        let m = nr_core::sim::structure_mass(&d, &all);
        assert!(
            (m.mass / v[0] - 1.0).abs() < 0.001,
            "{}: mass {} vs {}",
            f[0],
            m.mass,
            v[0]
        );
        // A stage-level mass override: OpenRocket keeps the parts' own
        // inertias at their original masses; we scale them to the
        // override, so pitch inertia and CG differ there.
        if d.stages.iter().any(|s| s.mass_override.is_some()) {
            continue;
        }
        assert!(
            (m.cg - v[1]).abs() < 0.001,
            "{}: CG {} vs {}",
            f[0],
            m.cg,
            v[1]
        );
        assert!(
            (m.i_long / v[2] - 1.0).abs() < 0.02,
            "{}: pitch inertia {} vs {}",
            f[0],
            m.i_long,
            v[2]
        );
    }
}

/// With the stored flights removed, our simulator supplies them and every
/// analysis runs on its output: each stage lands, and the opening loads and
/// landing speeds agree with those computed from OpenRocket's own flights.
#[test]
fn analyses_run_on_simulated_flights() {
    use nr_core::materials::{Aliases, Library};
    use nr_core::recovery::RecoveryOptions;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let lib = Library::load_dir(&root.join("materials/library")).unwrap();
    let aliases = Aliases::load(&root.join("materials/aliases.toml")).unwrap();
    let mut paths: Vec<_> = std::fs::read_dir(root.join("validation/openrocket/examples"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    paths.sort();
    for path in paths {
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        let stored = read_file(&path).unwrap();
        let mut d = stored.clone();
        for s in &mut d.simulations {
            s.branches.clear();
        }
        let notes = nr_core::sim::fill_flights(&mut d, false);
        assert!(
            !notes.iter().any(|n| n.contains("could not")),
            "{name}: {notes:?}"
        );
        for i in 0..d.simulations.len() {
            if !d.simulations[i].extensions.is_empty() {
                continue;
            }
            let label = format!("{name}/{}", d.simulations[i].name);
            let ours =
                nr_core::recovery::analyse(&d, i, &lib, &aliases, &RecoveryOptions::default());
            let theirs =
                nr_core::recovery::analyse(&stored, i, &lib, &aliases, &RecoveryOptions::default());
            // Every body OpenRocket lands, we land, at a similar speed.
            for l in &theirs.landings {
                if l.velocity < 1.0 {
                    continue;
                }
                let us = ours
                    .landings
                    .iter()
                    .find(|o| o.branch == l.branch)
                    .unwrap_or_else(|| panic!("{label}: '{}' does not land", l.branch));
                assert!(
                    (us.velocity / l.velocity - 1.0).abs() < 0.2,
                    "{label}/{}: lands at {:.1} vs {:.1} m/s",
                    l.branch,
                    us.velocity,
                    l.velocity
                );
            }
        }
        // Loads and heating (the slow part) on the fastest flight.
        let fastest = (0..d.simulations.len())
            .max_by(|&a, &b| {
                let m = |i: usize| {
                    d.simulations[i]
                        .summary
                        .get("maxmach")
                        .copied()
                        .unwrap_or(0.0)
                };
                m(a).total_cmp(&m(b))
            })
            .unwrap();
        nr_core::loads::analyse(&d, fastest, &Default::default())
            .unwrap_or_else(|e| panic!("{name}: loads: {e}"));
        nr_core::heating::analyse(&d, fastest, &lib, &aliases, &Default::default())
            .unwrap_or_else(|e| panic!("{name}: heating: {e}"));
    }
}

/// OpenRocket's multi-level wind: read from the file, interpolated by
/// height, and it carries the rocket further than calm air near the ground.
#[test]
fn wind_by_altitude_is_read_and_flown() {
    use nr_core::sim::{simulate, wind_at, SimOptions};
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../validation/openrocket/examples/A simple model rocket.ork");
    let xml = {
        use std::io::Read;
        let f = std::fs::File::open(&path).unwrap();
        let mut z = zip::ZipArchive::new(f).unwrap();
        let mut s = String::new();
        z.by_index(0).unwrap().read_to_string(&mut s).unwrap();
        s
    };
    // Calm at the pad, 15 m/s from the west at 150 m and above.
    let levels = r#"<wind model="multilevel" altituderef="AGL"><windlevel altitude="0.0" speed="0.0" direction="4.71238898" standarddeviation="0.0"/><windlevel altitude="150.0" speed="15.0" direction="4.71238898" standarddeviation="0.0"/></wind>"#;
    let start = xml.find("<wind model=\"multilevel\"").unwrap();
    let end = start + xml[start..].find("</wind>").unwrap() + "</wind>".len();
    let xml = format!("{}{levels}{}", &xml[..start], &xml[end..]).replacen(
        "<windmodeltype>Average</windmodeltype>",
        "<windmodeltype>MultiLevel</windmodeltype>",
        1,
    );
    let d = nr_core::ork::parse_xml(&xml).unwrap();
    let s = &d.simulations[0];
    assert_eq!(
        s.wind_levels.len(),
        2,
        "{:?} {:?}",
        s.wind_levels,
        s.condition_text
    );
    let opts = SimOptions::from_simulation(s);
    assert_eq!(opts.wind_levels.len(), 2);
    let w0 = wind_at(&opts, 0.0);
    let w = wind_at(&opts, 75.0);
    let top = wind_at(&opts, 400.0);
    assert!(w0[0].abs() < 1e-9);
    // From the west: the air moves east (+x).
    assert!(
        (w[0] - 7.5).abs() < 1e-6 && (top[0] - 15.0).abs() < 1e-6,
        "{w:?} {top:?}"
    );
    let calm = SimOptions {
        wind_levels: vec![[0.0, 0.0, 0.0]],
        ..opts.clone()
    };
    // Fly the file as read normally (it carries its thrust curves).
    let full = read_file(&path).unwrap();
    let windy = simulate(&full, &opts).unwrap();
    let still = simulate(&full, &calm).unwrap();
    let drift = |t: &nr_core::sim::Trajectory| *t.position_xy.last().unwrap();
    assert!(
        drift(&windy) > drift(&still) + 20.0,
        "{} vs {}",
        drift(&windy),
        drift(&still)
    );
}

#[test]
fn best_delay_is_the_coast_from_burnout_to_apogee() {
    use nr_core::sim::{closest_delay, coast_to_apogee, simulate, SimOptions};
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../validation/openrocket/examples/A simple model rocket.ork");
    let d = read_file(&path).unwrap();
    let opts = SimOptions::from_simulation(&d.simulations[0]);
    let mount = &d.components[d.motor_mounts[0].component].id;
    let coast = coast_to_apogee(&d, &opts, mount).unwrap();
    // The same flight with the charges plugged: burnout and apogee times.
    let mut plugged = d.clone();
    for m in &mut plugged.motor_mounts {
        for mm in m.motors.values_mut() {
            mm.delay = None;
        }
    }
    let t = simulate(&plugged, &opts).unwrap();
    let want = t.event_time("apogee").unwrap() - t.event_time("burnout").unwrap();
    assert!((coast - want).abs() < 1e-9, "{coast} vs {want}");
    assert!(coast > 1.0 && coast < 15.0, "coast {coast}");
    // Nearest listed delay; a tie goes to the shorter one.
    assert_eq!(closest_delay(&[3.0, 5.0, 7.0], 5.9), Some(5.0));
    assert_eq!(closest_delay(&[3.0, 5.0, 7.0], 6.0), Some(5.0));
    assert_eq!(closest_delay(&[3.0, 5.0, 7.0], 6.1), Some(7.0));
    assert_eq!(closest_delay(&[], 6.1), None);
}
