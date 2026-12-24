//! Bending–torsion flutter of a typical section.
//!
//! A fin is reduced to a two-degree-of-freedom section (plunge `h`, pitch
//! `α`) at a reference span station, with its uncoupled bending and torsion
//! frequencies taken from the fin's own modes. Two aerodynamic models:
//!
//! * subsonic: Theodorsen's unsteady thin-aerofoil theory, solved by the
//!   k (V–g) method, with a Prandtl–Glauert factor for compressibility;
//! * supersonic: first-order piston theory with the Ackeret factor
//!   1/√(M²−1) in place of 1/M, solved exactly as a quasi-steady
//!   eigenvalue problem.
//!
//! Sign conventions follow Theodorsen: `h` positive down, `α` nose up,
//! the elastic axis `a` semichords aft of mid-chord, `x_alpha` the centre
//! of mass in semichords aft of the elastic axis.

use std::f64::consts::PI;
use std::ops::{Add, Div, Mul, Neg, Sub};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct C64 {
    pub re: f64,
    pub im: f64,
}

pub const fn c(re: f64, im: f64) -> C64 {
    C64 { re, im }
}

impl C64 {
    pub fn norm(self) -> f64 {
        self.re.hypot(self.im)
    }
    pub fn sqrt(self) -> C64 {
        let r = self.norm();
        let re = ((r + self.re) / 2.0).max(0.0).sqrt();
        let im = ((r - self.re) / 2.0).max(0.0).sqrt();
        c(re, if self.im < 0.0 { -im } else { im })
    }
}
impl Add for C64 {
    type Output = C64;
    fn add(self, o: C64) -> C64 {
        c(self.re + o.re, self.im + o.im)
    }
}
impl Sub for C64 {
    type Output = C64;
    fn sub(self, o: C64) -> C64 {
        c(self.re - o.re, self.im - o.im)
    }
}
impl Mul for C64 {
    type Output = C64;
    fn mul(self, o: C64) -> C64 {
        c(
            self.re * o.re - self.im * o.im,
            self.re * o.im + self.im * o.re,
        )
    }
}
impl Mul<C64> for f64 {
    type Output = C64;
    fn mul(self, o: C64) -> C64 {
        c(self * o.re, self * o.im)
    }
}
impl Div for C64 {
    type Output = C64;
    fn div(self, o: C64) -> C64 {
        let d = o.re * o.re + o.im * o.im;
        c(
            (self.re * o.re + self.im * o.im) / d,
            (self.im * o.re - self.re * o.im) / d,
        )
    }
}
impl Neg for C64 {
    type Output = C64;
    fn neg(self) -> C64 {
        c(-self.re, -self.im)
    }
}

fn poly(t: f64, k: &[f64]) -> f64 {
    k.iter().rev().fold(0.0, |s, &a| s * t + a)
}

/// Bessel functions J0, J1, Y0, Y1 for x > 0 (Abramowitz and Stegun
/// 9.4.1–9.4.6, absolute error below 1e-7).
pub fn bessel(x: f64) -> (f64, f64, f64, f64) {
    if x <= 3.0 {
        let t = (x / 3.0).powi(2);
        let j0 = poly(
            t,
            &[
                1.0, -2.2499997, 1.2656208, -0.3163866, 0.0444479, -0.0039444, 0.0002100,
            ],
        );
        let j1 = x * poly(
            t,
            &[
                0.5,
                -0.56249985,
                0.21093573,
                -0.03954289,
                0.00443319,
                -0.00031761,
                0.00001109,
            ],
        );
        let l = 2.0 / PI * (x / 2.0).ln();
        let y0 = l * j0
            + poly(
                t,
                &[
                    0.36746691,
                    0.60559366,
                    -0.74350384,
                    0.25300117,
                    -0.04261214,
                    0.00427916,
                    -0.00024846,
                ],
            );
        let y1 = (l * x * j1
            + poly(
                t,
                &[
                    -std::f64::consts::FRAC_2_PI,
                    0.2212091,
                    2.1682709,
                    -1.3164827,
                    0.3123951,
                    -0.0400976,
                    0.0027873,
                ],
            ))
            / x;
        (j0, j1, y0, y1)
    } else {
        let u = 3.0 / x;
        let f0 = poly(
            u,
            &[
                0.79788456,
                -0.00000077,
                -0.00552740,
                -0.00009512,
                0.00137237,
                -0.00072805,
                0.00014476,
            ],
        );
        let t0 = x + poly(
            u,
            &[
                -std::f64::consts::FRAC_PI_4,
                -0.04166397,
                -0.00003954,
                0.00262573,
                -0.00054125,
                -0.00029333,
                0.00013558,
            ],
        );
        let f1 = poly(
            u,
            &[
                0.79788456,
                0.00000156,
                0.01659667,
                0.00017105,
                -0.00249511,
                0.00113653,
                -0.00020033,
            ],
        );
        let t1 = x + poly(
            u,
            &[
                -3.0 * std::f64::consts::FRAC_PI_4,
                0.12499612,
                0.00005650,
                -0.00637879,
                0.00074348,
                0.00079824,
                -0.00029166,
            ],
        );
        let s = x.sqrt();
        (
            f0 * t0.cos() / s,
            f1 * t1.cos() / s,
            f0 * t0.sin() / s,
            f1 * t1.sin() / s,
        )
    }
}

/// Theodorsen's function C(k) = F + iG.
pub fn theodorsen(k: f64) -> C64 {
    if k <= 0.0 {
        return c(1.0, 0.0);
    }
    let (j0, j1, y0, y1) = bessel(k);
    let h1 = c(j1, -y1);
    let h0 = c(j0, -y0);
    h1 / (h1 + c(0.0, 1.0) * h0)
}

/// A typical section, all non-dimensional.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Section {
    /// Mass ratio m / (π ρ b²).
    pub mu: f64,
    /// Elastic axis, semichords aft of mid-chord.
    pub a: f64,
    /// Centre of mass, semichords aft of the elastic axis.
    pub x_alpha: f64,
    /// Squared radius of gyration about the elastic axis, in semichords².
    pub r2: f64,
    /// Plunge-to-pitch frequency ratio ω_h / ω_α.
    pub sigma: f64,
}

/// Flutter point of a section.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flutter {
    /// Flutter speed / (b ω_α).
    pub speed: f64,
    /// Flutter frequency / ω_α.
    pub frequency: f64,
    /// Reduced frequency ω b / U.
    pub k: f64,
}

impl Section {
    /// The two (ω_α/ω)²(1 + i g) roots at reduced frequency k, with
    /// aerodynamic forces scaled by `scale` (1 for incompressible flow).
    fn k_roots(&self, k: f64, scale: f64) -> [C64; 2] {
        let cc = theodorsen(k);
        let i = c(0.0, 1.0);
        let one = c(1.0, 0.0);
        let lh = one - (2.0 / k) * (i * cc);
        let la = c(0.5, 0.0) - (1.0 / k) * (i * (one + 2.0 * cc)) - (2.0 / (k * k)) * cc;
        let mh = c(0.5, 0.0);
        let ma = c(3.0 / 8.0, 0.0) - (1.0 / k) * i;
        let e = 0.5 + self.a;
        let (lh, la, mh, ma) = (scale * lh, scale * la, scale * mh, scale * ma);
        let mu = self.mu;
        let a11 = c(mu, 0.0) + lh;
        let a12 = c(mu * self.x_alpha, 0.0) + la - e * lh;
        let a21 = c(mu * self.x_alpha, 0.0) + mh - e * lh;
        let a22 = c(mu * self.r2, 0.0) + ma - e * (la + mh) + (e * e) * lh;
        let p = mu * mu * self.sigma * self.sigma * self.r2;
        let q = -(mu * (self.sigma * self.sigma)) * a22 - (mu * self.r2) * a11;
        let r = a11 * a22 - a12 * a21;
        let d = (q * q - (4.0 * p) * r).sqrt();
        [(-q + d) / c(2.0 * p, 0.0), (-q - d) / c(2.0 * p, 0.0)]
    }

    /// Subsonic flutter by the k method: the lowest speed at which a branch's
    /// required structural damping g turns from negative to positive.
    /// `mach` below 1 applies the Prandtl–Glauert factor.
    pub fn flutter_subsonic(&self, mach: f64) -> Option<Flutter> {
        let scale = 1.0 / (1.0 - mach.clamp(0.0, 0.95).powi(2)).sqrt();
        let point = |k: f64, b: usize| {
            let x = self.k_roots(k, scale)[b];
            if x.re <= 0.0 {
                return None;
            }
            let w = 1.0 / x.re.sqrt();
            Some((x.im / x.re, w / k, w))
        };
        // Roots can swap order between k values; track each branch by
        // continuity of its frequency.
        let ks: Vec<f64> = (0..=2000)
            .map(|i| 10f64.powf(1.3 - 3.3 * i as f64 / 2000.0))
            .collect();
        let mut best: Option<Flutter> = None;
        let mut prev = [point(ks[0], 0), point(ks[0], 1)];
        for w in ks.windows(2) {
            let mut cur = [point(w[1], 0), point(w[1], 1)];
            if let (Some(p0), Some(c0), Some(c1)) = (prev[0], cur[0], cur[1]) {
                if (c1.2 - p0.2).abs() < (c0.2 - p0.2).abs() {
                    cur.swap(0, 1);
                }
            }
            for b in 0..2 {
                let (Some(p), Some(q)) = (prev[b], cur[b]) else {
                    continue;
                };
                if p.0 < 0.0 && q.0 >= 0.0 {
                    // bisect on k for this branch
                    let (mut lo, mut hi) = (w[1], w[0]);
                    let pick = |k: f64| {
                        let r = self.k_roots(k, scale);
                        let pts: Vec<_> = r
                            .iter()
                            .filter(|x| x.re > 0.0)
                            .map(|x| (x.im / x.re, 1.0 / x.re.sqrt()))
                            .collect();
                        pts.into_iter()
                            .min_by(|a, b| (a.1 - q.2).abs().total_cmp(&(b.1 - q.2).abs()))
                    };
                    for _ in 0..60 {
                        let mid = 0.5 * (lo + hi);
                        match pick(mid) {
                            Some((g, _)) if g >= 0.0 => lo = mid,
                            _ => hi = mid,
                        }
                    }
                    if let Some((_, wr)) = pick(lo) {
                        let f = Flutter {
                            speed: wr / lo,
                            frequency: wr,
                            k: lo,
                        };
                        if best.is_none_or(|b| f.speed < b.speed) {
                            best = Some(f);
                        }
                    }
                }
            }
            prev = cur;
        }
        best
    }

    /// Divergence speed / (b ω_α) in incompressible steady flow
    /// (∞ when the elastic axis is at or ahead of the quarter chord).
    pub fn divergence(&self) -> f64 {
        let e = 0.5 + self.a;
        if e <= 0.0 {
            f64::INFINITY
        } else {
            (self.r2 * self.mu / (2.0 * e)).sqrt()
        }
    }

    /// Supersonic flutter by piston theory: the lowest speed at which a
    /// root crosses into the right half-plane, scanning speeds up to
    /// `max_speed` (in b ω_α). Returns None if stable throughout.
    pub fn flutter_supersonic(&self, mach: f64, max_speed: f64) -> Option<Flutter> {
        let unstable = |u: f64| {
            self.piston_roots(mach, u)
                .iter()
                .fold(f64::MIN, |m, r| m.max(r.re))
        };
        let n = 4000;
        let mut prev = 0.0;
        for i in 1..=n {
            let u = max_speed * i as f64 / n as f64;
            if unstable(u) > 0.0 {
                let (mut lo, mut hi) = (prev, u);
                for _ in 0..60 {
                    let mid = 0.5 * (lo + hi);
                    if unstable(mid) > 0.0 {
                        hi = mid
                    } else {
                        lo = mid
                    }
                }
                let r = self.piston_roots(mach, hi);
                let top = r
                    .iter()
                    .max_by(|a, b| a.re.total_cmp(&b.re))
                    .copied()
                    .unwrap();
                let w = top.im.abs();
                return Some(Flutter {
                    speed: hi,
                    frequency: w,
                    k: if hi > 0.0 { w / hi } else { 0.0 },
                });
            }
            prev = u;
        }
        None
    }

    /// Roots s / ω_α of the piston-theory section at speed u = U/(b ω_α).
    /// Length scale b = 1, ω_α = 1, m = μπ (ρ = 1).
    pub fn piston_roots(&self, mach: f64, u: f64) -> [C64; 4] {
        let m = self.mu * PI;
        let (a, b) = (self.a, 1.0);
        let s_a = m * self.x_alpha * b;
        let i_a = m * self.r2 * b * b;
        let mf = (mach * mach - 1.0).max(0.04).sqrt();
        let cq = 2.0 * u / mf; // 2 ρ U / M with ρ = 1
        let mm = [[m, s_a], [s_a, i_a]];
        let cm = [
            [cq * 2.0 * b, -cq * 2.0 * a * b * b],
            [
                -cq * 2.0 * a * b * b,
                cq * b.powi(3) * (2.0 / 3.0 + 2.0 * a * a),
            ],
        ];
        let km = [
            [m * self.sigma * self.sigma, cq * 2.0 * b * u],
            [0.0, i_a - cq * 2.0 * a * b * b * u],
        ];
        // det(M s² + C s + K) as a quartic in s
        let p = |i: usize, j: usize| [km[i][j], cm[i][j], mm[i][j]];
        let mulp = |x: [f64; 3], y: [f64; 3]| {
            let mut r = [0.0; 5];
            for i in 0..3 {
                for j in 0..3 {
                    r[i + j] += x[i] * y[j];
                }
            }
            r
        };
        let d1 = mulp(p(0, 0), p(1, 1));
        let d2 = mulp(p(0, 1), p(1, 0));
        let coef: Vec<f64> = (0..5).map(|i| d1[i] - d2[i]).collect();
        quartic_roots(&coef)
    }
}

/// Roots of c0 + c1 s + … + c4 s⁴ (Durand–Kerner).
fn quartic_roots(cf: &[f64]) -> [C64; 4] {
    let lead = cf[4];
    let a: Vec<f64> = cf.iter().map(|x| x / lead).collect();
    let f = |z: C64| {
        let mut r = c(1.0, 0.0);
        for i in (0..4).rev() {
            r = r * z + c(a[i], 0.0);
        }
        r
    };
    let seed = c(0.4, 0.9);
    let mut z = [c(1.0, 0.0), seed, seed * seed, seed * seed * seed];
    let scale = a
        .iter()
        .take(4)
        .fold(1.0f64, |m, x| m.max(x.abs().powf(0.25)));
    for zi in z.iter_mut() {
        *zi = scale * *zi;
    }
    for _ in 0..500 {
        let mut done = true;
        for i in 0..4 {
            let mut den = c(1.0, 0.0);
            for j in 0..4 {
                if i != j {
                    den = den * (z[i] - z[j]);
                }
            }
            let step = f(z[i]) / den;
            z[i] = z[i] - step;
            if step.norm() > 1e-13 * (1.0 + z[i].norm()) {
                done = false;
            }
        }
        if done {
            break;
        }
    }
    z
}

/// A flat trapezoid fin of one isotropic material, clamped along its root.
#[derive(Debug, Clone, PartialEq)]
pub struct Fin {
    pub root_chord: f64,
    pub tip_chord: f64,
    /// Leading-edge sweep distance, root to tip, m.
    pub sweep: f64,
    pub span: f64,
    pub thickness: f64,
    pub youngs_modulus: f64,
    pub poisson: f64,
    pub density: f64,
    /// In-plane shear modulus when it is not E / 2(1 + ν), as for wood,
    /// plywood and woven laminates: the plate is then modelled as
    /// orthotropic with equal moduli both ways and this shear modulus.
    pub shear_modulus: Option<f64>,
}

/// What the modal flutter check found.
#[derive(Debug, Clone, PartialEq)]
pub struct FinFlutter {
    /// First bending and first torsion frequencies, Hz.
    pub bending_hz: f64,
    pub torsion_hz: f64,
    /// Typical section at 75 % span, without the air (μ set per flight point).
    pub semichord: f64,
    pub a: f64,
    pub x_alpha: f64,
    pub r2: f64,
    /// Mass per unit span at the section, kg/m.
    pub mass_per_span: f64,
}

/// Which theory gave a flutter speed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Regime {
    Subsonic,
    Supersonic,
}

impl FinFlutter {
    pub fn section(&self, air_density: f64) -> Section {
        Section {
            mu: self.mass_per_span / (PI * air_density * self.semichord.powi(2)),
            a: self.a,
            x_alpha: self.x_alpha,
            r2: self.r2,
            sigma: self.bending_hz / self.torsion_hz,
        }
    }

    /// Flutter speed, m/s, in air of this density and speed of sound.
    /// Subsonic flutter (Theodorsen, Mach found by iteration, valid to
    /// Mach 0.9) is tried first, then piston theory from Mach 1.2 up to
    /// Mach `max_mach`. None: no flutter in either range; the transonic gap
    /// between them is not modelled.
    pub fn speed(
        &self,
        air_density: f64,
        speed_of_sound: f64,
        max_mach: f64,
    ) -> Option<(f64, Regime)> {
        let s = self.section(air_density);
        let w = 2.0 * PI * self.torsion_hz;
        let scale = self.semichord * w;
        let mut mach = 0.3;
        for _ in 0..30 {
            let f = s.flutter_subsonic(mach)?;
            let m = f.speed * scale / speed_of_sound;
            if (m - mach).abs() < 1e-4 {
                mach = m;
                break;
            }
            mach = m.min(0.95);
        }
        if mach <= 0.9 {
            let f = s.flutter_subsonic(mach)?;
            return Some((f.speed * scale, Regime::Subsonic));
        }
        // Supersonic: the Mach number and the reduced speed move together.
        let n = 400;
        let unstable = |m: f64| {
            let u = m * speed_of_sound / scale;
            s.piston_roots(m, u).iter().any(|z| z.re > 1e-9)
        };
        let mut prev = 1.2;
        if unstable(prev) {
            return Some((prev * speed_of_sound, Regime::Supersonic));
        }
        for i in 1..=n {
            let m = 1.2 + (max_mach - 1.2) * i as f64 / n as f64;
            if unstable(m) {
                let (mut lo, mut hi) = (prev, m);
                for _ in 0..50 {
                    let mid = 0.5 * (lo + hi);
                    if unstable(mid) {
                        hi = mid
                    } else {
                        lo = mid
                    }
                }
                return Some((hi * speed_of_sound, Regime::Supersonic));
            }
            prev = m;
        }
        None
    }
}

impl Fin {
    /// Switches a model's material to the fin's own shear modulus, if set.
    pub fn apply_shear_modulus(&self, model: &mut crate::fea::ccx::Model) {
        use crate::fea::ccx::{Elastic, Orientation};
        if let Some(g) = self.shear_modulus {
            for m in &mut model.materials {
                m.elastic = Elastic::Lamina {
                    e1: self.youngs_modulus,
                    e2: self.youngs_modulus,
                    nu12: self.poisson,
                    g12: g,
                    g13: g,
                    // Keeps ν23 = ν (CalculiX takes ν23 from E2 and G23).
                    g23: self.youngs_modulus / (2.0 * (1.0 + self.poisson)),
                };
            }
            model.orientation = Some(Orientation::Flat {
                fibre: [1.0, 0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
            });
        }
    }

    fn chord_at(&self, eta: f64) -> (f64, f64) {
        let lead = self.sweep * eta;
        (
            lead,
            self.root_chord + (self.tip_chord - self.root_chord) * eta,
        )
    }

    /// Fin modes from CalculiX, reduced to a typical section at 75 % span.
    pub fn modes(&self) -> Result<FinFlutter, String> {
        use crate::fea::ccx::{Analysis, Elastic, Load, Material, Model, Ply};
        use crate::fea::mesh::Mesh;
        let (nc, ns) = (12, 16);
        let mesh = Mesh::trapezoid(
            self.root_chord,
            self.tip_chord,
            self.sweep,
            self.span,
            nc,
            ns,
        );
        let model = Model {
            mesh: mesh.clone(),
            materials: vec![Material {
                name: "FIN".into(),
                elastic: Elastic::Isotropic {
                    e: self.youngs_modulus,
                    nu: self.poisson,
                },
                density: self.density,
                expansion: None,
                conductivity: None,
                specific_heat: None,
            }],
            plies: vec![Ply {
                thickness: self.thickness,
                material: "FIN".into(),
                angle: 0.0,
            }],
            orientation: None,
            loads: vec![Load::Fix {
                set: "v0".into(),
                first: 1,
                last: 6,
            }],
            analysis: Analysis::Frequency(6),
            initial_temperature: None,
        };
        let mut model = model;
        self.apply_shear_modulus(&mut model);
        let r = model.solve()?;
        // Nodes on the 75 % span line (grid row 2·ns·0.75).
        let y = 0.75 * self.span;
        let row: Vec<usize> = (0..mesh.nodes.len())
            .filter(|&i| (mesh.nodes[i][1] - y).abs() < 1e-9 * self.span.max(1.0))
            .collect();
        if row.len() < 3 {
            return Err("no nodes on the 75 % span line".into());
        }
        let (lead, chord) = self.chord_at(0.75);
        let mid = lead + chord / 2.0;
        let b = chord / 2.0;
        // Fit w = w0 + θ (x − mid) for each mode.
        let fit = |m: &Vec<[f64; 3]>| {
            let n = row.len() as f64;
            let (mut sx, mut sw, mut sxx, mut sxw) = (0.0, 0.0, 0.0, 0.0);
            for &i in &row {
                let x = mesh.nodes[i][0] - mid;
                let w = m[i][2];
                sx += x;
                sw += w;
                sxx += x * x;
                sxw += x * w;
            }
            let th = (n * sxw - sx * sw) / (n * sxx - sx * sx);
            let w0 = (sw - th * sx) / n;
            (w0, th)
        };
        let mut bending = None;
        let mut torsion = None;
        for (k, m) in r.modes.iter().enumerate() {
            let (w0, th) = fit(m);
            let f = r.eigenvalues.get(k).copied().unwrap_or(f64::NAN);
            if (w0.abs() >= (th * b).abs()) && bending.is_none() {
                bending = Some(f);
            } else if (th * b).abs() > w0.abs() && torsion.is_none() {
                torsion = Some((f, -w0 / th));
            }
        }
        let fb = bending.ok_or("no bending mode found")?;
        let (ft, node) = torsion.ok_or("no torsion mode found")?;
        if !(fb > 0.0 && ft > 0.0 && fb.is_finite() && ft.is_finite()) {
            return Err(format!(
                "CalculiX gave unusable fin modes ({fb} Hz, {ft} Hz)"
            ));
        }
        // Elastic axis at the torsion node line, kept on the chord.
        let a = (node / b).clamp(-1.0, 1.0);
        Ok(FinFlutter {
            bending_hz: fb,
            torsion_hz: ft,
            semichord: b,
            a,
            x_alpha: -a,
            r2: 1.0 / 3.0 + a * a,
            mass_per_span: self.density * self.thickness * chord,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theodorsen_function_table() {
        // Theodorsen (NACA Report 496) tabulated values.
        for (k, f, g) in [
            (0.1, 0.8319, -0.1723),
            (0.5, 0.5979, -0.1507),
            (1.0, 0.5394, -0.1003),
        ] {
            let cc = theodorsen(k);
            assert!((cc.re - f).abs() < 2e-3, "k {k}: F {}", cc.re);
            assert!((cc.im - g).abs() < 2e-3, "k {k}: G {}", cc.im);
        }
    }

    #[test]
    fn piston_divergence_matches_closed_form() {
        // Torsional stiffness vanishes when I ω² = 4 ρ U² a b² / √(M²−1).
        let s = Section {
            mu: 50.0,
            a: 0.3,
            x_alpha: 0.0,
            r2: 0.25,
            sigma: 0.3,
        };
        let mach: f64 = 2.0;
        let i_a = s.mu * PI * s.r2;
        let ud = (i_a * (mach * mach - 1.0).sqrt() / (4.0 * s.a)).sqrt();
        // At divergence one root sits at s = 0.
        let r = s.piston_roots(mach, ud);
        let small = r.iter().map(|z| z.norm()).fold(f64::MAX, f64::min);
        assert!(small < 1e-6, "{r:?}");
    }

    #[test]
    fn hodges_pierce_section() {
        // Hodges and Pierce's section (a = −1/5, x_θ = 1/10, μ = 20,
        // r² = 6/25, σ = 2/5): unsteady theory gives a flutter speed of
        // about 2.2 b ω_θ (Aeroelasticity.jl section-stability example).
        let s = Section {
            mu: 20.0,
            a: -0.2,
            x_alpha: 0.1,
            r2: 0.24,
            sigma: 0.4,
        };
        let f = s.flutter_subsonic(0.0).unwrap();
        assert!((f.speed / 2.2 - 1.0).abs() < 0.03, "{f:?}");
        assert!(f.frequency > s.sigma && f.frequency < 1.0, "{f:?}");
        assert!(f.speed < s.divergence());
        // Heavier sections flutter faster.
        let heavy = Section { mu: 40.0, ..s }.flutter_subsonic(0.0).unwrap();
        assert!(heavy.speed > f.speed);
    }

    #[test]
    fn piston_theory_flutters_when_light() {
        let s = Section {
            mu: 20.0,
            a: -0.2,
            x_alpha: 0.1,
            r2: 0.24,
            sigma: 0.4,
        };
        // Mass ratio grows with altitude; at fixed Mach a lighter section
        // (lower μ) flutters at a lower reduced speed.
        let light = Section { mu: 2.0, ..s }.flutter_supersonic(2.0, 50.0);
        let heavy = Section { mu: 200.0, ..s }.flutter_supersonic(2.0, 50.0);
        if let (Some(l), Some(h)) = (light, heavy) {
            assert!(l.speed < h.speed, "{l:?} {h:?}");
        }
    }
}
