//! Body-freedom flutter: the fins bend while the whole rocket pitches and
//! heaves, at a frequency well below the fin's own bending frequency.
//!
//! Classic bending–torsion flutter theory clamps the fin to a wall and
//! misses this. Three NACA rocket models lost wings to it in 1948–1950 at
//! speeds the clamped theory calls safe (RM L8I30, RM L50I29; see
//! validation/flutter_flights).
//!
//! The model is the one of Cunningham and Lundstrom, NACA RM L50I29: four
//! degrees of freedom (fin bending, fin twist, rocket pitch, rocket heave),
//! uniform-cantilever mode shapes, and Theodorsen's strip theory, solved by
//! the k (V–g) method. It is extended to tapered fins, to any number of
//! fins, and by two factors on the air loads: Helmbold's for the finite
//! span and Prandtl–Glauert's for compressibility.

use crate::flutter::{theodorsen, C64};
use crate::structures::FinSection;
use std::f64::consts::PI;

/// One fin, as strips from root to tip.
#[derive(Debug, Clone, PartialEq)]
pub struct Strip {
    /// Share of the span, 0 at the root to 1 at the tip, at mid-strip.
    pub eta: f64,
    /// Width along the span, m.
    pub width: f64,
    pub semichord: f64,
    /// Mid-chord, m aft of the root's mid-chord.
    pub aft: f64,
    /// Mass per unit span, kg/m.
    pub mass: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Fin {
    pub strips: Vec<Strip>,
    /// Elastic axis and centre of mass, semichords aft of mid-chord.
    pub a: f64,
    pub cg: f64,
    /// Squared radius of gyration about the elastic axis, semichords².
    pub r2: f64,
    /// Uncoupled first bending and first torsion frequencies, Hz.
    pub bending_hz: f64,
    pub torsion_hz: f64,
}

/// The rocket the fins are on, at one moment of the flight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    pub mass: f64,
    /// Pitch inertia about the centre of gravity, kg·m².
    pub inertia: f64,
    /// Mid-chord of the fin root, m aft of the centre of gravity.
    pub fin_aft: f64,
    /// Number of fins, evenly spaced.
    pub fins: f64,
}

/// First bending shape of a uniform cantilever, 1 at the tip.
fn bend(eta: f64) -> f64 {
    const BL: f64 = 1.875_104_068_711_961;
    const S: f64 = 0.734_095_513_758_922;
    let x = BL * eta;
    0.5 * (x.cosh() - x.cos() - S * (x.sinh() - x.sin()))
}

fn twist(eta: f64) -> f64 {
    (0.5 * PI * eta).sin()
}

fn r(x: f64) -> C64 {
    C64 { re: x, im: 0.0 }
}

/// Damping needed and frequency, rad/s, of the two flutter branches.
type Branches = [Option<(f64, f64)>; 2];

impl Fin {
    /// A trapezoid fin of solid section, with frequencies from Rayleigh's
    /// method on a beam along the mid-chord line. A streamlined section is
    /// taken as a parabolic arc.
    #[allow(clippy::too_many_arguments)]
    pub fn solid(
        root: f64,
        tip: f64,
        sweep: f64,
        span: f64,
        thickness: f64,
        section: FinSection,
        e: f64,
        g: f64,
        density: f64,
    ) -> Fin {
        // Section area / ct, bending and torsion constants / ct³, and
        // radius of gyration² / b² about mid-chord.
        let (area, bending, torsion, gyration) = match section {
            FinSection::Airfoil => (2.0 / 3.0, 4.0 / 105.0, 16.0 / 105.0, 1.0 / 5.0),
            FinSection::Plate => (1.0, 1.0 / 12.0, 1.0 / 3.0, 1.0 / 3.0),
        };
        let n = 24;
        let mid_sweep = sweep + 0.5 * (tip - root);
        let strips: Vec<Strip> = (0..n)
            .map(|i| {
                let eta = (i as f64 + 0.5) / n as f64;
                let c = root + (tip - root) * eta;
                Strip {
                    eta,
                    width: span / n as f64,
                    semichord: 0.5 * c,
                    aft: mid_sweep * eta,
                    mass: density * area * c * thickness,
                }
            })
            .collect();
        let length = span.hypot(mid_sweep);
        let (mut kh, mut mh, mut kt, mut mt) = (0.0, 0.0, 0.0, 0.0);
        let d = 1e-3;
        for s in &strips {
            let c = 2.0 * s.semichord;
            let ct3 = c * thickness.powi(3);
            let curvature =
                (bend(s.eta + d) - 2.0 * bend(s.eta) + bend(s.eta - d)) / (d * d) / length.powi(2);
            let rate = 0.5 * PI * (0.5 * PI * s.eta).cos() / length;
            kh += e * bending * ct3 * curvature * curvature;
            mh += s.mass * bend(s.eta).powi(2);
            kt += g * torsion * ct3 * rate * rate;
            mt += s.mass * gyration * s.semichord.powi(2) * twist(s.eta).powi(2);
        }
        Fin {
            strips,
            a: 0.0,
            cg: 0.0,
            r2: gyration,
            bending_hz: (kh / mh).sqrt() / (2.0 * PI),
            torsion_hz: (kt / mt).sqrt() / (2.0 * PI),
        }
    }

    /// Lift of the finite fin over that of an endless one (Helmbold), for
    /// the fin and its reflection in the body.
    pub fn span_factor(&self) -> f64 {
        let span: f64 = self.strips.iter().map(|s| s.width).sum();
        let area: f64 = self
            .strips
            .iter()
            .map(|s| 2.0 * s.semichord * s.width)
            .sum();
        let ar = 2.0 * span * span / area;
        ar / (2.0 + (ar * ar + 4.0).sqrt())
    }

    /// The two (1 + i g)/ω² roots at frequency-to-speed ratio `nu` = ω/V,
    /// 1/m. `lift` scales the air loads that come with circulation.
    fn roots(&self, body: &Body, rho: f64, nu: f64, lift: f64) -> [C64; 2] {
        let zero = r(0.0);
        // Rows and columns: bending, twist, pitch, heave.
        let mut m = [[zero; 4]; 4];
        let (mut kh, mut kt) = (0.0, 0.0);
        // Evenly spaced fins act in any pitch plane like half as many
        // square to it.
        let n = 0.5 * body.fins;
        let i = C64 { re: 0.0, im: 1.0 };
        for s in &self.strips {
            let b = s.semichord;
            let k = nu * b;
            let cc = lift * theodorsen(k);
            let a = self.a;
            // Theodorsen's lift and moment about the elastic axis per unit
            // πρω²: force = b²·h + …, moment = … (h down, α nose up).
            let hh = r(1.0) - (2.0 / k) * (i * cc);
            let ha =
                r(-a) - (1.0 / k) * i - (2.0 / (k * k)) * cc - ((1.0 - 2.0 * a) / k) * (i * cc);
            let ah = r(-a) + ((2.0 * a + 1.0) / k) * (i * cc);
            let aa = r(0.125 + a * a) - ((0.5 - a) / k) * i
                + ((2.0 * a + 1.0) / (k * k)) * cc
                + ((2.0 * a + 1.0) * (0.5 - a) / k) * (i * cc);
            let air = PI * rho * b * b;
            let xa = self.cg - a;
            let (f, p) = (bend(s.eta), twist(s.eta));
            // Elastic axis aft of the rocket's centre of gravity.
            let x = body.fin_aft + s.aft + a * b;
            // Motion of the strip: h = Σ dh·q, α = Σ da·q.
            let dh = [f, 0.0, x, 1.0];
            let da = [0.0, p, 1.0, 0.0];
            let w = n * s.width;
            for (row, line) in m.iter_mut().enumerate() {
                for (col, cell) in line.iter_mut().enumerate() {
                    let force = (air * dh[col]) * hh + (air * b * da[col]) * ha;
                    let moment = (air * b * dh[col]) * ah + (air * b * b * da[col]) * aa;
                    *cell = *cell + (w * dh[row]) * force + (w * da[row]) * moment;
                    // The fin's own inertia; the rocket's pitch and heave
                    // terms below already include the fins.
                    if row < 2 || col < 2 {
                        *cell = *cell
                            + r(w
                                * s.mass
                                * (dh[row] * dh[col]
                                    + b * xa * (dh[row] * da[col] + da[row] * dh[col])
                                    + b * b * self.r2 * da[row] * da[col]));
                    }
                }
            }
            kh += w * s.mass * f * f;
            kt += w * s.mass * b * b * self.r2 * p * p;
        }
        m[2][2] = m[2][2] + r(body.inertia);
        m[3][3] = m[3][3] + r(body.mass);
        kh *= (2.0 * PI * self.bending_hz).powi(2);
        kt *= (2.0 * PI * self.torsion_hz).powi(2);
        // Pitch and heave have no spring: condense them out.
        for p in [3usize, 2] {
            let pivot = m[p][p];
            let old = m;
            for (row, line) in m.iter_mut().enumerate().take(p) {
                for (col, cell) in line.iter_mut().enumerate().take(p) {
                    *cell = old[row][col] - old[row][p] * old[p][col] / pivot;
                }
            }
        }
        let (a, d) = ((1.0 / kh) * m[0][0], (1.0 / kt) * m[1][1]);
        let bc = (1.0 / (kh * kt)) * (m[0][1] * m[1][0]);
        let half = 0.5 * (a + d);
        let disc = (half * half - (a * d - bc)).sqrt();
        [half + disc, half - disc]
    }

    /// Lowest flutter speed with the rocket free to pitch and heave, m/s,
    /// and its frequency, Hz. `lift` scales the circulation loads (1 for
    /// Theodorsen's endless wing in incompressible flow).
    pub fn flutter(&self, body: &Body, rho: f64, lift: f64) -> Option<(f64, f64)> {
        let b = self.strips.iter().map(|s| s.semichord).fold(0.0, f64::max);
        let point = |nu: f64| -> Branches {
            self.roots(body, rho, nu, lift).map(|x| {
                (x.re > 0.0).then(|| {
                    let w = 1.0 / x.re.sqrt();
                    (x.im / x.re, w)
                })
            })
        };
        let n = 1500;
        let mut best: Option<(f64, f64)> = None;
        let mut prev: Option<(Branches, f64)> = None;
        for i in 0..=n {
            // Reduced frequency from 5 down to 0.001.
            let nu = 10f64.powf(0.7 - 3.7 * i as f64 / n as f64) / b;
            let mut now = point(nu);
            if let Some((was, nu0)) = prev {
                if let (Some(p), Some(x), Some(y)) = (was[0], now[0], now[1]) {
                    if (y.1 - p.1).abs() < (x.1 - p.1).abs() {
                        now.swap(0, 1);
                    }
                }
                for j in 0..2 {
                    if let (Some(p), Some(q)) = (was[j], now[j]) {
                        if p.0 < 0.0 && q.0 >= 0.0 {
                            let t = p.0 / (p.0 - q.0);
                            let w = p.1 + t * (q.1 - p.1);
                            let v = w / (nu0 + t * (nu - nu0));
                            if best.is_none_or(|(u, _)| v < u) {
                                best = Some((v, w / (2.0 * PI)));
                            }
                        }
                    }
                }
            }
            prev = Some((now, nu));
        }
        best
    }

    /// The same with the finite-span and compressibility factors, for air
    /// at this density and speed of sound. The compressibility factor stops
    /// growing at Mach 0.9.
    pub fn flutter_in_flight(&self, body: &Body, rho: f64, sound: f64) -> Option<(f64, f64)> {
        let span = self.span_factor();
        let mut best = self.flutter(body, rho, span)?;
        for _ in 0..3 {
            let mach = (best.0 / sound).min(0.9);
            best = self.flutter(body, rho, span / (1.0 - mach * mach).sqrt())?;
        }
        Some(best)
    }
}
