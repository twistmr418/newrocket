//! Normal-force aerodynamics: Barrowman's method as OpenRocket 23.09
//! implements it (GPL-3.0, © OpenRocket contributors), ported so that the
//! flight core matches OpenRocket's stability numbers.
//!
//! - Nose cones and transitions: slender-body C_Nα = 2 (A_aft − A_fore) / A_ref
//!   at the volume-based centre of pressure, plus body lift
//!   K · A_planform / A_ref · sin α · sinc α at the planform centroid
//!   (K = 1.1).
//! - Body tubes: body lift only.
//! - Fin sets: Barrowman / Diederich lift slope from the fin's strip
//!   geometry (span, area, mid-chord sweep), the same three-term
//!   Busemann expansion above Mach 1.5, OpenRocket's polynomial blend in
//!   between and fin–fin interference for more than four fins.
//! - Fin–body interference: by default OpenRocket 26's NACA Report 1307
//!   model (fin-in-body and body-in-fin lift, the body share placed on the
//!   body behind the fin) for trapezoid fins on a body tube, and
//!   (1 + τ)² fading to (1 + τ) through the transonic range elsewhere.
//!   [`Interference::Barrowman`] keeps OpenRocket 23.09's 1 + r/(s + r).
//!
//! All coefficients use the rocket's reference area A_ref (largest body
//! cross-section). Positions are from the nose tip, m.

use crate::design::{Component, Design, FinShape, Geometry};
use crate::naca1307;
use std::f64::consts::PI;

const STALL_ANGLE: f64 = 20.0 * PI / 180.0;
const DIVISIONS: usize = 48;
const CNA_SUBSONIC: f64 = 0.9;
const CNA_SUPERSONIC: f64 = 1.5;
const BODY_LIFT_K: f64 = 1.1;
const GAMMA: f64 = 1.4;

/// Normal-force slope and its centre of pressure for one part.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PartLift {
    pub component: usize,
    /// Per radian, on the reference area.
    pub cna: f64,
    /// Centre of pressure from the nose tip, m.
    pub cp: f64,
}

/// Whole-rocket result.
#[derive(Debug, Clone, PartialEq)]
pub struct Lift {
    pub cna: f64,
    pub cp: f64,
    pub parts: Vec<PartLift>,
}

/// Fin planform reduced to the quantities the lift formulas need.
#[derive(Debug, Clone, Copy)]
pub struct FinGeometry {
    pub span: f64,
    pub area: f64,
    /// Mean aerodynamic chord and its leading edge from the root leading edge, m.
    pub mac_length: f64,
    pub mac_lead: f64,
    /// Cosine of the mid-chord sweep.
    pub cos_gamma: f64,
    /// Cosine of the leading-edge sweep.
    pub cos_gamma_lead: f64,
    pub aspect_ratio: f64,
}

/// NACA 1307 geometry of a trapezoid fin set on a body tube, when the
/// report applies (OpenRocket createBodyFinInterferenceModel).
fn fin_body_model(
    design: &Design,
    ci: usize,
    shape: &FinShape,
    body_r: f64,
    g: &FinGeometry,
) -> Option<naca1307::FinBody> {
    let FinShape::Trapezoid {
        root_chord,
        tip_chord,
        sweep,
        ..
    } = shape
    else {
        return None;
    };
    let c = &design.components[ci];
    let pi = c.parent?;
    let tube = &design.components[pi];
    if tube.kind != "bodytube" || c.x - tube.x < -1e-9 {
        return None;
    }
    // Flush tubes of the same radius behind it count as one cylinder.
    let radius = |b: &Component, at_end: bool| {
        b.geometry
            .radius_at(if at_end { b.length } else { 0.0 }, b.length)
            .unwrap_or(f64::NAN)
    };
    let r = radius(tube, true);
    let mut end = tube.x + tube.length;
    for next in design.components[pi + 1..]
        .iter()
        .filter(|o| o.parent == tube.parent)
        .filter(|o| matches!(o.kind.as_str(), "nosecone" | "transition" | "bodytube"))
    {
        if next.kind != "bodytube"
            || (next.x - end).abs() > 1e-9
            || (radius(next, false) - r).abs() > 1e-9
            || (radius(next, true) - r).abs() > 1e-9
        {
            break;
        }
        end = next.x + next.length;
    }
    let m = naca1307::FinBody {
        body_radius: body_r,
        span: g.span,
        root_chord: *root_chord,
        tip_chord: *tip_chord,
        sweep: *sweep,
        aspect_ratio: g.aspect_ratio,
        body_end: end - c.x,
    };
    m.applicable().then_some(m)
}

/// Outline of a fin from the root leading edge, root included, as
/// OpenRocket builds it.
pub(crate) fn fin_points(shape: &FinShape) -> Vec<[f64; 2]> {
    match shape {
        FinShape::Trapezoid {
            root_chord,
            tip_chord,
            sweep,
            height,
        } => vec![
            [0.0, 0.0],
            [*sweep, *height],
            [sweep + tip_chord, *height],
            [*root_chord, 0.0],
        ],
        FinShape::Elliptical { root_chord, height } => {
            // OpenRocket's EllipticalFinSet: 31 points on a half ellipse.
            let n = 31;
            (0..n)
                .map(|i| {
                    let a = PI * i as f64 / (n - 1) as f64;
                    [root_chord * (1.0 - a.cos()) / 2.0, height * a.sin()]
                })
                .collect()
        }
        FinShape::Freeform { points } => points.clone(),
    }
}

/// Leading and trailing edge of a fin at evenly spaced heights, root to tip.
fn fin_strips(shape: &FinShape) -> ([f64; DIVISIONS], [f64; DIVISIONS]) {
    let points = fin_points(shape);
    let span = shape.height();
    let mut lead = [f64::INFINITY; DIVISIONS];
    let mut trail = [f64::NEG_INFINITY; DIVISIONS];
    if span > 0.0 {
        for w in points.windows(2) {
            let ([x1, y1], [x2, y2]) = (w[0], w[1]);
            if (y1 - y2).abs() < 0.001 {
                continue;
            }
            let idx = |y: f64| {
                ((y * 1.0001 / span * (DIVISIONS - 1) as f64) as isize)
                    .clamp(0, DIVISIONS as isize - 1) as usize
            };
            let (mut i1, mut i2) = (idx(y1), idx(y2));
            if i1 > i2 {
                std::mem::swap(&mut i1, &mut i2);
            }
            for i in i1..=i2 {
                let y = i as f64 * span / (DIVISIONS - 1) as f64;
                let x = ((y - y2) / (y1 - y2) * x1 + (y1 - y) / (y1 - y2) * x2)
                    .clamp(x1.min(x2), x1.max(x2));
                lead[i] = lead[i].min(x);
                trail[i] = trail[i].max(x);
            }
        }
    }
    for i in 0..DIVISIONS {
        if !lead[i].is_finite() || !trail[i].is_finite() {
            lead[i] = 0.0;
            trail[i] = 0.0;
        }
    }
    (lead, trail)
}

/// Strip geometry of a fin (FinSetCalc.calculateFinGeometry).
pub fn fin_geometry(shape: &FinShape) -> FinGeometry {
    let span = shape.height();
    let area = shape.area();
    let (lead, trail) = fin_strips(shape);
    let dy = span / (DIVISIONS - 1) as f64;
    let (mut mac_length, mut mac_lead, mut strip_area, mut cos_gamma, mut cos_lead) =
        (0.0, 0.0, 0.0, 0.0, 0.0);
    for i in 0..DIVISIONS {
        let length = trail[i] - lead[i];
        mac_length += length * length;
        mac_lead += lead[i] * length;
        strip_area += length;
        if i > 0 {
            let dx = (trail[i] + lead[i]) / 2.0 - (trail[i - 1] + lead[i - 1]) / 2.0;
            cos_gamma += dy / dx.hypot(dy);
            cos_lead += dy / (lead[i] - lead[i - 1]).hypot(dy);
        }
    }
    strip_area *= dy;
    mac_length *= dy;
    mac_lead *= dy;
    if strip_area > 0.0 {
        mac_length /= strip_area;
        mac_lead /= strip_area;
    } else {
        mac_length = 0.0;
        mac_lead = 0.0;
    }
    cos_gamma /= (DIVISIONS - 1) as f64;
    cos_lead /= (DIVISIONS - 1) as f64;
    FinGeometry {
        span,
        area,
        mac_length,
        mac_lead,
        cos_gamma,
        cos_gamma_lead: cos_lead,
        aspect_ratio: if area > 0.0 {
            2.0 * span * span / area
        } else {
            0.0
        },
    }
}

/// Busemann coefficients at Mach `m` (≥ 1.5), linearly interpolated on a
/// 0.1 Mach grid up to Mach 5 as OpenRocket does.
fn busemann(m: f64) -> (f64, f64, f64) {
    let exact = |m: f64| {
        let b = (m * m - 1.0).max(0.0).sqrt();
        (
            2.0 / b,
            ((GAMMA + 1.0) * m.powi(4) - 4.0 * b * b) / (4.0 * b.powi(4)),
            ((GAMMA + 1.0) * m.powi(8)
                + (2.0 * GAMMA * GAMMA - 7.0 * GAMMA - 5.0) * m.powi(6)
                + 10.0 * (GAMMA + 1.0) * m.powi(4)
                + 8.0)
                / (6.0 * b.powi(7)),
        )
    };
    let n = ((5.0 - CNA_SUPERSONIC) * 10.0) as usize; // grid points
    let last = CNA_SUPERSONIC + (n - 1) as f64 * 0.1;
    let m = m.clamp(CNA_SUPERSONIC, last);
    let i = (((m - CNA_SUPERSONIC) / 0.1).floor() as usize).min(n - 2);
    let (x0, x1) = (
        CNA_SUPERSONIC + i as f64 * 0.1,
        CNA_SUPERSONIC + (i + 1) as f64 * 0.1,
    );
    let (a, b) = (exact(x0), exact(x1));
    let f = (m - x0) / (x1 - x0);
    (
        a.0 + f * (b.0 - a.0),
        a.1 + f * (b.1 - a.1),
        a.2 + f * (b.2 - a.2),
    )
}

/// Lift slope of one isolated fin on the reference area
/// (FinSetCalc.calculateFinCNa1).
pub fn fin_cna1(g: &FinGeometry, mach: f64, aoa: f64, a_ref: f64) -> f64 {
    let alpha = aoa.min(PI - aoa).min(STALL_ANGLE);
    let s2 = g.span * g.span;
    let sub = |m: f64| {
        2.0 * PI * s2
            / (1.0
                + (1.0 + (1.0 - m * m) * (s2 / (g.area * g.cos_gamma)).powi(2))
                    .max(0.0)
                    .sqrt())
            / a_ref
    };
    let sup = |m: f64| {
        let (k1, k2, k3) = busemann(m);
        g.area * (k1 + k2 * alpha + k3 * alpha * alpha) / a_ref
    };
    if mach <= CNA_SUBSONIC {
        return sub(mach);
    }
    if mach >= CNA_SUPERSONIC {
        return sup(mach);
    }
    // Transonic: the quartic through value and slope at both ends, with
    // zero second derivative at the subsonic end (PolyInterpolator).
    let sq = (1.0 + (1.0 - CNA_SUBSONIC.powi(2)) * (s2 / (g.area * g.cos_gamma)).powi(2))
        .max(0.0)
        .sqrt();
    let sub_v = sub(CNA_SUBSONIC);
    let sub_d = 2.0 * CNA_SUBSONIC * PI * g.span.powi(6)
        / ((g.area * g.cos_gamma).powi(2) * a_ref * sq * (1.0 + sq).powi(2));
    let sup_v = sup(CNA_SUPERSONIC);
    let b = (CNA_SUPERSONIC.powi(2) - 1.0).powf(1.5);
    let sup_d = -g.area / a_ref * 2.0 * CNA_SUPERSONIC / b;
    quartic_blend(mach, sub_v, sup_v, sub_d, sup_d)
}

/// p(x) = Σ c_k x^k of degree 4 with p(x0)=v0, p(x1)=v1, p'(x0)=d0,
/// p'(x1)=d1 and p''(x0)=0, x0 = 0.9 and x1 = 1.5.
fn quartic_blend(x: f64, v0: f64, v1: f64, d0: f64, d1: f64) -> f64 {
    let (x0, x1) = (CNA_SUBSONIC, CNA_SUPERSONIC);
    // Rows: p(x0), p(x1), p'(x0), p'(x1), p''(x0); unknowns c0..c4.
    let row = |x: f64, der: usize| -> [f64; 5] {
        let mut r = [0.0; 5];
        for (k, slot) in r.iter_mut().enumerate() {
            *slot = match der {
                0 => x.powi(k as i32),
                1 if k >= 1 => k as f64 * x.powi(k as i32 - 1),
                2 if k >= 2 => (k * (k - 1)) as f64 * x.powi(k as i32 - 2),
                _ => 0.0,
            };
        }
        r
    };
    let mut a = [row(x0, 0), row(x1, 0), row(x0, 1), row(x1, 1), row(x0, 2)];
    let mut b = [v0, v1, d0, d1, 0.0];
    // Gaussian elimination with partial pivoting.
    #[allow(clippy::needless_range_loop)]
    for c in 0..5 {
        let p = (c..5)
            .max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))
            .unwrap();
        a.swap(c, p);
        b.swap(c, p);
        for r in c + 1..5 {
            let f = a[r][c] / a[c][c];
            for k in c..5 {
                a[r][k] -= f * a[c][k];
            }
            b[r] -= f * b[c];
        }
    }
    let mut coef = [0.0; 5];
    for c in (0..5).rev() {
        let s: f64 = (c + 1..5).map(|k| a[c][k] * coef[k]).sum();
        coef[c] = (b[c] - s) / a[c][c];
    }
    coef.iter()
        .enumerate()
        .map(|(k, c)| c * x.powi(k as i32))
        .sum()
}

/// Fraction of the MAC behind its leading edge where the fin's lift acts
/// (FinSetCalc.calculateCPPos).
/// Chordwise CP position as a fraction of chord, for aspect ratio `ar`.
pub fn fin_cp_fraction(ar: f64, mach: f64) -> f64 {
    if mach <= 0.5 {
        return 0.25;
    }
    if mach >= 2.0 {
        let beta = (mach * mach - 1.0).sqrt();
        return (ar * beta - 0.67) / (2.0 * ar * beta - 1.0);
    }
    let denom = (1.0 - 3.4641 * ar).powi(2);
    let poly = [
        9.16049 * (-0.588838 + ar) * (-0.20624 + ar) / denom,
        -31.6049 * (-0.705375 + ar) * (-0.198476 + ar) / denom,
        55.3086 * (-0.711482 + ar) * (-0.196772 + ar) / denom,
        -39.5062 * (-0.72074 + ar) * (-0.194245 + ar) / denom,
        12.8395 * (-0.725688 + ar) * (-0.19292 + ar) / denom,
        -1.58025 * (-0.728769 + ar) * (-0.192105 + ar) / denom,
    ];
    poly.iter()
        .enumerate()
        .map(|(i, c)| c * mach.powi(i as i32))
        .sum()
}

/// Normal force of the whole rocket at Mach `mach` and angle of attack
/// `aoa` (rad). Only parts of stages in `active` count (all when empty).
///
/// `roll_plane` is the roll angle of the plane the airflow comes in on,
/// measured like the fins' roll position (OpenRocket's θ). It matters only
/// for sets of one or two fins; `None` averages over all roll angles.
pub fn normal_force(
    design: &Design,
    mach: f64,
    aoa: f64,
    roll_plane: Option<f64>,
    active: &[usize],
) -> Lift {
    normal_force_with(
        design,
        mach,
        aoa,
        roll_plane,
        active,
        Interference::default(),
    )
}

/// How lift is shared between fins and the body they sit on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Interference {
    /// OpenRocket 23.09 and earlier: fin lift times (1 + τ).
    Barrowman,
    /// OpenRocket 26: NACA Report 1307 fin-in-body and body-in-fin lift,
    /// with the body share placed where the report puts it.
    #[default]
    Naca1307,
}

/// [`normal_force`] with a chosen fin-body interference model.
pub fn normal_force_with(
    design: &Design,
    mach: f64,
    aoa: f64,
    roll_plane: Option<f64>,
    active: &[usize],
    model: Interference,
) -> Lift {
    let r_ref = design.max_radius();
    let a_ref = PI * r_ref * r_ref;
    let aoa = aoa.clamp(0.0, PI);
    let (sin, sinc) = (aoa.sin(), if aoa > 1e-9 { aoa.sin() / aoa } else { 1.0 });
    let mut parts = Vec::new();
    for (ci, c) in design.components.iter().enumerate() {
        if !active.is_empty() && !active.contains(&c.stage) {
            continue;
        }
        let external_body = matches!(c.kind.as_str(), "nosecone" | "transition" | "bodytube");
        if external_body && c.length > 0.0 && a_ref > 0.0 {
            // Integrate the profile for volume and planform.
            let n = 200;
            let dx = c.length / n as f64;
            let r_at = |x: f64| c.geometry.radius_at(x, c.length).unwrap_or(0.0);
            let (mut vol, mut plan, mut plan_moment) = (0.0, 0.0, 0.0);
            for i in 0..n {
                let (x0, x1) = (i as f64 * dx, (i + 1) as f64 * dx);
                let (r0, r1) = (r_at(x0), r_at(x1));
                // Frustum volume and trapezoid planform of the slice.
                vol += PI * dx / 3.0 * (r0 * r0 + r0 * r1 + r1 * r1);
                let a = (r0 + r1) * dx;
                plan += a;
                let xc = if r0 + r1 > 0.0 {
                    x0 + dx * (r0 + 2.0 * r1) / (3.0 * (r0 + r1))
                } else {
                    0.5 * (x0 + x1)
                };
                plan_moment += a * xc;
            }
            let (r0, r1) = (r_at(0.0), r_at(c.length));
            // Body lift (OpenRocket getLiftCP), fades at very low speed and
            // high angle.
            let mul = if mach < 0.05 && aoa > PI / 4.0 {
                (mach / 0.05).powi(2)
            } else {
                1.0
            };
            let lift_w = mul * BODY_LIFT_K * plan / a_ref * sin * sinc;
            let lift_x = if plan > 0.0 {
                plan_moment / plan
            } else {
                0.5 * c.length
            };
            let (mut w, mut wx) = (lift_w, lift_w * lift_x);
            if (r0 - r1).abs() > 1e-12 {
                let (a0, a1) = (PI * r0 * r0, PI * r1 * r1);
                let cna = 2.0 * (a1 - a0) * sinc / a_ref;
                let cp = (c.length * a1 - vol) / (a1 - a0);
                w += cna;
                wx += cna * cp;
            }
            if w.abs() > 0.0 {
                parts.push(PartLift {
                    component: ci,
                    cna: w,
                    cp: c.x + wx / w,
                });
            }
            continue;
        }
        if let Geometry::FinSet {
            count, shape, roll, ..
        } = &c.geometry
        {
            let g = fin_geometry(shape);
            if g.area <= 0.0 || a_ref <= 0.0 {
                continue;
            }
            let cna1 = fin_cna1(&g, mach, aoa, a_ref);
            // Σ sin²(θ − φ_k) over the fins: N/2 for three or more evenly
            // spaced fins, and on average over θ.
            let n = *count as f64;
            let mut cna = match roll_plane {
                Some(theta) if *count <= 2 => {
                    cna1 * (0..*count)
                        .map(|k| (theta - roll - 2.0 * PI * k as f64 / n).sin().powi(2))
                        .sum::<f64>()
                }
                _ => cna1 * n / 2.0,
            };
            // Fins sharing the same stretch of the same body.
            let lead = c.x;
            let trail = c.x + shape.root_chord();
            let parallel: u32 = if trail - lead < 0.007 {
                *count
            } else {
                design
                    .components
                    .iter()
                    .filter(|o| o.parent == c.parent)
                    .filter_map(|o| match &o.geometry {
                        Geometry::FinSet { count, shape, .. }
                            if o.x < trail - 0.005 && o.x + shape.root_chord() > lead + 0.005 =>
                        {
                            Some(*count)
                        }
                        _ => None,
                    })
                    .sum::<u32>()
                    .max(*count)
            };
            cna *= match parallel {
                0..=4 => 1.0,
                5 => 0.948,
                6 => 0.913,
                7 => 0.854,
                8 => 0.81,
                _ => 0.75,
            };
            // Body radius at the fin's leading edge root (OpenRocket getBodyRadius).
            let body_r = c
                .parent
                .and_then(|p| {
                    let b = &design.components[p];
                    b.geometry.radius_at(c.x - b.x, b.length)
                })
                .unwrap_or(0.0);
            let tau = body_r / (g.span + body_r);
            let tau = if tau.is_finite() { tau } else { 0.0 };
            let fin_cp = g.mac_lead + fin_cp_fraction(g.aspect_ratio, mach) * g.mac_length;
            let mut x = fin_cp;
            match model {
                Interference::Barrowman => cna *= 1.0 + tau,
                Interference::Naca1307 => {
                    // OpenRocket 26 FinSetCalc: NACA Report 1307 where its
                    // geometry holds, the (1 + τ)² fallback elsewhere, faded
                    // between 10° and the 20° stall angle.
                    let isolated = cna;
                    let fallback = isolated * naca1307::fallback_factor(tau, mach);
                    let weight = naca1307::applicability_weight(aoa);
                    let model = fin_body_model(design, ci, shape, body_r, &g);
                    match model {
                        Some(m) if weight > 0.0 => {
                            let f = m.factors(mach, cna1 * a_ref / g.area);
                            let (fin_cna, body_cna) = (isolated * f.fin, isolated * f.body);
                            let naca = fin_cna + body_cna;
                            let fb_moment = fallback * fin_cp;
                            let naca_moment = fin_cna * fin_cp + body_cna * f.body_cp;
                            cna = fallback + weight * (naca - fallback);
                            if cna > 1e-12 {
                                x = (fb_moment + weight * (naca_moment - fb_moment)) / cna;
                            }
                        }
                        _ => cna = fallback,
                    }
                }
            }
            parts.push(PartLift {
                component: ci,
                cna,
                cp: c.x + x,
            });
        }
        if let Geometry::TubeFinSet {
            count,
            outer_radius,
            thickness,
            ..
        } = &c.geometry
        {
            // Ribner's ring airfoil, one term per tube (OpenRocket TubeFinSetCalc).
            if *outer_radius < 0.001 || c.length <= 0.0 || a_ref <= 0.0 {
                continue;
            }
            let inner = (outer_radius - thickness).max(0.0);
            let ar = 2.0 * inner / c.length;
            let arp = 2.0 * ar / PI;
            let cna = 2.0 * (arp / (1.0 + arp)) * PI * PI * inner * c.length / a_ref;
            parts.push(PartLift {
                component: ci,
                cna: cna * *count as f64,
                cp: c.x + fin_cp_fraction(ar, mach) * c.length,
            });
        }
    }
    // Everything inside a pod set or side booster is repeated per instance.
    for p in &mut parts {
        p.cna *= design.copies(p.component);
    }
    let cna: f64 = parts.iter().map(|p| p.cna).sum();
    let cp = if cna.abs() > 0.0 {
        parts.iter().map(|p| p.cna * p.cp).sum::<f64>() / cna
    } else {
        f64::NAN
    };
    Lift { cna, cp, parts }
}

/// Roll moment coefficients of the whole rocket (moment over dynamic
/// pressure × reference area × reference length, the largest body diameter):
/// the turning moment of canted fins and the damping that opposes the roll
/// (OpenRocket's FinSetCalc). `cant` gives a component's cant angle, rad.
pub fn roll_moment(
    design: &Design,
    mach: f64,
    speed: f64,
    aoa: f64,
    roll_rate: f64,
    active: &[usize],
    cant: &dyn Fn(usize, f64) -> f64,
) -> (f64, f64) {
    let r_ref = design.max_radius();
    let a_ref = PI * r_ref * r_ref;
    let l_ref = 2.0 * r_ref;
    let (mut force, mut damp) = (0.0, 0.0);
    for (ci, c) in design.components.iter().enumerate() {
        if !active.is_empty() && !active.contains(&c.stage) {
            continue;
        }
        let Geometry::FinSet {
            count,
            shape,
            cant: own,
            ..
        } = &c.geometry
        else {
            continue;
        };
        let angle = cant(ci, *own);
        let g = fin_geometry(shape);
        if (angle == 0.0 && roll_rate == 0.0) || g.area <= 0.0 || g.span <= 0.0 {
            continue;
        }
        let n = *count as f64 * design.copies(ci);
        let body = c
            .parent
            .and_then(|p| {
                let b = &design.components[p];
                b.geometry.radius_at(c.x - b.x, b.length)
            })
            .unwrap_or(0.0);
        let (lead, trail) = fin_strips(shape);
        let chord: Vec<f64> = lead.iter().zip(&trail).map(|(a, b)| b - a).collect();
        let dy = g.span / (DIVISIONS - 1) as f64;
        let sum: f64 = chord.iter().sum();
        let mac_span = chord
            .iter()
            .enumerate()
            .map(|(i, l)| i as f64 * dy * l)
            .sum::<f64>()
            / sum;
        let rectangular = matches!(shape, FinShape::Trapezoid { root_chord, tip_chord, sweep, .. }
            if (root_chord - tip_chord).abs() < 1e-6 && sweep.abs() < 1e-6);
        let factor =
            naca1307::incidence_selected(body / (g.span + body), mach, g.aspect_ratio, rectangular);
        let mut f = (mac_span + body) * fin_cna1(&g, mach, aoa, a_ref) * factor * angle / l_ref;
        if aoa > STALL_ANGLE {
            f *= (1.0 - (aoa - STALL_ANGLE) / (STALL_ANGLE / 2.0)).clamp(0.0, 1.0);
        }
        force += n * f;
        damp += n * roll_damping(&chord, g.span, body, mach, speed, roll_rate) / (a_ref * l_ref);
    }
    (force, damp)
}

/// Roll damping of one fin over q, m³ (FinSetCalc.calculateDampingMoment).
fn roll_damping(chord: &[f64], span: f64, body: f64, mach: f64, speed: f64, rate: f64) -> f64 {
    if rate.abs() < 0.1 || speed < 1e-8 {
        return 0.0;
    }
    let n = chord.len();
    let dy = span / (n - 1) as f64;
    // OpenRocket's β, which never falls below 0.25 near Mach 1.
    let beta = |m: f64| (m * m - 1.0).abs().sqrt().max(0.25);
    let limit = 15f64.to_radians();
    if rate.abs() * (body + span) / speed > limit {
        let s: f64 = chord
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let d = body + span * i as f64 / n as f64;
                l * d * (rate.abs() * d / speed).min(limit)
            })
            .sum();
        return rate.signum() * s * (span / n as f64) * 2.0 * PI / beta(mach);
    }
    let subsonic = |m: f64| {
        let s: f64 = chord
            .iter()
            .enumerate()
            .map(|(i, l)| l * (body + i as f64 * dy).powi(2))
            .sum();
        2.0 * PI * rate * s * dy / (speed * beta(m))
    };
    let supersonic = |m: f64| {
        let (k1, k2, k3) = busemann(m);
        let s: f64 = chord
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let y = body + i as f64 * dy;
                let a = rate * y / speed;
                (k1 * a + k2 * a * a + k3 * a * a * a) * l * y
            })
            .sum();
        s * dy
    };
    if mach <= CNA_SUBSONIC {
        subsonic(mach)
    } else if mach >= CNA_SUPERSONIC {
        supersonic(mach)
    } else {
        let f = (mach - CNA_SUBSONIC) / (CNA_SUPERSONIC - CNA_SUBSONIC);
        subsonic(CNA_SUBSONIC - 0.01) * (1.0 - f) + supersonic(CNA_SUPERSONIC + 0.01) * f
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trapezoid_fin_geometry() {
        // Root 0.1, tip 0.05, sweep 0.05, span 0.05: area 3.75e-3 m².
        let g = fin_geometry(&FinShape::Trapezoid {
            root_chord: 0.1,
            tip_chord: 0.05,
            sweep: 0.05,
            height: 0.05,
        });
        assert!((g.area - 3.75e-3).abs() < 1e-9);
        // MAC of a trapezoid: 2/3 (cr + ct − cr ct/(cr + ct)) = 0.0778 m.
        assert!((g.mac_length - 0.0778).abs() < 0.001, "{}", g.mac_length);
        // Mid-chord sweep: the mid-chord moves 0.05 + 0.025 − 0.05 = 0.025 over 0.05.
        let gamma = (0.025f64 / 0.05).atan();
        assert!((g.cos_gamma - gamma.cos()).abs() < 1e-3);
    }

    #[test]
    fn blend_meets_both_ends() {
        let f = |x| quartic_blend(x, 1.0, 2.0, 0.5, -0.3);
        assert!((f(0.9) - 1.0).abs() < 1e-9 && (f(1.5) - 2.0).abs() < 1e-9);
        let h = 1e-6;
        assert!(((f(0.9 + h) - f(0.9 - h)) / (2.0 * h) - 0.5).abs() < 1e-5);
        assert!(((f(1.5 + h) - f(1.5 - h)) / (2.0 * h) + 0.3).abs() < 1e-5);
    }

    #[test]
    fn conical_nose_cp_at_two_thirds() {
        // Slender-body theory: a cone's CP is 2/3 of its length back, C_Nα = 2.
        let l = 0.3;
        let (a1, vol) = (PI * 0.05f64.powi(2), PI * 0.05f64.powi(2) * l / 3.0);
        let cp = (l * a1 - vol) / a1;
        assert!((cp / l - 2.0 / 3.0).abs() < 1e-12);
    }
}
