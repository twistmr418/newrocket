//! Recovery loads: parachute and streamer opening forces at each stored
//! deployment, the tension they put into the tube they hang from, and the
//! landing speed and energy of every descending section.

use crate::constants::{G0, R_AIR};
use crate::design::{Design, FlightBranch, Geometry};
use crate::materials::{Aliases, Library};
use crate::report::{Check, Status};
use crate::safety;
use crate::structures::Tube;
use serde::Serialize;

#[derive(Debug, Clone)]
pub struct RecoveryOptions {
    /// Peak opening force over the steady drag at the deployment speed.
    /// A design assumption: real values depend on canopy, packing and
    /// how fast the canopy fills.
    pub opening_shock_factor: f64,
    pub factor_of_safety: f64,
}

impl Default for RecoveryOptions {
    fn default() -> Self {
        Self {
            opening_shock_factor: 1.5,
            factor_of_safety: 1.5,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Deployment {
    pub component: usize,
    pub name: String,
    pub branch: String,
    pub time: f64,
    /// Speed at deployment, m/s.
    pub velocity: f64,
    /// Dynamic pressure at deployment, Pa.
    pub q: f64,
    /// Steady drag of the device at the deployment speed, N.
    pub steady_force: f64,
    /// Steady drag times the opening-shock factor, N.
    pub peak_force: f64,
    /// Peak deceleration of the section, in g.
    pub peak_g: f64,
    /// The tube that carries the opening load, if one was found.
    pub tube: Option<usize>,
    pub checks: Vec<Check>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Landing {
    pub branch: String,
    pub time: f64,
    /// Descent speed at ground hit, m/s.
    pub velocity: f64,
    pub mass: f64,
    /// Kinetic energy at ground hit, J.
    pub energy: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecoveryResult {
    pub deployments: Vec<Deployment>,
    pub landings: Vec<Landing>,
    pub warnings: Vec<String>,
}

impl RecoveryResult {
    /// Worst completed check.
    pub fn status(&self) -> Status {
        self.deployments
            .iter()
            .flat_map(|d| d.checks.iter().map(|c| c.status))
            .filter(|s| *s != Status::NoData)
            .max()
            .unwrap_or(Status::NoData)
    }
}

/// Value of a column at time `t`, linearly interpolated.
fn at(b: &FlightBranch, name: &str, t: f64) -> f64 {
    let (Some(times), Some(v)) = (b.column("time"), b.column(name)) else {
        return f64::NAN;
    };
    let i = times.partition_point(|x| *x < t);
    if i == 0 {
        return v.first().copied().unwrap_or(f64::NAN);
    }
    if i >= times.len() {
        return v.last().copied().unwrap_or(f64::NAN);
    }
    let (t0, t1) = (times[i - 1], times[i]);
    let f = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
    v[i - 1] + f * (v[i] - v[i - 1])
}

/// Analyse the recovery events of one stored simulation.
pub fn analyse(
    design: &Design,
    sim: usize,
    lib: &Library,
    aliases: &Aliases,
    opts: &RecoveryOptions,
) -> RecoveryResult {
    let mut deployments = Vec::new();
    let mut landings = Vec::new();
    let mut warnings = Vec::new();
    let Some(simulation) = design.simulations.get(sim) else {
        return RecoveryResult {
            deployments,
            landings,
            warnings,
        };
    };
    let mut seen: Vec<(String, i64)> = Vec::new();
    for b in &simulation.branches {
        for e in &b.events {
            if e.kind != "recoverydevicedeployment" {
                continue;
            }
            let Some(src) = e.source.as_deref() else {
                continue;
            };
            // Stage branches repeat the shared history: count each event once.
            let key = (src.to_string(), (e.time * 1000.0).round() as i64);
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            let Some(ci) = design.components.iter().position(|c| c.id == src) else {
                continue;
            };
            let c = &design.components[ci];
            let Geometry::Recovery { cd, area } = c.geometry else {
                continue;
            };
            let v = at(b, "velocity_total", e.time);
            let (p, tair) = (
                at(b, "air_pressure", e.time),
                at(b, "air_temperature", e.time),
            );
            let mass = at(b, "mass", e.time);
            if !(v.is_finite() && p > 0.0 && tair > 0.0) {
                continue;
            }
            let q = 0.5 * p / (R_AIR * tair) * v * v;
            let Some(cd) = cd else {
                warnings.push(format!(
                    "'{}': drag coefficient on auto; opening load not computed",
                    c.name
                ));
                continue;
            };
            let steady = q * cd * area;
            let peak = steady * opts.opening_shock_factor;
            let mut checks = Vec::new();
            let mut tube_index = None;
            // The tube the device is packed in takes the load in tension.
            let mut parent = c.parent;
            while let Some(pi) = parent {
                let pc = &design.components[pi];
                if let Geometry::Tube {
                    outer_radius,
                    thickness,
                } = pc.geometry
                {
                    let tube = Tube {
                        outer_diameter: 2.0 * outer_radius,
                        wall: thickness.min(outer_radius),
                    };
                    tube_index = Some(pi);
                    let sigma = peak / tube.area();
                    let lib_mat = aliases
                        .resolve_part(&pc.name, pc.material.as_ref().map(|m| m.name.as_str()))
                        .and_then(|id| lib.get(id));
                    let what = format!(
                        "'{}' carries the {:.0} N opening load in tension: {:.2} MPa",
                        pc.name,
                        peak,
                        sigma / 1e6
                    );
                    // Paper is weaker in compression than in tension, so for
                    // paper tubes without tensile data the compressive strength
                    // is a safe lower bound.
                    let allowable =
                        lib_mat.and_then(|m| match m.property_at("tensile_strength", 293.15) {
                            Ok(v) => Some((v, "tensile strength")),
                            Err(_) if m.category == "paper" => {
                                m.property_at("compressive_strength", 293.15).ok().map(|v| {
                                    (
                                        v,
                                        "compressive strength, a lower bound for paper in tension",
                                    )
                                })
                            }
                            Err(_) => None,
                        });
                    checks.push(match allowable {
                        Some((allow, basis)) => {
                            let status: Status =
                                safety::load_verdict(allow, sigma, opts.factor_of_safety).into();
                            Check {
                                name: "tube tension at deployment".into(),
                                status,
                                detail: format!(
                                    "{what} vs {basis} {:.1} MPa; margin of safety {:+.2} at FS {}",
                                    allow / 1e6,
                                    safety::margin_of_safety(allow, sigma, opts.factor_of_safety),
                                    opts.factor_of_safety
                                ),
                                time: Some(e.time),
                            }
                        }
                        None => Check {
                            name: "tube tension at deployment".into(),
                            status: Status::NoData,
                            detail: format!(
                                "{what}; no tensile strength in the library for its material"
                            ),
                            time: Some(e.time),
                        },
                    });
                    break;
                }
                parent = pc.parent;
            }
            deployments.push(Deployment {
                component: ci,
                name: c.name.clone(),
                branch: b.name.clone(),
                time: e.time,
                velocity: v,
                q,
                steady_force: steady,
                peak_force: peak,
                peak_g: if mass > 0.0 {
                    peak / (mass * G0)
                } else {
                    f64::NAN
                },
                tube: tube_index,
                checks,
            });
        }
        if let Some(e) = b.events.iter().find(|e| e.kind == "groundhit") {
            // The last stored sample before impact carries the descent speed.
            let t = e.time - 1e-6;
            let v = at(b, "velocity_total", t);
            let m = at(b, "mass", t);
            if v.is_finite() && m > 0.0 {
                landings.push(Landing {
                    branch: b.name.clone(),
                    time: e.time,
                    velocity: v,
                    mass: m,
                    energy: 0.5 * m * v * v,
                });
            }
        }
    }
    RecoveryResult {
        deployments,
        landings,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolates_columns() {
        let mut b = FlightBranch::default();
        b.columns.insert("time".into(), vec![0.0, 1.0, 2.0]);
        b.columns.insert("x".into(), vec![0.0, 10.0, 30.0]);
        assert_eq!(at(&b, "x", 1.5), 20.0);
        assert_eq!(at(&b, "x", -1.0), 0.0);
        assert_eq!(at(&b, "x", 5.0), 30.0);
    }
}
