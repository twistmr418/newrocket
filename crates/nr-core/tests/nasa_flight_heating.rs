//! Skin heating against two NASA rocket-model flights with measured skin
//! temperatures (see validation/flight_heating/README.md).
//!
//! The measured trajectory drives the same correlations `nr check` uses:
//! shock edge conditions (Taylor–Maccoll on the cone, shock-expansion on the
//! wing), Eckert reference-temperature flat-plate heating with the cone
//! factor, and a thin skin. Each run starts from the measured skin
//! temperature when the data begin.

use nr_core::aerothermal::{self, LocalFlow, Regime, ThinSkin};
use nr_core::atmosphere;
use nr_core::shock::{self, EdgeRatios};
use std::path::PathBuf;

const GAMMA: f64 = 1.4;
const R_AIR: f64 = 287.052_87;
const INCH: f64 = 0.0254;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../validation/flight_heating")
}

/// Reads a CSV with `#` comment lines and one header row.
fn read_csv(name: &str) -> Vec<Vec<f64>> {
    let text = std::fs::read_to_string(dir().join(name)).unwrap();
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .skip(1)
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.split(',').map(|v| v.trim().parse().unwrap()).collect())
        .collect()
}

fn interp(rows: &[Vec<f64>], col: usize, t: f64) -> f64 {
    let i = rows.partition_point(|r| r[0] <= t).clamp(1, rows.len() - 1);
    let (a, b) = (&rows[i - 1], &rows[i]);
    let f = ((t - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0);
    a[col] + f * (b[col] - a[col])
}

/// Free stream at time `t`: (Mach, static temperature K, static pressure Pa).
type FreeStream = dyn Fn(f64) -> (f64, f64, f64);

struct Run {
    /// Edge conditions as ratios to the free stream.
    edge: Box<dyn Fn(f64) -> EdgeRatios>,
    run_length: f64,
    cone: bool,
    regime: Regime,
    density: f64,
    specific_heat: Box<dyn Fn(f64) -> f64>,
    thickness: f64,
    emissivity: f64,
}

/// Steps the skin through the flight; returns (time, simulated K) at each
/// measured time from `t0`.
fn fly(run: &Run, air: &FreeStream, t0: f64, tw0: f64, times: &[f64]) -> Vec<(f64, f64)> {
    let dt: f64 = 0.005;
    let mut t = t0;
    let mut tw = tw0;
    let mut out = Vec::new();
    for &target in times {
        while t < target - 1e-9 {
            let step = dt.min(target - t);
            let (m, ta, pa) = air(t + 0.5 * step);
            let e = (run.edge)(m);
            let te = ta * e.temperature;
            let flow = LocalFlow {
                x: run.run_length,
                velocity: e.mach * (GAMMA * R_AIR * te).sqrt(),
                pressure: pa * e.pressure,
                temperature: te,
                mach: e.mach,
            };
            let r = if run.cone {
                aerothermal::sharp_cone(&flow, tw, run.regime)
            } else {
                aerothermal::flat_plate(&flow, tw, run.regime)
            };
            let skin = ThinSkin::new(
                run.density,
                (run.specific_heat)(tw),
                run.thickness,
                run.emissivity,
            );
            tw = skin.step(tw, step, r.h, r.t_recovery, ta);
            t += step;
        }
        out.push((target, tw));
    }
    out
}

/// Compares a simulated history with the measured one: returns the largest
/// error as a share of the measured temperature rise, and the simulated and
/// measured rises.
fn compare(label: &str, sim: &[(f64, f64)], measured: &[f64]) -> (f64, f64, f64) {
    let t0 = measured[0];
    let rise_m = measured.iter().cloned().fold(f64::MIN, f64::max) - t0;
    let rise_s = sim.iter().map(|p| p.1).fold(f64::MIN, f64::max) - t0;
    let mut worst: f64 = 0.0;
    println!("{label}");
    println!("  time s   measured K   simulated K");
    for ((t, s), m) in sim.iter().zip(measured) {
        worst = worst.max((s - m).abs() / rise_m);
        println!("  {t:6.2}   {m:10.1}   {s:11.1}");
    }
    println!(
        "  rise: measured {rise_m:.1} K, simulated {rise_s:.1} K ({:+.1} %); worst error {:.1} % of the rise",
        100.0 * (rise_s / rise_m - 1.0),
        100.0 * worst
    );
    (worst, rise_s, rise_m)
}

// ---------------------------------------------------------------- TN D-888

/// Inconel specific heat, J/(kg·K), from NACA RM L55A14a figure 5 (annealed
/// Inconel, 0.07 % carbon; NBS measurements, 32–930 °F), digitised.
fn inconel_cp(t: f64) -> f64 {
    const BTU_LB_F: f64 = 4186.8;
    let f = (t - 273.15) * 1.8 + 32.0;
    let pts = [
        (32.0, 0.1043),
        (200.0, 0.1101),
        (400.0, 0.1156),
        (600.0, 0.1207),
        (800.0, 0.1256),
        (930.0, 0.1286),
    ];
    let f = f.clamp(32.0, 930.0);
    let i = pts.partition_point(|p| p.0 <= f).clamp(1, pts.len() - 1);
    let (a, b) = (pts[i - 1], pts[i]);
    (a.1 + (f - a.0) / (b.0 - a.0) * (b.1 - a.1)) * BTU_LB_F
}

fn cone_run(station_in: f64, regime: Regime) -> Run {
    let half = 7.5f64.to_radians();
    Run {
        edge: Box::new(move |m| shock::tangent_cone(m, half)),
        run_length: station_in * INCH,
        cone: true,
        regime,
        // INCONEL alloy 600 (Special Metals data): 8.47 g/cm³.
        density: 8470.0,
        specific_heat: Box::new(inconel_cp),
        // "approximately 0.027 inch thick" (TN D-888, Model and tests).
        thickness: 0.027 * INCH,
        // Unoxidised Inconel, 0.3, as the report uses.
        emissivity: 0.3,
    }
}

fn d888() -> (Box<FreeStream>, Vec<f64>, Vec<Vec<f64>>) {
    let traj = read_csv("tn-d-888-trajectory.csv");
    let skin = read_csv("tn-d-888-skin.csv");
    let air: Box<FreeStream> = Box::new(move |t| {
        let m = interp(&traj, 1, t);
        let a = atmosphere::standard(interp(&traj, 2, t), 0.0).unwrap();
        (m, a.temperature, a.pressure)
    });
    let times = skin.iter().map(|r| r[0]).collect();
    (air, times, skin)
}

#[test]
fn tn_d_888_cone_laminar_station() {
    let (air, times, skin) = d888();
    let measured: Vec<f64> = skin.iter().map(|r| r[1]).collect();
    let sim = fly(
        &cone_run(6.5, Regime::Laminar),
        &*air,
        times[0],
        measured[0],
        &times,
    );
    let (worst, rise_s, rise_m) = compare(
        "TN D-888 station 6.5 in, laminar cone (measured laminar)",
        &sim,
        &measured,
    );
    assert!(
        (rise_s / rise_m - 1.0).abs() < 0.25,
        "laminar rise {rise_s} vs {rise_m}"
    );
    assert!(worst < 0.25, "worst error {worst}");

    // `nr check` treats every boundary layer as turbulent unless told
    // otherwise: here that must over-predict.
    let turb = fly(
        &cone_run(6.5, Regime::Turbulent),
        &*air,
        times[0],
        measured[0],
        &times,
    );
    let (_, rise_t, _) = compare(
        "TN D-888 station 6.5 in, turbulent (nr check default)",
        &turb,
        &measured,
    );
    assert!(rise_t > rise_m, "turbulent default must be conservative");
}

#[test]
fn tn_d_888_cone_turbulent_station() {
    let (air, times, skin) = d888();
    let measured: Vec<f64> = skin.iter().map(|r| r[2]).collect();
    let sim = fly(
        &cone_run(29.0, Regime::Turbulent),
        &*air,
        times[0],
        measured[0],
        &times,
    );
    let (worst, rise_s, rise_m) = compare(
        "TN D-888 station 29 in, turbulent cone (measured transitional, then turbulent)",
        &sim,
        &measured,
    );
    assert!(
        (rise_s / rise_m - 1.0).abs() < 0.25,
        "turbulent rise {rise_s} vs {rise_m}"
    );
    assert!(worst < 0.25, "worst error {worst}");
}

// ---------------------------------------------------------- Memo 12-15-58L

/// Surface angle of the 5 % circular-arc section at `x` from the leading
/// edge (chord 20 in), radians; positive faces the flow.
fn arc_angle(x_in: f64) -> f64 {
    let (c, s) = (20.0, 0.5); // chord and sagitta of each face, in
    let r = (c * c / 4.0 + s * s) / (2.0 * s);
    ((c / 2.0 - x_in) / r).asin()
}

fn wing_run(x_in: f64) -> Run {
    let le = arc_angle(0.0);
    let local = arc_angle(x_in);
    Run {
        // Shock–expansion: oblique shock at the leading edge, then
        // Prandtl–Meyer expansion round the arc to the station.
        edge: Box::new(move |m| shock::expand(shock::tangent_wedge(m, le), le - local)),
        run_length: x_in * INCH,
        cone: false,
        regime: Regime::Turbulent,
        // 2024-T3, ASM Handbook vol. 2: 2.77 g/cm³, 875 J/(kg·K) at 20 °C.
        density: 2770.0,
        specific_heat: Box::new(|_| 875.0),
        // 0.064 in skin (Memo 12-15-58L, Model).
        thickness: 0.064 * INCH,
        // The report neglects radiation at these temperatures.
        emissivity: 0.0,
    }
}

#[test]
fn memo_12_15_58l_wing_turbulent_stations() {
    let traj = read_csv("memo-12-15-58l-trajectory.csv");
    let skin = read_csv("memo-12-15-58l-skin.csv");
    let air: Box<FreeStream> = Box::new(move |t| {
        let m = interp(&traj, 1, t);
        let t0 = interp(&traj, 2, t);
        let q = interp(&traj, 3, t);
        let ta = t0 / (1.0 + 0.5 * (GAMMA - 1.0) * m * m);
        let pa = q / (0.5 * GAMMA * m * m);
        (m, ta, pa)
    });
    let times: Vec<f64> = skin.iter().map(|r| r[0]).collect();
    for (col, x) in [(1, 5.0), (2, 10.0), (3, 15.0)] {
        let measured: Vec<f64> = skin.iter().map(|r| r[col]).collect();
        let sim = fly(&wing_run(x), &*air, times[0], measured[0], &times);
        let (worst, rise_s, rise_m) = compare(
            &format!("Memo 12-15-58L station {col} ({x} in behind the leading edge), turbulent flat plate"),
            &sim,
            &measured,
        );
        // The model sits above the measurement (as the report's own Van
        // Driest turbulent theory does), partly because the 20 °C specific
        // heat is used throughout: 2024's rises by several per cent by 150 °C.
        assert!(
            rise_s >= rise_m && rise_s / rise_m - 1.0 < 0.25,
            "station {col}: rise {rise_s} vs {rise_m}"
        );
        assert!(worst < 0.25, "station {col}: worst error {worst}");
    }
}
