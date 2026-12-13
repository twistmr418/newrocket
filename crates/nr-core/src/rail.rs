//! Launch-rail loads: the side forces the rail buttons or launch lugs carry
//! while the rocket is still on the rail, and the speed and angle of attack
//! at which it leaves.

use crate::constants::{G0, R_AIR};
use crate::design::{Design, FlightBranch};
use serde::Serialize;

#[derive(Debug, Clone)]
pub struct RailOptions {
    /// Design crosswind on the pad, m/s (used when larger than the
    /// simulation's own average wind).
    pub gust_speed: f64,
    /// Cap on the angle of attack used, rad.
    pub max_aoa: f64,
}

impl Default for RailOptions {
    fn default() -> Self {
        Self {
            gust_speed: 9.0,
            max_aoa: 15f64.to_radians(),
        }
    }
}

/// One rail button or launch lug.
#[derive(Debug, Clone, Serialize)]
pub struct Support {
    pub component: usize,
    pub name: String,
    /// Axial position from the nose tip, m.
    pub x: f64,
    /// Largest side force while on the rail, N.
    pub peak_force: f64,
    pub time: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct RailResult {
    pub rail_length: Option<f64>,
    /// Rail angle from vertical, degrees.
    pub rail_angle: f64,
    /// Time and speed at rail exit.
    pub exit_time: f64,
    pub exit_speed: f64,
    /// Crosswind used for the loads, m/s.
    pub crosswind: f64,
    /// Angle of attack at rail exit in that crosswind, degrees.
    pub exit_aoa: f64,
    pub supports: Vec<Support>,
    pub warnings: Vec<String>,
}

fn col(b: &FlightBranch, name: &str, i: usize) -> f64 {
    b.column(name)
        .and_then(|c| c.get(i).copied())
        .unwrap_or(f64::NAN)
}

/// Side forces on the two outermost supports of a rocket held at `x1` and
/// `x2` (any order) by a rail, with a lateral load `w` at `x_w` and `n` at
/// `x_n`. Statics of a beam on two supports.
pub fn support_reactions(x1: f64, x2: f64, w: f64, x_w: f64, n: f64, x_n: f64) -> (f64, f64) {
    let span = x2 - x1;
    if span.abs() < 1e-9 {
        return (w + n, 0.0);
    }
    // Moments about support 1.
    let r2 = (w * (x_w - x1) + n * (x_n - x1)) / span;
    let r1 = w + n - r2;
    (r1, r2)
}

/// Analyse the rail phase of one stored simulation.
pub fn analyse(design: &Design, sim: usize, opts: &RailOptions) -> Option<RailResult> {
    let simulation = design.simulations.get(sim)?;
    let main = simulation.branches.first().filter(|b| !b.is_empty())?;
    let exit = main.events.iter().find(|e| e.kind == "launchrod")?.time;
    let mut warnings = Vec::new();
    let angle = simulation
        .conditions
        .get("launchrodangle")
        .copied()
        .unwrap_or(0.0);
    let wind = simulation
        .conditions
        .get("windaverage")
        .copied()
        .unwrap_or(0.0)
        .abs();
    let crosswind = wind.max(opts.gust_speed);
    let supports: Vec<(usize, f64)> = design
        .components
        .iter()
        .enumerate()
        .filter(|(_, c)| c.kind == "railbutton" || c.kind == "launchlug")
        .flat_map(|(i, c)| {
            (0..c.instances)
                .map(move |k| (i, c.x + 0.5 * c.length + k as f64 * c.instance_separation))
        })
        .collect();
    let times = main.column("time").unwrap_or(&[]);
    let a_ref = std::f64::consts::PI * design.max_radius().powi(2);
    let fwd = supports.iter().copied().min_by(|a, b| a.1.total_cmp(&b.1));
    let aft = supports.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1));
    let mut peaks: Vec<(f64, f64)> = vec![(0.0, 0.0); 2];
    let (mut exit_speed, mut have_cg) = (0.0, true);
    for (i, &t) in times.iter().enumerate() {
        if t > exit + 1e-9 {
            break;
        }
        let v = col(main, "velocity_total", i);
        let m = col(main, "mass", i);
        let (p, tair) = (
            col(main, "air_pressure", i),
            col(main, "air_temperature", i),
        );
        if !(v.is_finite() && m > 0.0) {
            continue;
        }
        exit_speed = v;
        let x_cg = col(main, "cg_location", i);
        let x_cp = col(main, "cp_location", i);
        let cna = col(main, "cna", i);
        if !x_cg.is_finite() {
            have_cg = false;
            continue;
        }
        let w = m * G0 * angle.to_radians().sin();
        let n = if v > 0.0 && p > 0.0 && tair > 0.0 && cna.is_finite() && x_cp.is_finite() {
            let q = 0.5 * p / (R_AIR * tair) * v * v;
            q * a_ref * cna * (crosswind / v).atan().min(opts.max_aoa)
        } else {
            0.0
        };
        let x_n = if x_cp.is_finite() { x_cp } else { x_cg };
        let (Some((_, x1)), Some((_, x2))) = (fwd, aft) else {
            continue;
        };
        let (r1, r2) = support_reactions(x1, x2, w, x_cg, n, x_n);
        for (k, r) in [r1, r2].into_iter().enumerate() {
            if r.abs() > peaks[k].0 {
                peaks[k] = (r.abs(), t);
            }
        }
    }
    if !have_cg {
        warnings.push("flight data has no CG location column; rail side loads not computed".into());
    }
    let mut out = Vec::new();
    match (fwd, aft) {
        (Some(f), Some(a)) if (a.1 - f.1).abs() > 1e-6 => {
            for (k, (ci, x)) in [f, a].into_iter().enumerate() {
                out.push(Support {
                    component: ci,
                    name: design.components[ci].name.clone(),
                    x,
                    peak_force: peaks[k].0,
                    time: peaks[k].1,
                });
            }
        }
        (Some((ci, x)), _) => {
            warnings.push(format!(
                "only one rail guide position ('{}'): the rocket pivots on it, so its load is not split",
                design.components[ci].name
            ));
            out.push(Support {
                component: ci,
                name: design.components[ci].name.clone(),
                x,
                peak_force: peaks[0].0.max(peaks[1].0),
                time: peaks[0].1,
            });
        }
        _ => warnings.push("no rail buttons or launch lugs in the design".into()),
    }
    Some(RailResult {
        rail_length: simulation.conditions.get("launchrodlength").copied(),
        rail_angle: angle,
        exit_time: exit,
        exit_speed,
        crosswind,
        exit_aoa: if exit_speed > 0.0 {
            (crosswind / exit_speed).atan().to_degrees()
        } else {
            90.0
        },
        supports: out,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reactions_balance() {
        // 10 N at the midpoint of supports at 1 m and 2 m: 5 N each.
        let (a, b) = support_reactions(1.0, 2.0, 10.0, 1.5, 0.0, 0.0);
        assert!((a - 5.0).abs() < 1e-12 && (b - 5.0).abs() < 1e-12);
        // A load beyond the aft support lifts the forward one.
        let (a, b) = support_reactions(1.0, 2.0, 0.0, 0.0, 10.0, 3.0);
        assert!((a + 10.0).abs() < 1e-12 && (b - 20.0).abs() < 1e-12);
    }
}
