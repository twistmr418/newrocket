//! Motor mount: the thrust path from the motor through the engine block
//! (thrust ring) into the motor tube and out through the centering rings
//! to the body tube.
//!
//! Each centering ring is an annular plate, glued to the body tube at its
//! outer edge and to the motor tube at its inner edge. Both bonds stop the
//! edges rotating, so the ring is solved as a plate clamped at the outer edge
//! and guided (slope zero, free to move axially) at the inner edge, loaded by
//! its share of the thrust along the inner edge. The rings on one motor tube
//! share the thrust equally.

use super::{
    bending_properties, composite_tg, library_material, mpa, no_data, part_temperature, property,
    verdict_check, PartStrength, StrengthOptions,
};
use crate::design::{Design, Geometry};
use crate::heating::HeatingResult;
use crate::loads::LoadResult;
use crate::materials::{Aliases, Library, Material};
use crate::report::Check;
use std::f64::consts::PI;

/// Largest radial bending moment per unit length, N·m/m, in an annular
/// plate with outer radius `a` clamped and inner radius `b` guided, carrying
/// a total load `p` spread along the inner edge.
///
/// Axisymmetric plate deflection w = C1 + C2 r² + C3 ln r + C4 r² ln r.
/// The shear at radius r carries the whole load, Q·2πr = P, which fixes
/// C4 = P/(8πD); zero slope at both edges fixes C2 and C3. At an edge with
/// zero slope the radial moment is −D·w''. D cancels, so the moment needs
/// no stiffness.
pub fn ring_moment(a: f64, b: f64, p: f64) -> f64 {
    // Work with D = 1: C's are per unit D, and M = −D·w'' gives D·(C/D).
    let c4 = p / (8.0 * PI);
    // w'(r) = 2 C2 r + C3 / r + C4 (2 r ln r + r) = 0 at r = a and r = b.
    let g = |r: f64| c4 * (2.0 * r * r.ln() + r);
    // [2a, 1/a; 2b, 1/b] [C2; C3] = [−g(a); −g(b)]
    let det = 2.0 * a / b - 2.0 * b / a;
    let c2 = (-g(a) / b + g(b) / a) / det;
    let c3 = (2.0 * a * (-g(b)) - 2.0 * b * (-g(a))) / det;
    let w2 = |r: f64| 2.0 * c2 - c3 / (r * r) + c4 * (2.0 * r.ln() + 3.0);
    let w1 = |r: f64| 2.0 * c2 * r + c3 / r + g(r);
    // Radial moment M_r = −(w'' + ν w'/r); at the edges w' = 0. Scan the
    // span too, with ν = 0.3, in case the peak is inside.
    let nu = 0.3;
    (0..=200)
        .map(|i| b + (a - b) * i as f64 / 200.0)
        .map(|r| {
            let mr = (w2(r) + nu * w1(r) / r).abs();
            let mt = (w1(r) / r + nu * w2(r)).abs();
            mr.max(mt)
        })
        .fold(0.0, f64::max)
}

/// Peak thrust of the motors in a mount for the simulated configuration,
/// N, and how it was found.
fn mount_thrust(
    design: &Design,
    mount: usize,
    config: Option<&str>,
    loads: &LoadResult,
) -> Option<(f64, String)> {
    let mm = design.motor_mounts.iter().find(|m| m.component == mount)?;
    let key = config
        .or(design.default_config.as_deref())
        .and_then(|c| mm.motors.get(c))
        .or_else(|| mm.motors.values().next())?;
    let count = mm.count.max(1) as f64;
    if let Some(m) = design.motor_for(key) {
        let peak = m.thrust.iter().cloned().fold(0.0, f64::max);
        if peak > 0.0 {
            return Some((
                peak * count,
                format!(
                    "peak thrust of {}{} {:.0} N",
                    if count > 1.0 {
                        format!("{count:.0} × ")
                    } else {
                        String::new()
                    },
                    m.designation,
                    peak * count
                ),
            ));
        }
    }
    // No curve in the file: the flight's peak thrust (all motors burning
    // then), which is on the safe side for this mount.
    let peak = loads.samples.iter().map(|s| s.thrust).fold(0.0, f64::max);
    (peak > 0.0).then(|| {
        (
            peak,
            format!(
                "peak flight thrust {peak:.0} N (no curve for {})",
                key.designation
            ),
        )
    })
}

fn glue_check(
    name: &str,
    glue: &Material,
    tau: f64,
    temp: f64,
    fs: f64,
    what: &str,
) -> (Check, Option<f64>) {
    let tg = glue
        .limit("glass_transition_wet")
        .or_else(|| glue.limit("glass_transition"))
        .map(|tg| (tg, format!("{} Tg {:.0} °C", glue.name, tg - 273.15)));
    match property(glue, &["shear_strength"], temp, tg.as_ref()) {
        Ok((allow, label)) => (
            verdict_check(
                name,
                allow,
                tau,
                fs,
                format!(
                    "{what}: {} shear vs {} {label} {}",
                    mpa(tau),
                    glue.name,
                    mpa(allow)
                ),
                0.0,
            ),
            Some(tau * fs / allow),
        ),
        Err(e) => (
            no_data(name, format!("{what}: {} shear; {e}", mpa(tau)), None),
            None,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn mount_checks(
    design: &Design,
    loads: &LoadResult,
    heating: Option<&HeatingResult>,
    lib: &Library,
    aliases: &Aliases,
    opts: &StrengthOptions,
    config: Option<&str>,
) -> Vec<PartStrength> {
    let fs = opts.factor_of_safety;
    let glue = opts.adhesive.as_deref().and_then(|id| lib.get(id));
    let mut out: Vec<PartStrength> = Vec::new();
    for mm in &design.motor_mounts {
        let ti = mm.component;
        let tube = &design.components[ti];
        let Geometry::Tube {
            outer_radius: tube_r,
            ..
        } = tube.geometry
        else {
            continue;
        };
        let Some((thrust, how)) = mount_thrust(design, ti, config, loads) else {
            continue;
        };
        // Centering rings round this tube: same stage, overlapping it, with
        // the tube's outside as their hole.
        let rings: Vec<usize> = design
            .components
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                c.kind == "centeringring"
                    && c.stage == tube.stage
                    && c.x < tube.x + tube.length
                    && c.x + c.length > tube.x
                    && matches!(c.geometry, Geometry::Ring { inner_radius, outer_radius }
                        if (inner_radius - tube_r).abs() < 1.5e-3 && outer_radius > inner_radius)
            })
            .map(|(i, _)| i)
            .collect();
        let share = thrust / rings.len().max(1) as f64;
        for &ri in &rings {
            let c = &design.components[ri];
            let Geometry::Ring {
                outer_radius: a,
                inner_radius: b,
            } = c.geometry
            else {
                continue;
            };
            let t = c.length;
            if t <= 0.0 {
                continue;
            }
            let m = ring_moment(a, b, share);
            let sigma = 6.0 * m / (t * t);
            let what = format!(
                "{} of the {how}, shared by {} ring{}: {} bending in a {:.1} mm ring",
                format_args!("{share:.0} N"),
                rings.len(),
                if rings.len() == 1 { "" } else { "s" },
                mpa(sigma),
                t * 1000.0
            );
            let temp = part_temperature(heating, ri);
            let mut checks = Vec::new();
            let mut util: Option<f64> = None;
            let mut note = |u: f64| util = Some(util.map_or(u, |x: f64| x.max(u)).min(99.99));
            checks.push(match library_material(design, ri, heating, lib, aliases) {
                Some(mat) => match property(
                    mat,
                    bending_properties(mat),
                    temp,
                    composite_tg(mat, opts).as_ref(),
                ) {
                    Ok((allow, label)) => {
                        note(sigma * fs / allow);
                        verdict_check(
                            "centering ring under thrust",
                            allow,
                            sigma,
                            fs,
                            format!("{what} vs {label} {}", mpa(allow)),
                            0.0,
                        )
                    }
                    Err(e) => no_data("centering ring under thrust", format!("{what}; {e}"), None),
                },
                None => no_data(
                    "centering ring under thrust",
                    format!("{what}; material has no strength data in the library"),
                    None,
                ),
            });
            if let Some(g) = glue {
                // The inner bond is the shorter, so the more loaded one.
                let tau = share / (2.0 * PI * b * t);
                let (ck, u) = glue_check(
                    "centering ring bond",
                    g,
                    tau,
                    temp,
                    fs,
                    &format!(
                        "{share:.0} N through the {:.1} mm bond to the motor tube",
                        t * 1000.0
                    ),
                );
                if let Some(u) = u {
                    note(u);
                }
                checks.push(ck);
            }
            out.push(PartStrength {
                component: ri,
                checks,
                peak_stress: Some(sigma),
                utilisation: util,
                stress_profile: Vec::new(),
                utilisation_profile: Vec::new(),
                fe_map: Vec::new(),
                fe_allowable: None,
                allowable: None,
            });
        }
        // Engine blocks inside the tube take the whole thrust through their
        // bond to its wall.
        if let Some(g) = glue {
            for (bi, c) in design.components.iter().enumerate() {
                if c.kind != "engineblock" || c.parent != Some(ti) || c.length <= 0.0 {
                    continue;
                }
                let Geometry::Ring { outer_radius, .. } = c.geometry else {
                    continue;
                };
                let tau = thrust / (2.0 * PI * outer_radius * c.length);
                let (ck, u) = glue_check(
                    "engine block bond",
                    g,
                    tau,
                    part_temperature(heating, bi),
                    fs,
                    &format!(
                        "{how} through the {:.1} mm bond to the motor tube",
                        c.length * 1000.0
                    ),
                );
                out.push(PartStrength {
                    component: bi,
                    checks: vec![ck],
                    peak_stress: Some(tau),
                    utilisation: u.map(|u| u.min(99.99)),
                    stress_profile: Vec::new(),
                    utilisation_profile: Vec::new(),
                    fe_map: Vec::new(),
                    fe_allowable: None,
                    allowable: None,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_ring_is_a_clamped_guided_beam() {
        // A thin annulus is a strip of length L = a − b, clamped at one end
        // and guided at the other, under w = P/(2πb) per unit width:
        // M = w·L/2 at both ends.
        let (a, b, p): (f64, f64, f64) = (0.050, 0.0495, 1000.0);
        let w = p / (2.0 * PI * b);
        let beam = w * (a - b) / 2.0;
        let m = ring_moment(a, b, p);
        assert!((m / beam - 1.0).abs() < 0.01, "{m} vs {beam}");
    }

    #[test]
    fn wide_ring_matches_the_closed_form() {
        // Solving the plate equation by hand for the edge moments:
        // M(a) = P/(4π)·|1 − 2b²·ln(a/b)/(a² − b²)|,
        // M(b) = P/(4π)·|1 − 2a²·ln(a/b)/(a² − b²)|; for b/a = 0.5 the inner
        // edge carries the larger one.
        let (a, b, p): (f64, f64, f64) = (0.04, 0.02, 500.0);
        let k = (a / b).ln() / (a * a - b * b);
        let ma = p / (4.0 * PI) * (1.0 - 2.0 * b * b * k).abs();
        let mb = p / (4.0 * PI) * (1.0 - 2.0 * a * a * k).abs();
        assert!(mb > ma);
        let m = ring_moment(a, b, p);
        assert!((m / mb - 1.0).abs() < 1e-6, "{m} vs {mb}");
    }
}
