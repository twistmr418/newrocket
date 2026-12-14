//! Supersonic edge conditions: the Mach number, pressure and temperature
//! just outside the boundary layer on a surface, behind the shock or
//! expansion that turns the flow onto it.
//!
//! - Compression surfaces (nose cones, flares) use the tangent-cone method:
//!   the exact Taylor–Maccoll conical-flow solution for a cone with the
//!   local surface angle. Above the detachment angle the shock stands off
//!   and modified Newtonian pressure is used behind a normal shock.
//! - Expansion surfaces (boat tails, the body behind a cone) use the
//!   Prandtl–Meyer expansion, isentropic at the total pressure reached.
//!
//! Air is a perfect gas with γ = 1.4. All angles in radians.

use crate::constants::GAMMA_AIR;

const G: f64 = GAMMA_AIR;

/// Flow state outside the boundary layer, as ratios to the free stream.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgeRatios {
    pub mach: f64,
    /// Static pressure over free-stream static pressure.
    pub pressure: f64,
    /// Static temperature over free-stream static temperature.
    pub temperature: f64,
}

impl EdgeRatios {
    pub fn free_stream(mach: f64) -> Self {
        Self {
            mach,
            pressure: 1.0,
            temperature: 1.0,
        }
    }
}

/// T0/T for isentropic flow.
fn t0_ratio(m: f64) -> f64 {
    1.0 + 0.5 * (G - 1.0) * m * m
}

/// p0/p for isentropic flow.
fn p0_ratio(m: f64) -> f64 {
    t0_ratio(m).powf(G / (G - 1.0))
}

/// Mach number from p0/p.
fn mach_from_p0_ratio(r: f64) -> f64 {
    if r <= 1.0 {
        return 0.0;
    }
    (2.0 / (G - 1.0) * (r.powf((G - 1.0) / G) - 1.0)).sqrt()
}

/// Total-pressure ratio across a normal shock at upstream Mach `m` (> 1).
pub fn normal_shock_p0_ratio(m: f64) -> f64 {
    if m <= 1.0 {
        return 1.0;
    }
    let m2 = m * m;
    let a = ((G + 1.0) * m2 / ((G - 1.0) * m2 + 2.0)).powf(G / (G - 1.0));
    let b = ((G + 1.0) / (2.0 * G * m2 - (G - 1.0))).powf(1.0 / (G - 1.0));
    a * b
}

/// Flow deflection behind an oblique shock of angle `beta` at Mach `m`.
pub fn oblique_deflection(m: f64, beta: f64) -> f64 {
    let s2 = (m * beta.sin()).powi(2);
    (2.0 / beta.tan() * (s2 - 1.0) / (m * m * (G + (2.0 * beta).cos()) + 2.0)).atan()
}

/// Prandtl–Meyer function ν(M).
pub fn prandtl_meyer(m: f64) -> f64 {
    if m <= 1.0 {
        return 0.0;
    }
    let k = ((G + 1.0) / (G - 1.0)).sqrt();
    let b = (m * m - 1.0).sqrt();
    k * (b / k).atan() - b.atan()
}

/// Mach number with Prandtl–Meyer angle `nu`.
pub fn prandtl_meyer_inverse(nu: f64) -> f64 {
    let (mut lo, mut hi) = (1.0, 50.0);
    for _ in 0..100 {
        let mid = 0.5 * (lo + hi);
        if prandtl_meyer(mid) < nu {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Cone surface conditions from integrating the Taylor–Maccoll equation
/// inward from a conical shock of angle `beta` at Mach `m`: returns the cone
/// half-angle and the surface Mach number.
/// Integrates the Taylor–Maccoll equation inwards from a shock at `beta`
/// to the cone surface: (cone half-angle, surface Mach). Adaptive
/// Dormand–Prince 5(4) steps held to 1e-12 in the velocities, so the few
/// steps it takes are small only where the flow turns; the surface
/// (Vθ = 0) is found by secant on partial steps. Agrees with fine
/// fixed-step RK4 to 1e-7 rad, weak shocks near the Mach wave included.
fn taylor_maccoll_from_shock(m: f64, beta: f64) -> Option<(f64, f64)> {
    let delta = oblique_deflection(m, beta);
    if delta.is_nan() || delta <= 0.0 {
        return None;
    }
    let mn1 = m * beta.sin();
    let mn2 = ((mn1 * mn1 + 2.0 / (G - 1.0)) / (2.0 * G / (G - 1.0) * mn1 * mn1 - 1.0)).sqrt();
    let m2 = mn2 / (beta - delta).sin();
    let v = (2.0 / ((G - 1.0) * m2 * m2) + 1.0).powf(-0.5);
    let mut y = [v * (beta - delta).cos(), -v * (beta - delta).sin()];
    let mut th = beta;
    let k = 0.5 * (G - 1.0);
    let f = |th: f64, y: [f64; 2]| -> [f64; 2] {
        let [vr, vt] = y;
        let a = k * (1.0 - vr * vr - vt * vt);
        let num = vt * vt * vr - a * (2.0 * vr + vt / th.tan());
        let den = a - vt * vt;
        [vt, num / den]
    };
    // One Dormand–Prince step: (5th-order result, error estimate).
    let step = |th: f64, y: [f64; 2], h: f64| -> ([f64; 2], f64) {
        let ax = |y: [f64; 2], ks: &[([f64; 2], f64)]| {
            let mut o = y;
            for (kk, c) in ks {
                o[0] += h * c * kk[0];
                o[1] += h * c * kk[1];
            }
            o
        };
        let k1 = f(th, y);
        let k2 = f(th + h / 5.0, ax(y, &[(k1, 1.0 / 5.0)]));
        let k3 = f(th + 0.3 * h, ax(y, &[(k1, 3.0 / 40.0), (k2, 9.0 / 40.0)]));
        let k4 = f(
            th + 0.8 * h,
            ax(
                y,
                &[(k1, 44.0 / 45.0), (k2, -56.0 / 15.0), (k3, 32.0 / 9.0)],
            ),
        );
        let k5 = f(
            th + 8.0 / 9.0 * h,
            ax(
                y,
                &[
                    (k1, 19372.0 / 6561.0),
                    (k2, -25360.0 / 2187.0),
                    (k3, 64448.0 / 6561.0),
                    (k4, -212.0 / 729.0),
                ],
            ),
        );
        let k6 = f(
            th + h,
            ax(
                y,
                &[
                    (k1, 9017.0 / 3168.0),
                    (k2, -355.0 / 33.0),
                    (k3, 46732.0 / 5247.0),
                    (k4, 49.0 / 176.0),
                    (k5, -5103.0 / 18656.0),
                ],
            ),
        );
        let y5 = ax(
            y,
            &[
                (k1, 35.0 / 384.0),
                (k3, 500.0 / 1113.0),
                (k4, 125.0 / 192.0),
                (k5, -2187.0 / 6784.0),
                (k6, 11.0 / 84.0),
            ],
        );
        let k7 = f(th + h, y5);
        // 5th minus 4th order weights.
        let e = [
            71.0 / 57600.0,
            0.0,
            -71.0 / 16695.0,
            71.0 / 1920.0,
            -17253.0 / 339200.0,
            22.0 / 525.0,
            -1.0 / 40.0,
        ];
        let ks = [k1, k2, k3, k4, k5, k6, k7];
        let mut err = [0.0f64; 2];
        for (kk, c) in ks.iter().zip(e) {
            err[0] += h * c * kk[0];
            err[1] += h * c * kk[1];
        }
        (y5, err[0].abs().max(err[1].abs()))
    };
    const TOL: f64 = 1e-12;
    let mut h = -beta / 200.0;
    for _ in 0..100_000 {
        if th + h <= 1e-9 {
            h = -0.5 * th;
        }
        let (yn, err) = step(th, y, h);
        let ok = yn[0].is_finite() && yn[1].is_finite();
        if ok && err <= TOL {
            if yn[1] >= 0.0 {
                // Surface inside this step: secant on partial steps.
                let (mut h0, mut t0) = (0.0, y[1]);
                let (mut h1, mut t1) = (h, yn[1]);
                let mut vc = yn[0];
                for _ in 0..8 {
                    if (t1 - t0).abs() < 1e-300 {
                        break;
                    }
                    let hn = h1 - t1 * (h1 - h0) / (t1 - t0);
                    if !hn.is_finite() {
                        break;
                    }
                    let (yp, _) = step(th, y, hn);
                    (h0, t0, h1, t1) = (h1, t1, hn, yp[1]);
                    vc = yp[0];
                    if yp[1].abs() < 1e-15 {
                        break;
                    }
                }
                let mc2 = 2.0 / (G - 1.0) * vc * vc / (1.0 - vc * vc);
                return Some((th + h1, mc2.sqrt()));
            }
            th += h;
            y = yn;
            if th <= 1e-9 {
                return None;
            }
        }
        let grow = if ok && err > 0.0 {
            (0.9 * (TOL / err).powf(0.2)).clamp(0.2, 5.0)
        } else if ok {
            5.0
        } else {
            0.2
        };
        h *= grow;
    }
    None
}

#[cfg(test)]
fn taylor_maccoll_steps(m: f64, beta: f64, div: f64) -> Option<(f64, f64)> {
    let delta = oblique_deflection(m, beta);
    if delta.is_nan() || delta <= 0.0 {
        return None;
    }
    let mn1 = m * beta.sin();
    let mn2 = ((mn1 * mn1 + 2.0 / (G - 1.0)) / (2.0 * G / (G - 1.0) * mn1 * mn1 - 1.0)).sqrt();
    let m2 = mn2 / (beta - delta).sin();
    // Velocity over the maximum (adiabatic) velocity.
    let v = (2.0 / ((G - 1.0) * m2 * m2) + 1.0).powf(-0.5);
    let mut vr = v * (beta - delta).cos();
    let mut vt = -v * (beta - delta).sin();
    let mut th = beta;
    let k = 0.5 * (G - 1.0);
    let f = |th: f64, vr: f64, vt: f64| -> (f64, f64) {
        let a = k * (1.0 - vr * vr - vt * vt);
        let num = vt * vt * vr - a * (2.0 * vr + vt / th.tan());
        let den = a - vt * vt;
        (vt, num / den)
    };
    let h = -1e-4_f64.max(beta / div);
    for _ in 0..200_000 {
        // Classic Runge–Kutta step in θ (h < 0: towards the cone).
        let (k1r, k1t) = f(th, vr, vt);
        let (k2r, k2t) = f(th + 0.5 * h, vr + 0.5 * h * k1r, vt + 0.5 * h * k1t);
        let (k3r, k3t) = f(th + 0.5 * h, vr + 0.5 * h * k2r, vt + 0.5 * h * k2t);
        let (k4r, k4t) = f(th + h, vr + h * k3r, vt + h * k3t);
        let nvr = vr + h / 6.0 * (k1r + 2.0 * k2r + 2.0 * k3r + k4r);
        let nvt = vt + h / 6.0 * (k1t + 2.0 * k2t + 2.0 * k3t + k4t);
        let nth = th + h;
        if !(nvr.is_finite() && nvt.is_finite()) || nth <= 0.0 {
            return None;
        }
        if nvt >= 0.0 {
            // Surface (Vθ = 0) inside this step: a partial Runge–Kutta step
            // to the crossing, refined by secant, keeps the step's order of
            // accuracy (a straight-line interpolation would not).
            let rk = |hp: f64| -> (f64, f64) {
                let (k1r, k1t) = f(th, vr, vt);
                let (k2r, k2t) = f(th + 0.5 * hp, vr + 0.5 * hp * k1r, vt + 0.5 * hp * k1t);
                let (k3r, k3t) = f(th + 0.5 * hp, vr + 0.5 * hp * k2r, vt + 0.5 * hp * k2t);
                let (k4r, k4t) = f(th + hp, vr + hp * k3r, vt + hp * k3t);
                (
                    vr + hp / 6.0 * (k1r + 2.0 * k2r + 2.0 * k3r + k4r),
                    vt + hp / 6.0 * (k1t + 2.0 * k2t + 2.0 * k3t + k4t),
                )
            };
            let (mut h0, mut t0) = (0.0, vt);
            let (mut h1, mut t1) = (h, nvt);
            let mut vc = nvr;
            for _ in 0..6 {
                if (t1 - t0).abs() < 1e-300 {
                    break;
                }
                let hn = h1 - t1 * (h1 - h0) / (t1 - t0);
                if !hn.is_finite() {
                    break;
                }
                let (r, t) = rk(hn);
                (h0, t0, h1, t1) = (h1, t1, hn, t);
                vc = r;
                if t.abs() < 1e-14 {
                    break;
                }
            }
            let thc = th + h1;
            let mc2 = 2.0 / (G - 1.0) * vc * vc / (1.0 - vc * vc);
            return Some((thc, mc2.sqrt()));
        }
        (th, vr, vt) = (nth, nvr, nvt);
    }
    None
}

/// Shock angle and surface conditions on a sharp cone of half-angle
/// `cone` at free-stream Mach `m`, or `None` when the shock detaches.
pub fn taylor_maccoll(m: f64, cone: f64) -> Option<(f64, EdgeRatios)> {
    if m <= 1.0 || cone <= 0.0 {
        return None;
    }
    let mu = (1.0 / m).asin();
    // Cone angle grows with shock angle up to detachment: scan for the
    // bracket, then bisect on the attached (weak) branch.
    let n = 200;
    let mut prev: Option<(f64, f64)> = None;
    let mut bracket = None;
    for i in 1..=n {
        let beta = mu + (0.5 * std::f64::consts::PI - mu) * i as f64 / n as f64;
        let Some((thc, _)) = taylor_maccoll_from_shock(m, beta) else {
            continue;
        };
        if let Some((pb, pt)) = prev {
            if thc < pt {
                break; // past the maximum: detached for anything larger
            }
            if pt <= cone && cone <= thc {
                bracket = Some((pb, beta));
                break;
            }
        } else if thc >= cone {
            bracket = Some((mu + 1e-9, beta));
            break;
        }
        prev = Some((beta, thc));
    }
    let (mut lo, mut hi) = bracket?;
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        match taylor_maccoll_from_shock(m, mid) {
            Some((thc, _)) if thc < cone => lo = mid,
            _ => hi = mid,
        }
    }
    let beta = 0.5 * (lo + hi);
    let (_, mc) = taylor_maccoll_from_shock(m, beta)?;
    // Total pressure falls only across the shock; the conical flow behind
    // it is isentropic.
    let p0_loss = normal_shock_p0_ratio(m * beta.sin());
    Some((
        beta,
        EdgeRatios {
            mach: mc,
            pressure: p0_ratio(m) * p0_loss / p0_ratio(mc),
            temperature: t0_ratio(m) / t0_ratio(mc),
        },
    ))
}

/// [`taylor_maccoll`] for repeated use over a flight. A coarse table of
/// shock angle against cone angle, kept per 0.01 Mach, gives a starting
/// guess; a few secant steps on the exact Taylor–Maccoll solution at the
/// asked Mach then converge it. Same answer as [`taylor_maccoll`], much
/// faster, and repeated questions are remembered. Near shock detachment it falls back to the full
/// scan.
pub fn taylor_maccoll_cached(m: f64, cone: f64) -> Option<(f64, EdgeRatios)> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    type Memo = HashMap<(u64, u64), Option<(f64, EdgeRatios)>>;
    thread_local! {
        // Flights ask the same (Mach, cone) many times over.
        static MEMO: RefCell<Memo> = RefCell::new(HashMap::new());
    }
    let key = (m.to_bits(), cone.to_bits());
    if let Some(v) = MEMO.with(|c| c.borrow().get(&key).copied()) {
        return v;
    }
    let v = cone_solution_from_table(m, cone);
    MEMO.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 200_000 {
            c.clear();
        }
        c.insert(key, v);
    });
    v
}

fn cone_solution_from_table(m: f64, cone: f64) -> Option<(f64, EdgeRatios)> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    type Row = std::rc::Rc<Vec<(f64, f64)>>;
    thread_local! {
        static ROWS: RefCell<HashMap<i64, Row>> = RefCell::new(HashMap::new());
    }
    const DM: f64 = 0.01;
    if !(m > 1.0 && cone > 0.0 && m.is_finite() && cone.is_finite()) {
        return taylor_maccoll(m, cone);
    }
    let key = (m / DM).round() as i64;
    let row_for = |key: i64| -> Row {
        ROWS.with(|r| {
            if let Some(v) = r.borrow().get(&key) {
                return v.clone();
            }
            // Weak-branch table (shock angle, cone angle) up to detachment.
            let mr = (key as f64 * DM).max(1.0 + 1e-6);
            let mu = (1.0 / mr).asin();
            let n = 240;
            let mut t: Vec<(f64, f64)> = Vec::with_capacity(n);
            for i in 1..=n {
                let beta = mu + (0.5 * std::f64::consts::PI - mu) * i as f64 / n as f64;
                let Some((thc, _)) = taylor_maccoll_from_shock(mr, beta) else {
                    continue;
                };
                if t.last().is_some_and(|p| thc < p.1) {
                    break;
                }
                t.push((beta, thc));
            }
            let v = std::rc::Rc::new(t);
            r.borrow_mut().insert(key, v.clone());
            v
        })
    };
    let row = row_for(key);
    // Detached for sure: steeper than the largest attached cone one row up
    // in Mach (detachment angle grows with Mach), with a small margin for
    // the table's sampling of that maximum.
    if let Some(top) = row_for(key + 1).last() {
        if cone > top.1 * 1.002 + 1e-4 {
            return None;
        }
    }
    // Starting guess: interpolate the row; stay clear of detachment.
    let k = row.iter().position(|p| p.1 >= cone);
    let guess = match k {
        Some(k) if k + 2 < row.len() => {
            let a = if k == 0 {
                ((1.0 / (key as f64 * DM).max(1.0 + 1e-6)).asin(), 0.0)
            } else {
                row[k - 1]
            };
            let b = row[k];
            a.0 + (b.0 - a.0) * (cone - a.1) / (b.1 - a.1)
        }
        _ => return taylor_maccoll(m, cone),
    };
    let g = |beta: f64| taylor_maccoll_from_shock(m, beta).map(|(thc, mc)| (thc - cone, mc));
    let guess = guess.max((1.0 / m).asin() + 2e-4);
    let (mut b0, mut b1) = (guess, guess + 1e-4);
    let Some((mut g0, _)) = g(b0) else {
        return taylor_maccoll(m, cone);
    };
    let mut done = None;
    for _ in 0..12 {
        let Some((g1, mc1)) = g(b1) else { break };
        if g1.abs() < 1e-11 || (b1 - b0).abs() < 1e-12 {
            done = Some((b1, mc1));
            break;
        }
        let next = b1 - g1 * (b1 - b0) / (g1 - g0);
        if !next.is_finite() {
            break;
        }
        (b0, g0, b1) = (b1, g1, next);
    }
    let Some((beta, mc)) = done else {
        return taylor_maccoll(m, cone);
    };
    let p0_loss = normal_shock_p0_ratio(m * beta.sin());
    Some((
        beta,
        EdgeRatios {
            mach: mc,
            pressure: p0_ratio(m) * p0_loss / p0_ratio(mc),
            temperature: t0_ratio(m) / t0_ratio(mc),
        },
    ))
}

/// Isentropic Prandtl–Meyer expansion of a supersonic state through
/// `turn` radians.
pub fn expand(state: EdgeRatios, turn: f64) -> EdgeRatios {
    if state.mach <= 1.0 || turn <= 0.0 {
        return state;
    }
    let m2 = prandtl_meyer_inverse(prandtl_meyer(state.mach) + turn);
    EdgeRatios {
        mach: m2,
        pressure: state.pressure * p0_ratio(state.mach) / p0_ratio(m2),
        temperature: state.temperature * t0_ratio(state.mach) / t0_ratio(m2),
    }
}

/// Edge conditions on a surface inclined at `angle` to the free stream
/// (positive faces the flow), by the tangent-cone method.
pub fn tangent_cone(m: f64, angle: f64) -> EdgeRatios {
    if m <= 1.0 || angle.abs() < 1e-6 {
        return EdgeRatios::free_stream(m);
    }
    if angle < 0.0 {
        return expand(EdgeRatios::free_stream(m), -angle);
    }
    if let Some((_, e)) = taylor_maccoll_cached(m, angle) {
        return e;
    }
    // Detached shock: modified Newtonian pressure behind a normal shock.
    let p02 = p0_ratio(m) * normal_shock_p0_ratio(m);
    let p = 1.0 + (p02 - 1.0) * angle.sin().powi(2);
    let me = mach_from_p0_ratio(p02 / p);
    EdgeRatios {
        mach: me,
        pressure: p,
        temperature: t0_ratio(m) / t0_ratio(me),
    }
}

/// Edge conditions on a flat surface (a fin face) inclined at `angle` to the
/// flow, by the tangent-wedge method: the exact attached oblique shock (weak
/// solution), Prandtl–Meyer expansion for a negative angle, and modified
/// Newtonian pressure behind a normal shock once the shock detaches.
pub fn tangent_wedge(m: f64, angle: f64) -> EdgeRatios {
    if m <= 1.0 || angle.abs() < 1e-6 {
        return EdgeRatios::free_stream(m);
    }
    if angle < 0.0 {
        return expand(EdgeRatios::free_stream(m), -angle);
    }
    // Deflection rises from 0 at the Mach angle to its maximum, then falls:
    // find the maximum, then the weak shock below it by bisection.
    let mu = (1.0 / m).asin();
    let pi2 = std::f64::consts::FRAC_PI_2;
    let (mut a, mut b) = (mu, pi2);
    for _ in 0..100 {
        let (c1, c2) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
        if oblique_deflection(m, c1) < oblique_deflection(m, c2) {
            a = c1;
        } else {
            b = c2;
        }
    }
    let beta_max = 0.5 * (a + b);
    if angle >= oblique_deflection(m, beta_max) {
        let p02 = p0_ratio(m) * normal_shock_p0_ratio(m);
        let p = 1.0 + (p02 - 1.0) * angle.sin().powi(2);
        let me = mach_from_p0_ratio(p02 / p);
        return EdgeRatios {
            mach: me,
            pressure: p,
            temperature: t0_ratio(m) / t0_ratio(me),
        };
    }
    let (mut lo, mut hi) = (mu, beta_max);
    for _ in 0..100 {
        let mid = 0.5 * (lo + hi);
        if oblique_deflection(m, mid) < angle {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let beta = 0.5 * (lo + hi);
    let mn2 = (m * beta.sin()).powi(2);
    let pressure = 1.0 + 2.0 * G / (G + 1.0) * (mn2 - 1.0);
    let rho = (G + 1.0) * mn2 / ((G - 1.0) * mn2 + 2.0);
    let temperature = pressure / rho;
    let mn_behind2 = (mn2 + 2.0 / (G - 1.0)) / (2.0 * G / (G - 1.0) * mn2 - 1.0);
    EdgeRatios {
        mach: mn_behind2.sqrt() / (beta - angle).sin(),
        pressure,
        temperature,
    }
}

/// `then` applied to the flow already in state `first` (both as ratios to
/// their own upstream state), as ratios to the original free stream.
pub fn compound(first: EdgeRatios, then: EdgeRatios) -> EdgeRatios {
    EdgeRatios {
        mach: then.mach,
        pressure: first.pressure * then.pressure,
        temperature: first.temperature * then.temperature,
    }
}

/// Body flow well behind a nose whose surface meets the free stream at
/// `nose_angle`: back at free-stream static pressure, but with the total
/// pressure the nose shock took away (so slightly slower and hotter).
pub fn behind_nose(m: f64, nose_angle: f64) -> EdgeRatios {
    if m <= 1.0 || nose_angle <= 0.0 {
        return EdgeRatios::free_stream(m);
    }
    let loss = match taylor_maccoll_cached(m, nose_angle) {
        Some((beta, _)) => normal_shock_p0_ratio(m * beta.sin()),
        None => normal_shock_p0_ratio(m),
    };
    let me = mach_from_p0_ratio(p0_ratio(m) * loss);
    EdgeRatios {
        mach: me,
        pressure: 1.0,
        temperature: t0_ratio(m) / t0_ratio(me),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cone_solution_converges_with_step() {
        // The working step against a much finer one.
        for i in 0..200 {
            let m = 1.02 + (i as f64 * 0.137) % 3.0;
            let mu = (1.0 / m).asin();
            let beta = mu + (0.5 * std::f64::consts::PI - mu) * ((i as f64 * 0.61) % 0.9 + 0.02);
            if let (Some(a), Some(b)) = (
                taylor_maccoll_steps(m, beta, 40_000.0),
                taylor_maccoll_from_shock(m, beta),
            ) {
                assert!(
                    (a.0 - b.0).abs() < 1e-6,
                    "M{m} β{beta}: cone {} vs {}",
                    a.0,
                    b.0
                );
                assert!(((a.1 - b.1) / a.1).abs() < 1e-6);
            }
        }
    }

    fn deg(d: f64) -> f64 {
        d.to_radians()
    }

    #[test]
    fn prandtl_meyer_known_values() {
        // ν(2) = 26.38°, ν(3) = 49.76° (NACA 1135 tables).
        assert!((prandtl_meyer(2.0).to_degrees() - 26.38).abs() < 0.01);
        assert!((prandtl_meyer(3.0).to_degrees() - 49.76).abs() < 0.01);
        assert!((prandtl_meyer_inverse(prandtl_meyer(2.5)) - 2.5).abs() < 1e-9);
    }

    #[test]
    fn normal_shock_total_pressure() {
        // p02/p01 at M = 2 is 0.7209 (NACA 1135).
        assert!((normal_shock_p0_ratio(2.0) - 0.7209).abs() < 1e-4);
    }

    #[test]
    fn weak_cone_tends_to_mach_wave() {
        let (beta, e) = taylor_maccoll(2.0, deg(0.5)).unwrap();
        assert!((beta - (0.5f64).asin()).abs() < deg(0.5));
        assert!((e.pressure - 1.0).abs() < 0.01);
    }

    #[test]
    fn cone_is_weaker_than_wedge() {
        // A cone compresses less than a wedge of the same angle.
        let (beta, e) = taylor_maccoll(2.0, deg(10.0)).unwrap();
        assert!(
            beta < deg(39.3) && beta > deg(30.0),
            "{}",
            beta.to_degrees()
        );
        assert!(e.pressure > 1.0 && e.pressure < 1.7 && e.mach < 2.0 && e.mach > 1.6);
    }

    #[test]
    fn detached_above_maximum_cone_angle() {
        // Maximum attached cone angle at M = 1.5 is about 26°.
        assert!(taylor_maccoll(1.5, deg(20.0)).is_some());
        assert!(taylor_maccoll(1.5, deg(35.0)).is_none());
        let e = tangent_cone(1.5, deg(35.0));
        assert!(e.mach < 1.5 && e.pressure > 1.0);
    }

    #[test]
    fn body_flow_keeps_total_temperature() {
        let e = behind_nose(2.5, deg(12.0));
        let t0 = e.temperature * t0_ratio(e.mach);
        assert!((t0 - t0_ratio(2.5)).abs() < 1e-9);
        // Total pressure lost in the nose shock leaves the body slightly slower.
        assert!(e.mach < 2.5 && e.mach > 2.3 && e.pressure == 1.0);
        // Expansion is isentropic and keeps total temperature too.
        let x = expand(EdgeRatios::free_stream(2.0), deg(10.0));
        assert!((x.temperature * t0_ratio(x.mach) - t0_ratio(2.0)).abs() < 1e-9);
        assert!((prandtl_meyer(x.mach) - prandtl_meyer(2.0) - deg(10.0)).abs() < 1e-9);
    }

    #[test]
    fn wedge_matches_oblique_shock_tables() {
        // NACA 1135 chart: M = 2, 10° wedge: β = 39.31°, p2/p1 = 1.7066,
        // M2 = 1.6405, ρ2/ρ1 = 1.4584, so T2/T1 = 1.1702.
        let e = tangent_wedge(2.0, deg(10.0));
        assert!((e.pressure - 1.7066).abs() < 2e-3, "{}", e.pressure);
        assert!((e.mach - 1.6405).abs() < 2e-3, "{}", e.mach);
        assert!((e.temperature - 1.1702).abs() < 2e-3, "{}", e.temperature);
        // A wedge compresses more than a cone of the same angle.
        assert!(e.pressure > tangent_cone(2.0, deg(10.0)).pressure);
        // Past the maximum deflection (about 22.97° at M = 2) the shock detaches.
        let d = tangent_wedge(2.0, deg(30.0));
        assert!(d.mach < 2.0 && d.pressure > e.pressure);
        // Total temperature is kept through the shock.
        assert!((e.temperature * t0_ratio(e.mach) - t0_ratio(2.0)).abs() < 1e-6);
    }

    #[test]
    fn cone_matches_nasa_validation_case() {
        // NPARC Alliance validation archive, 10° cone at M = 2.35
        // (grc.nasa.gov/www/wind/valid/cone10): cone-surface Mach 2.1469.
        // (Its table's shock angle, 27.18°, and surface p and T do not
        // match its own surface Mach for adiabatic flow; an independent
        // integration agrees with this one, 26.74°.)
        let (beta, e) = taylor_maccoll(2.35, deg(10.0)).unwrap();
        assert!((e.mach - 2.1469).abs() < 5e-4, "{}", e.mach);
        assert!((beta.to_degrees() - 26.74).abs() < 0.01);
        // Isentropic behind the shock: p follows from the surface Mach.
        let loss = normal_shock_p0_ratio(2.35 * beta.sin());
        assert!((e.pressure - p0_ratio(2.35) * loss / p0_ratio(e.mach)).abs() < 1e-12);
    }

    #[test]
    fn cached_cone_solution_matches_the_exact_one() {
        let mut worst: f64 = 0.0;
        for k in 0..400 {
            let m = 1.05 + 2.5 * (k as f64 * 0.618_033_988_7).fract();
            let cone = deg(2.0 + 30.0 * (k as f64 * 0.414_213_562_3).fract());
            match (taylor_maccoll(m, cone), taylor_maccoll_cached(m, cone)) {
                (Some((b1, e1)), Some((b2, e2))) => {
                    worst = worst
                        .max((e1.pressure - e2.pressure).abs() / e1.pressure)
                        .max((e1.temperature - e2.temperature).abs() / e1.temperature)
                        .max((e1.mach - e2.mach).abs() / e1.mach)
                        .max((b1 - b2).abs() / b1);
                }
                (None, None) => {}
                (a, b) => panic!("M {m} cone {cone}: {a:?} vs {b:?}"),
            }
        }
        assert!(worst < 1e-4, "worst relative difference {worst}");
    }
}
