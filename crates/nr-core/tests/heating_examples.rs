//! Physical sanity checks of the heating analysis on every OpenRocket
//! example: no surface may get hotter than the hottest total temperature
//! of the flight or colder than the coldest air, inner faces never exceed
//! their surface, and a faster flight heats the same rocket more.

use nr_core::heating::{analyse, HeatingOptions};
use nr_core::materials::{Aliases, Library};
use nr_core::ork::read_file;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn heating_is_physically_bounded_on_all_examples() {
    let lib = Library::load_dir(&root().join("materials/library")).unwrap();
    let aliases = Aliases::load(&root().join("materials/aliases.toml")).unwrap();
    let mut analysed = 0;
    for e in std::fs::read_dir(root().join("validation/openrocket/examples")).unwrap() {
        let path = e.unwrap().path();
        let d = read_file(&path).unwrap();
        for (si, sim) in d.simulations.iter().enumerate() {
            let Some(b) = sim.branches.first().filter(|b| !b.is_empty()) else {
                continue;
            };
            let t = b.column("air_temperature").unwrap();
            let m = b.column("mach_number").unwrap();
            let t_max = t
                .iter()
                .zip(m)
                .filter(|(a, b)| a.is_finite() && b.is_finite())
                .map(|(a, b)| a * (1.0 + 0.2 * b * b))
                .fold(0.0, f64::max);
            let t_min = t
                .iter()
                .copied()
                .filter(|v| v.is_finite())
                .fold(f64::MAX, f64::min);
            let r = analyse(&d, si, &lib, &aliases, &HeatingOptions::default()).unwrap();
            for p in r.parts.iter().filter(|p| p.skipped.is_none()) {
                for s in &p.stations {
                    analysed += 1;
                    let ctx = format!(
                        "{} / {} / {} / {}",
                        path.display(),
                        sim.name,
                        p.name,
                        s.label
                    );
                    assert!(
                        s.peak_surface_temperature <= t_max + 0.5,
                        "{ctx}: {} > total temperature {t_max}",
                        s.peak_surface_temperature
                    );
                    assert!(
                        s.peak_surface_temperature >= t_min - 0.5,
                        "{ctx}: below coldest air"
                    );
                    assert!(
                        s.peak_inner_temperature <= s.peak_surface_temperature + 0.5,
                        "{ctx}: inner hotter than surface"
                    );
                }
            }
        }
    }
    assert!(analysed > 1000, "only {analysed} stations analysed");
}

#[test]
fn faster_flight_heats_more() {
    let lib = Library::load_dir(&root().join("materials/library")).unwrap();
    let aliases = Aliases::load(&root().join("materials/aliases.toml")).unwrap();
    let d = read_file(&root().join("validation/openrocket/examples/Dual parachute deployment.ork"))
        .unwrap();
    let peak_nose = |sim: usize| {
        let r = analyse(&d, sim, &lib, &aliases, &HeatingOptions::default()).unwrap();
        r.parts
            .iter()
            .find(|p| p.kind == "nosecone")
            .unwrap()
            .peak_surface()
            .unwrap()
            .0
    };
    let mach = |sim: usize| d.simulations[sim].summary["maxmach"];
    let (slow, fast) = if mach(0) < mach(2) { (0, 2) } else { (2, 0) };
    assert!(mach(fast) > mach(slow) + 0.1);
    assert!(peak_nose(fast) > peak_nose(slow) + 1.0);
}

/// 3D fin conduction on the supersonic example: away from the leading
/// edge the faces agree with the 1D stations (heat runs mostly through the
/// thickness there), the leading edge heats through deeper than a 1D wall
/// can show, nothing exceeds the flight's total temperature, and the root
/// bond line is reported.
#[test]
fn conduction_bodies_agree_with_1d_away_from_edges() {
    let lib = Library::load_dir(&root().join("materials/library")).unwrap();
    let aliases = Aliases::load(&root().join("materials/aliases.toml")).unwrap();
    let d = read_file(&root().join("validation/openrocket/examples/Dual parachute deployment.ork"))
        .unwrap();
    let si = d
        .simulations
        .iter()
        .position(|s| s.branches.first().is_some_and(|b| !b.is_empty()))
        .unwrap();
    let one = analyse(&d, si, &lib, &aliases, &HeatingOptions::default()).unwrap();
    let three = analyse(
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
    let fins = |r: &nr_core::heating::HeatingResult| {
        r.parts
            .iter()
            .find(|p| p.kind.contains("fin"))
            .unwrap()
            .stations
            .clone()
    };
    let (a, b) = (fins(&one), fins(&three));
    let find = |v: &[nr_core::heating::StationResult], l: &str| {
        v.iter().find(|s| s.label.starts_with(l)).unwrap().clone()
    };
    for l in [
        "25% chord, 50% span",
        "75% chord, 50% span",
        "75% chord, 10% span",
    ] {
        let (s1, s3) = (find(&a, l), find(&b, l));
        assert!(
            (s1.peak_surface_temperature - s3.peak_surface_temperature).abs() < 3.0,
            "{l}: 1D {} vs 3D {}",
            s1.peak_surface_temperature,
            s3.peak_surface_temperature
        );
    }
    let (le1, le3) = (
        find(&a, "leading edge, 50% span"),
        find(&b, "leading edge, 50% span"),
    );
    assert!(le3.peak_inner_temperature > le1.peak_inner_temperature);
    let b0 = d.simulations[si].branches.first().unwrap();
    let t_total = b0
        .column("air_temperature")
        .unwrap()
        .iter()
        .zip(b0.column("mach_number").unwrap())
        .filter(|(t, m)| t.is_finite() && m.is_finite())
        .map(|(t, m)| t * (1.0 + 0.2 * m * m))
        .fold(0.0, f64::max);
    for s in &b {
        assert!(s.peak_surface_temperature <= t_total + 0.5, "{}", s.label);
        assert!(
            s.peak_inner_temperature <= s.peak_surface_temperature + 0.5,
            "{}",
            s.label
        );
    }
    assert!(b.iter().any(|s| s.label.starts_with("root bond line")));
    // Nose: along the cone the 2D body agrees with the 1D stations; the
    // sharp tip, solid near the point, heats right through.
    let nose = |r: &nr_core::heating::HeatingResult| {
        r.parts
            .iter()
            .find(|p| p.kind == "nosecone")
            .unwrap()
            .stations
            .clone()
    };
    let (n1, n2) = (nose(&one), nose(&three));
    for l in ["30% length", "50% length", "90% length"] {
        let (s1, s2) = (find(&n1, l), find(&n2, l));
        assert!(
            (s1.peak_surface_temperature - s2.peak_surface_temperature).abs() < 3.0
                && (s1.peak_inner_temperature - s2.peak_inner_temperature).abs() < 3.0,
            "{l}: 1D {}/{} vs 2D {}/{}",
            s1.peak_surface_temperature,
            s1.peak_inner_temperature,
            s2.peak_surface_temperature,
            s2.peak_inner_temperature
        );
    }
    let tip = find(&n2, "tip");
    assert!(tip.peak_inner_temperature > find(&n1, "tip").peak_inner_temperature);
    assert!(tip.peak_surface_temperature <= t_total + 0.5);
    assert!(n2.iter().any(|s| s.label.starts_with("aft end")));
}

#[test]
fn windward_side_is_hotter_and_a_shock_on_a_fin_is_flagged() {
    let lib = Library::load_dir(&root().join("materials/library")).unwrap();
    let aliases = Aliases::load(&root().join("materials/aliases.toml")).unwrap();
    let mut d =
        read_file(&root().join("validation/openrocket/or2309/Dual_parachute_deployment.ork"))
            .unwrap();
    let sim = 2;
    let peak = |r: &nr_core::heating::HeatingResult| {
        r.parts
            .iter()
            .filter(|p| p.kind == "trapezoidfinset")
            .flat_map(|p| p.stations.iter())
            .filter(|s| s.label.contains("chord"))
            .map(|s| s.peak_surface_temperature)
            .fold(f64::MIN, f64::max)
    };
    let off = HeatingOptions {
        windward: false,
        ..Default::default()
    };
    let on = HeatingOptions {
        gust_speed: 30.0,
        ..Default::default()
    };
    let r0 = analyse(&d, sim, &lib, &aliases, &off).unwrap();
    let r1 = analyse(&d, sim, &lib, &aliases, &on).unwrap();
    // Only the short supersonic part of this flight (to Mach 1.15) changes.
    assert!(peak(&r1) > peak(&r0), "{} vs {}", peak(&r1), peak(&r0));
    assert!(!r1.warnings.iter().any(|w| w.contains("nose shock crosses")));
    // Fins so tall that the nose shock (about 60° at Mach 1.15) reaches them.
    for c in d.components.iter_mut() {
        if let nr_core::design::Geometry::FinSet {
            shape: nr_core::design::FinShape::Trapezoid { height, .. },
            ..
        } = &mut c.geometry
        {
            *height = 5.0;
        }
    }
    let r2 = analyse(&d, sim, &lib, &aliases, &on).unwrap();
    assert!(
        r2.warnings.iter().any(|w| w.contains("nose shock crosses")),
        "{:?}",
        r2.warnings
    );
}

#[test]
fn heat_map_round_the_body_runs_from_windward_to_leeward() {
    let lib = Library::load_dir(&root().join("materials/library")).unwrap();
    let aliases = Aliases::load(&root().join("materials/aliases.toml")).unwrap();
    let d = read_file(&root().join("validation/openrocket/or2309/Dual_parachute_deployment.ork"))
        .unwrap();
    let opts = HeatingOptions {
        gust_speed: 30.0,
        around: 5,
        ..Default::default()
    };
    let r = analyse(&d, 2, &lib, &aliases, &opts).unwrap();
    let nose = r.parts.iter().find(|p| p.kind == "nosecone").unwrap();
    let st = nose
        .stations
        .iter()
        .find(|s| s.label.contains("10%"))
        .unwrap();
    assert_eq!(st.around.len(), 5);
    // Windward first, the same as the station itself.
    assert_eq!(st.around[0].azimuth, 0.0);
    assert_eq!(
        st.around[0].peak_surface_temperature,
        st.peak_surface_temperature
    );
    assert!((st.around[4].azimuth - std::f64::consts::PI).abs() < 1e-12);
    // Hottest windward, coolest leeward, never warmer going round.
    for w in st.around.windows(2) {
        assert!(w[1].peak_surface_temperature <= w[0].peak_surface_temperature + 1e-9);
    }
    assert!(st.around[0].peak_surface_temperature > st.around[4].peak_surface_temperature + 0.5);
    assert_eq!(st.around[2].surface.len(), st.history.len());
    // Stagnation points and fins are not repeated round the body.
    assert!(nose
        .stations
        .iter()
        .filter(|s| s.label.contains("tip"))
        .all(|s| s.around.is_empty()));
}
