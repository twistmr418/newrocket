//! Recovery loads: parachute and streamer opening forces at each stored
//! deployment, the tension they put into the tube they hang from, and the
//! landing speed and energy of every descending section.

use crate::constants::{G0, R_AIR};
use crate::design::{Component, Design, FlightBranch, Geometry};
use crate::materials::{Aliases, Library, Material};
use crate::report::{Check, Status};
use crate::safety;
use crate::structures::Tube;
use serde::Serialize;
use std::f64::consts::PI;

#[derive(Debug, Clone)]
pub struct RecoveryOptions {
    /// Peak opening force over the steady drag at the deployment speed.
    /// A design assumption: real values depend on canopy, packing and
    /// how fast the canopy fills.
    pub opening_shock_factor: f64,
    pub factor_of_safety: f64,
    /// Radius over which an eye bolt or U-bolt spreads its load on a
    /// bulkhead (its washer or plate), m.
    pub anchor_radius: f64,
    /// Library id of the glue holding bulkheads in their tubes, if known.
    pub adhesive: Option<String>,
}

impl Default for RecoveryOptions {
    fn default() -> Self {
        Self {
            opening_shock_factor: 1.5,
            factor_of_safety: 1.5,
            // A 1/2 in washer.
            anchor_radius: 0.00635,
            adhesive: None,
        }
    }
}

/// A check on one part.
#[derive(Debug, Clone, Serialize)]
pub struct PartCheck {
    pub component: usize,
    pub check: Check,
}

#[derive(Clone, Copy)]
enum Unit {
    MPa,
    N,
}

impl Unit {
    fn show(self, v: f64) -> String {
        match self {
            Unit::MPa => format!("{:.1} MPa", v / 1e6),
            Unit::N => format!("{v:.0} N"),
        }
    }
}

struct Ctx<'a> {
    lib: &'a Library,
    aliases: &'a Aliases,
    fs: f64,
    time: f64,
}

impl<'a> Ctx<'a> {
    fn material(&self, c: &Component) -> Option<&'a Material> {
        self.aliases
            .resolve_part(&c.name, c.material.as_ref().map(|m| m.name.as_str()))
            .and_then(|id| self.lib.get(id))
    }

    /// Breaking load of a line: a library entry (assigned to the part, or
    /// matched by name) first, then a rating written in the material name.
    fn line_rating(&self, part: Option<&str>, material: Option<&str>) -> Option<(f64, String)> {
        let id = match part {
            Some(p) => self.aliases.resolve_part(p, material),
            None => material.and_then(|m| self.aliases.resolve(m)),
        };
        if let Some(m) = id.and_then(|id| self.lib.get(id)) {
            if let Ok(v) = m.property_at("breaking_load", 293.15) {
                return Some((v, format!("{} breaking load", m.name)));
            }
        }
        material
            .and_then(rating_in_name)
            .map(|v| (v, "breaking load stated in the material name".to_string()))
            .or_else(|| {
                part.and_then(rating_in_name)
                    .map(|v| (v, "breaking load stated in the part name".to_string()))
            })
    }

    #[allow(clippy::too_many_arguments)]
    fn check(
        &self,
        component: usize,
        name: &str,
        what: String,
        applied: f64,
        allowable: Option<(f64, String)>,
        unit: Unit,
        missing: &str,
    ) -> PartCheck {
        let check = match allowable {
            Some((allow, basis)) => Check {
                name: name.into(),
                status: safety::load_verdict(allow, applied, self.fs).into(),
                detail: format!(
                    "{what} vs {basis} {}; margin of safety {:+.2} at FS {}",
                    unit.show(allow),
                    safety::margin_of_safety(allow, applied, self.fs),
                    self.fs
                ),
                time: Some(self.time),
            },
            None => Check {
                name: name.into(),
                status: Status::NoData,
                detail: format!("{what}; {missing}"),
                time: Some(self.time),
            },
        };
        PartCheck { component, check }
    }
}

/// Eye bolts, U-bolts, quick links and swivels, recognised by name (in
/// OpenRocket they are mass components).
fn is_anchor_hardware(name: &str) -> bool {
    let n = name.to_lowercase().replace(['-', ' ', '_'], "");
    [
        "eyebolt",
        "ubolt",
        "quicklink",
        "swivel",
        "screweye",
        "eyenut",
    ]
    .iter()
    .any(|w| n.contains(w))
}

/// A rating written in a line's name, such as "Nylon Paracord, 110 lb", in N.
fn rating_in_name(name: &str) -> Option<f64> {
    let lower = name.to_lowercase();
    let words: Vec<&str> = lower
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '.'))
        .filter(|w| !w.is_empty())
        .collect();
    words.windows(2).find_map(|w| {
        let unit = matches!(w[1], "lb" | "lbs" | "lbf");
        let v: f64 = w[0].parse().ok()?;
        (unit && v > 0.0).then_some(v * 4.448_221_615_260_5)
    })
}

/// Peak bending stress in a simply supported circular plate of radius `a`
/// and thickness `t` under a load `w` spread over a central circle of
/// radius `r0` (Roark's Formulas for Stress and Strain, table 11.2 case
/// 16; for a load patch small against the thickness Roark's equivalent
/// radius applies). Simple support is the conservative edge condition.
pub fn plate_central_load_stress(w: f64, a: f64, t: f64, r0: f64, nu: f64) -> f64 {
    let r0 = if r0 < 0.5 * t {
        (1.6 * r0 * r0 + t * t).sqrt() - 0.675 * t
    } else {
        r0
    };
    let r0 = r0.min(a);
    3.0 * w / (2.0 * PI * t * t) * ((1.0 + nu) * (a / r0).ln() + 1.0)
}

/// Deployment speed above which OpenRocket warns of a high-speed
/// deployment, m/s (its default `RecoverySpeedWarning` preference, 20 m/s).
pub const HIGH_SPEED_DEPLOYMENT: f64 = 20.0;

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
    pub checks: Vec<PartCheck>,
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
            .flat_map(|d| d.checks.iter().map(|c| c.check.status))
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
            // CSV exports do not name the device: use the only one there is.
            let only_device = || {
                let mut ids = design
                    .components
                    .iter()
                    .filter(|c| matches!(c.geometry, Geometry::Recovery { .. }))
                    .map(|c| c.id.as_str());
                match (ids.next(), ids.next()) {
                    (Some(id), None) => Some(id),
                    _ => None,
                }
            };
            let Some(src) = e.source.as_deref().or_else(only_device) else {
                if !warnings
                    .iter()
                    .any(|w: &String| w.contains("does not name"))
                {
                    warnings.push("the flight data does not name which recovery device deployed and the design has several; opening loads not computed".into());
                }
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
            let Geometry::Recovery {
                cd,
                area,
                ref lines,
            } = c.geometry
            else {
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
            let mut checks: Vec<PartCheck> = Vec::new();
            let mut tube_index = None;
            let ctx = Ctx {
                lib,
                aliases,
                fs: opts.factor_of_safety,
                time: e.time,
            };
            // The tube the device is packed in takes the load in tension.
            let mut parent = c.parent;
            while let Some(pi) = parent {
                let pc = &design.components[pi];
                if let Geometry::Tube {
                    outer_radius,
                    thickness,
                } = pc.geometry
                {
                    // A tube drawn with no wall (a placeholder coupler)
                    // carries nothing: the load goes to the tube around it.
                    if !(thickness > 0.0 && outer_radius > 0.0) {
                        parent = pc.parent;
                        continue;
                    }
                    let tube = Tube {
                        outer_diameter: 2.0 * outer_radius,
                        wall: thickness.min(outer_radius),
                    };
                    tube_index = Some(pi);
                    let sigma = peak / tube.area();
                    // Paper is weaker in compression than in tension, so for
                    // paper tubes without tensile data the compressive strength
                    // is a safe lower bound.
                    let allowable = ctx.material(pc).and_then(|m| {
                        match m.property_at("tensile_strength", 293.15) {
                            Ok(v) => Some((v, "tensile strength".to_string())),
                            Err(_) if m.category == "paper" => {
                                m.property_at("compressive_strength", 293.15).ok().map(|v| {
                                    (
                                        v,
                                        "compressive strength, a lower bound for paper in tension"
                                            .to_string(),
                                    )
                                })
                            }
                            Err(_) => None,
                        }
                    });
                    checks.push(ctx.check(
                        pi,
                        "tube tension at deployment",
                        format!(
                            "'{}' carries the {:.0} N opening load in tension: {:.2} MPa",
                            pc.name,
                            peak,
                            sigma / 1e6
                        ),
                        sigma,
                        allowable,
                        Unit::MPa,
                        "no tensile strength in the library for its material",
                    ));
                    break;
                }
                parent = pc.parent;
            }
            // Shroud lines share the load; each pulls at an angle to the axis.
            if let Some(lines) = lines.as_ref().filter(|l| l.count > 0) {
                let r = (area / PI).sqrt();
                let sin = if lines.length > 0.0 {
                    (r / lines.length).min(0.95)
                } else {
                    0.95
                };
                let per_line = peak / (lines.count as f64 * (1.0 - sin * sin).sqrt());
                let mat = lines.material.as_ref().map(|m| m.name.as_str());
                checks.push(ctx.check(
                    ci,
                    "shroud lines at deployment",
                    format!(
                        "{} lines of {} share the {:.0} N opening load at {:.0}° to the axis: {:.0} N each",
                        lines.count,
                        mat.unwrap_or("unknown line"),
                        peak,
                        sin.asin().to_degrees(),
                        per_line
                    ),
                    per_line,
                    ctx.line_rating(None, mat),
                    Unit::N,
                    "no breaking load known for the shroud lines: give their rated strength (app: Rated strength; or end the line material's name with \"... 110 lb\")",
                ));
            }
            // Shock cords and bulkheads packed beside the device take the full load.
            let anchor_parent = c.parent;
            for (ki, k) in design.components.iter().enumerate() {
                if k.parent != anchor_parent || anchor_parent.is_none() {
                    continue;
                }
                match k.geometry {
                    Geometry::ShockCord { .. } => {
                        let mat = k.material.as_ref().map(|m| m.name.as_str());
                        checks.push(ctx.check(
                            ki,
                            "shock cord at deployment",
                            format!(
                                "'{}' ({}) carries the {:.0} N opening load",
                                k.name,
                                mat.unwrap_or("unknown cord"),
                                peak
                            ),
                            peak,
                            ctx.line_rating(Some(&k.name), mat),
                            Unit::N,
                            "no breaking load known for the cord: pick a rated cord from the library or give its rated strength (app: Rated strength; command line: --assign \"Shock cord=mil-w-5625-9-16\" or \"... 1500 lb\" in the material name)",
                        ));
                    }
                    Geometry::Ring {
                        outer_radius,
                        inner_radius,
                    } if k.kind == "bulkhead" && inner_radius == 0.0 && k.length > 0.0 => {
                        let mat = ctx.material(k);
                        let nu = mat
                            .and_then(|m| m.property_at("poisson_ratio", 293.15).ok())
                            .unwrap_or(0.5);
                        let sigma = plate_central_load_stress(
                            peak,
                            outer_radius,
                            k.length,
                            opts.anchor_radius,
                            nu,
                        );
                        // A bent paper plate fails first on its compressed face.
                        let allowable = mat.and_then(|m| {
                            ["flexural_strength", "tensile_strength", "yield_strength"]
                                .iter()
                                .find_map(|p| {
                                    m.property_at(p, 293.15)
                                        .ok()
                                        .map(|v| (v, p.replace('_', " ")))
                                })
                                .or_else(|| {
                                    (m.category == "paper")
                                        .then(|| m.property_at("compressive_strength", 293.15).ok())
                                        .flatten()
                                        .map(|v| {
                                            (
                                                v,
                                                "compressive strength, a lower bound for paper in bending"
                                                    .to_string(),
                                            )
                                        })
                                })
                        });
                        // The glue line round the bulkhead's edge carries the
                        // same load in shear.
                        if let Some(glue) = opts.adhesive.as_deref().and_then(|id| lib.get(id)) {
                            let area = 2.0 * PI * outer_radius * k.length;
                            let tau = peak / area;
                            let allowable = glue
                                .property_at("shear_strength", 293.15)
                                .ok()
                                .map(|v| (v, format!("{} shear strength", glue.name)));
                            checks.push(ctx.check(
                                ki,
                                "glue joint at deployment",
                                format!(
                                    "the glue round '{}' ({:.0} mm² of bond) takes the {:.0} N opening load in shear: {:.2} MPa",
                                    k.name,
                                    area * 1e6,
                                    peak,
                                    tau / 1e6
                                ),
                                tau,
                                allowable,
                                Unit::MPa,
                                "no shear strength in the library for the adhesive",
                            ));
                        }
                        checks.push(ctx.check(
                            ki,
                            "bulkhead bending at deployment",
                            format!(
                                "'{}' ({:.1} mm thick, Ø{:.0} mm) takes the {:.0} N opening load at its centre: {:.2} MPa",
                                k.name,
                                k.length * 1000.0,
                                outer_radius * 2000.0,
                                peak,
                                sigma / 1e6
                            ),
                            sigma,
                            allowable,
                            Unit::MPa,
                            "no bending strength in the library for its material",
                        ));
                    }
                    _ if is_anchor_hardware(&k.name) => {
                        let mat = k.material.as_ref().map(|m| m.name.as_str());
                        checks.push(ctx.check(
                            ki,
                            "anchor at deployment",
                            format!("'{}' carries the {:.0} N opening load", k.name, peak),
                            peak,
                            ctx.line_rating(Some(&k.name), mat),
                            Unit::N,
                            &format!(
                                "no rating known: pick a rated part from the library or give its rated strength (app: Rated strength; command line: --assign \"{}=eye-bolt-forged-1-4\" or \"... 500 lb\" in its name)",
                                k.name
                            ),
                        ));
                    }
                    _ => {}
                }
            }
            // Opening fast is what breaks recovery gear: say when and why,
            // and what delay would open it near apogee.
            if v > HIGH_SPEED_DEPLOYMENT {
                // The simulation's apogee comes after the chute opened, so
                // judge the timing from the vertical speed at opening.
                let vz = at(b, "velocity_z", e.time);
                let advice = if !vz.is_finite() {
                    String::new()
                } else if vz > 10.0 {
                    format!(
                        " It is still climbing at {vz:.0} m/s, so the ejection delay is too short: without drag it would coast about {:.0} s more. Pick a longer delay, or fire at apogee with an altimeter.",
                        vz / G0
                    )
                } else if vz < -10.0 {
                    format!(
                        " It is already falling at {:.0} m/s, so the ejection delay is too long. Pick a shorter one, or fire at apogee with an altimeter.",
                        -vz
                    )
                } else {
                    " It is near apogee but still moving fast sideways: the flight arcs over (it weathercocks into the wind), so even opening at apogee is fast. A drogue first, or less weathercocking, brings it down.".to_string()
                };
                checks.push(PartCheck {
                    component: ci,
                    check: Check {
                        name: "deployment speed".into(),
                        status: Status::Marginal,
                        detail: format!(
                            "opens at {v:.0} m/s; OpenRocket warns above {HIGH_SPEED_DEPLOYMENT:.0} m/s, and the opening load grows with the square of the speed.{advice}"
                        ),
                        time: Some(e.time),
                    },
                });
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

    #[test]
    fn reads_ratings_from_names() {
        let n = rating_in_name("Nylon Paracord, 110 lb, 1/16 in. dia.").unwrap();
        assert!((n - 489.3).abs() < 0.1);
        assert!(rating_in_name("Spectra #200 [Round 1.5 mm, 1/16 in]").is_none());
        assert!(rating_in_name("Elastic cord (round 2 mm, 1/16 in)").is_none());
    }

    #[test]
    fn plate_matches_roark_formula() {
        // 1000 N on a 50 mm radius, 6 mm plate over a 10 mm radius, nu 0.3:
        // 3W/(2 pi t^2) [(1.3) ln 5 + 1] = 13.263 MPa x 3.0923 = 41.01 MPa.
        let s = plate_central_load_stress(1000.0, 0.05, 0.006, 0.01, 0.3);
        assert!((s / 1e6 - 41.01).abs() < 0.02, "{}", s / 1e6);
    }
}
