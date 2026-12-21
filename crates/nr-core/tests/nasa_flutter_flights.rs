//! Wings that NACA flew to flutter on rocket models, 1947–1950, against the
//! flutter checks. Data and sources: validation/flutter_flights.

use nr_core::body_freedom::{Body, Fin, Strip};
use nr_core::flutter::FinFlutter;
use nr_core::safety::{flutter_verdict, Verdict};
use nr_core::structures::{flutter_speed, FinPlanform, FinSection};
use std::f64::consts::PI;

const FT: f64 = 0.3048;
const INCH: f64 = 0.0254;
const LB: f64 = 0.453_592_37;
const SLUG_FT3: f64 = 515.379;
/// The checks' default: flutter speed at least this many times flight speed.
const REQUIRED: f64 = 1.5;

struct Row(Vec<String>);

impl Row {
    fn num(&self, i: usize) -> f64 {
        self.0[i].parse().unwrap_or(f64::NAN)
    }
}

fn rows() -> Vec<Row> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../validation/flutter_flights/wings.csv"
    );
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with('#'))
        .skip(1)
        .map(|l| Row(l.split(',').map(String::from).collect()))
        .collect()
}

fn sound(r: &Row) -> f64 {
    (1.4 * 1716.49 * r.num(16)).sqrt() * FT
}

/// Bending–torsion flutter from the measured frequencies: the wings flew to
/// between 3 % below and 50 % above the calculated speed, so all would have
/// been flagged at the required ratio.
#[test]
fn section_theory_flags_every_wing() {
    let mut n = 0;
    for r in rows().iter().filter(|r| r.0[20] == "bending-torsion") {
        let b = 0.5 * r.num(3) * INCH;
        let wing = FinFlutter {
            bending_hz: r.num(11),
            torsion_hz: r.num(12),
            semichord: b,
            a: r.num(7),
            x_alpha: r.num(8) - r.num(7),
            r2: r.num(10),
            mass_per_span: r.num(9) * PI * 1.225 * b * b,
        };
        let (v, _) = wing.speed(r.num(14) * SLUG_FT3, sound(r), 5.0).unwrap();
        // Swept wings: the section meets the speed normal to its edge.
        let flown = r.num(18) * FT * r.num(5).to_radians().cos();
        eprintln!("{}: flew to {flown:.0} m/s, calculated {v:.0}", r.0[0]);
        assert!(flown / v > 0.95 && flown / v < 1.55, "{}", r.0[0]);
        assert_ne!(flutter_verdict(v, flown, REQUIRED), Verdict::Pass);
        n += 1;
    }
    assert_eq!(n, 7);
}

/// The default closed-form check must not pass a wing that fluttered.
#[test]
fn closed_form_flags_every_wing_that_fluttered() {
    let mut n = 0;
    for r in rows()
        .iter()
        .filter(|r| r.0[20] == "bending-torsion" && !r.num(13).is_nan())
    {
        let (chord, cos) = (r.num(3) * INCH, r.num(5).to_radians().cos());
        let t = r.num(6) * chord;
        // The reports give the measured torsional stiffness GJ; Martin's
        // effective modulus is 6 GJ / (c t³).
        let gj = r.num(13) * LB * 9.80665 * INCH * INCH;
        let ge = 6.0 * gj / (chord * t.powi(3));
        let fin = FinPlanform {
            root_chord: chord / cos,
            tip_chord: chord / cos,
            semi_span: r.num(4) * INCH * cos,
            thickness: t,
        };
        let vf = flutter_speed(&fin, FinSection::Airfoil, ge, r.num(15) * 47.8803, sound(r));
        let v = r.num(18) * FT;
        eprintln!("{}: {} at {v:.0} m/s, formula {vf:.0}", r.0[0], r.0[19]);
        assert!(vf / v > 1.15 && vf / v < 1.5, "{}: {}", r.0[0], vf / v);
        assert_ne!(flutter_verdict(vf, v, REQUIRED), Verdict::Pass);
        n += 1;
    }
    assert_eq!(n, 4);
}

/// Models D and E of RM L50I29: wings bending while the rocket pitches.
/// (wing, body, air density, first steady flutter measured, m/s)
fn body_freedom_models() -> [(Fin, Body, f64, f64); 2] {
    let model = |b: f64,
                 len: f64,
                 a,
                 cg,
                 kappa: f64,
                 r2,
                 fh,
                 ft,
                 lb: f64,
                 slug_ft2: f64,
                 rho: f64,
                 fps: f64| {
        let b = b * FT;
        let n = 24;
        let strip = |j| Strip {
            eta: (j as f64 + 0.5) / n as f64,
            width: len * INCH / n as f64,
            semichord: b,
            aft: 0.0,
            mass: kappa * PI * 1.225 * b * b,
        };
        (
            Fin {
                strips: (0..n).map(strip).collect(),
                a,
                cg,
                r2,
                bending_hz: fh,
                torsion_hz: ft,
            },
            Body {
                mass: lb * LB,
                inertia: slug_ft2 * 14.5939 * FT * FT,
                // Centre of gravity 17 in ahead of the leading edge.
                fin_aft: 17.0 * INCH + b,
                fins: 4.0,
            },
            rho * SLUG_FT3,
            fps * FT,
        )
    };
    [
        model(
            0.419, 29.875, -0.296, -0.248, 25.1, 0.2105, 20.0, 137.5, 236.0, 14.8, 0.002272, 670.0,
        ),
        model(
            0.417, 30.0, -0.25, -0.1812, 31.08, 0.1837, 16.5, 117.5, 211.0, 13.25, 0.002260, 580.0,
        ),
    ]
}

/// The report's own calculation, table II: flutter-speed coefficient v/(b ω)
/// 9.6 with the body free and 22.5 with it held.
#[test]
fn body_freedom_theory_matches_the_reports_own_numbers() {
    let [(fin, body, rho, _), _] = body_freedom_models();
    let unit = fin.strips[0].semichord * 2.0 * PI * fin.bending_hz;
    let free = fin.flutter(&body, rho, 1.0).unwrap().0 / unit;
    let held = Body {
        mass: 1e9,
        inertia: 1e9,
        ..body
    };
    let held = fin.flutter(&held, rho, 1.0).unwrap().0 / unit;
    let stiff = Fin {
        torsion_hz: 1e4,
        ..fin.clone()
    };
    let no_twist = stiff.flutter(&body, rho, 1.0).unwrap().0 / unit;
    eprintln!("free {free:.2} (9.6), held {held:.2} (22.5), no twist {no_twist:.2} (11.2)");
    assert!((free / 9.6 - 1.0).abs() < 0.08);
    assert!((held / 22.5 - 1.0).abs() < 0.02);
    assert!((no_twist / 11.2 - 1.0).abs() < 0.12);
}

/// The measured onset, and that the check flags both flights well before.
#[test]
fn body_freedom_flights_are_flagged() {
    for (fin, body, rho, flown) in body_freedom_models() {
        let (v, hz) = fin.flutter_in_flight(&body, rho, 341.0).unwrap();
        eprintln!("fluttered at {flown:.0} m/s, calculated {v:.0} m/s, {hz:.1} Hz");
        assert!(flown / v > 1.0 && flown / v < 1.35);
        assert_ne!(flutter_verdict(v, flown, REQUIRED), Verdict::Pass);
    }
}

/// Fin frequencies without a finite-element model: a uniform cantilever
/// plate, 0.5595/L² √(E t² / 12ρ) for first bending.
#[test]
fn solid_fin_frequency() {
    let (c, l, t, e, rho): (f64, f64, f64, f64, f64) = (0.05, 0.2, 0.002, 70e9, 2700.0);
    let fin = Fin::solid(c, c, 0.0, l, t, FinSection::Plate, e, 26e9, rho);
    let f = 0.559_5 / (l * l) * (e * t * t / (12.0 * rho)).sqrt();
    assert!(
        (fin.bending_hz / f - 1.0).abs() < 0.01,
        "{} {f}",
        fin.bending_hz
    );
}
