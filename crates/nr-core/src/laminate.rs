//! Classical lamination theory: laminate stiffness (ABD), ply strains and
//! stresses under in-plane forces, moments and a temperature change, and
//! ply failure by maximum stress, Tsai-Wu and Hashin.
//!
//! Sign and axis conventions follow Jones, *Mechanics of Composite
//! Materials*: ply angle θ from the laminate x axis to the fibre, plies
//! listed from the bottom face (z = −h/2) up, engineering shear strain.

// Small dense matrices read best with explicit indices.
#![allow(clippy::needless_range_loop)]

/// Unidirectional ply properties in its own axes (1 = fibre).
#[derive(Debug, Clone, PartialEq)]
pub struct Lamina {
    pub e1: f64,
    pub e2: f64,
    pub nu12: f64,
    pub g12: f64,
    /// Thermal expansion along and across the fibres, 1/K.
    pub alpha1: f64,
    pub alpha2: f64,
    /// Strengths, all positive: tension and compression along (X) and
    /// across (Y) the fibres, and in-plane shear (S), Pa.
    pub xt: f64,
    pub xc: f64,
    pub yt: f64,
    pub yc: f64,
    pub s: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ply {
    pub lamina: Lamina,
    pub thickness: f64,
    /// Fibre angle from x, degrees.
    pub angle: f64,
}

type M3 = [[f64; 3]; 3];

fn mul(a: &M3, v: &[f64; 3]) -> [f64; 3] {
    [
        a[0][0] * v[0] + a[0][1] * v[1] + a[0][2] * v[2],
        a[1][0] * v[0] + a[1][1] * v[1] + a[1][2] * v[2],
        a[2][0] * v[0] + a[2][1] * v[1] + a[2][2] * v[2],
    ]
}

impl Lamina {
    /// Properties at temperature `t` (°C) using the Chamis resin-softening
    /// fit (NASA TM-83320), the same fit the strength checks use. Only
    /// matrix-governed values are reduced: E2, G12, the transverse and shear
    /// strengths, and fibre compression (which fails by matrix-supported
    /// microbuckling). E1, ν12, Xt and expansion are left as given.
    /// At or above the wet Tg every reduced value goes to zero.
    pub fn at_temperature(&self, tg_wet: f64, tg_dry: f64, t: f64, t0: f64) -> Lamina {
        let r = crate::safety::chamis_retention(tg_wet, t, tg_dry, t0);
        Lamina {
            e2: self.e2 * r,
            g12: self.g12 * r,
            xc: self.xc * r,
            yt: self.yt * r,
            yc: self.yc * r,
            s: self.s * r,
            ..self.clone()
        }
    }

    /// Reduced stiffness Q in ply axes.
    pub fn q(&self) -> M3 {
        let nu21 = self.nu12 * self.e2 / self.e1;
        let d = 1.0 - self.nu12 * nu21;
        [
            [self.e1 / d, self.nu12 * self.e2 / d, 0.0],
            [self.nu12 * self.e2 / d, self.e2 / d, 0.0],
            [0.0, 0.0, self.g12],
        ]
    }

    /// Transformed reduced stiffness Q̄ for a ply at `angle` degrees.
    pub fn q_bar(&self, angle: f64) -> M3 {
        let q = self.q();
        let (q11, q12, q22, q66) = (q[0][0], q[0][1], q[1][1], q[2][2]);
        let t = angle.to_radians();
        let (c, s) = (t.cos(), t.sin());
        let (c2, s2) = (c * c, s * s);
        let (c4, s4) = (c2 * c2, s2 * s2);
        let a = q11 - q12 - 2.0 * q66;
        let b = q12 - q22 + 2.0 * q66;
        let q11b = q11 * c4 + 2.0 * (q12 + 2.0 * q66) * s2 * c2 + q22 * s4;
        let q12b = (q11 + q22 - 4.0 * q66) * s2 * c2 + q12 * (s4 + c4);
        let q22b = q11 * s4 + 2.0 * (q12 + 2.0 * q66) * s2 * c2 + q22 * c4;
        let q16b = a * s * c * c2 + b * s * s2 * c;
        let q26b = a * s * s2 * c + b * s * c * c2;
        let q66b = (q11 + q22 - 2.0 * q12 - 2.0 * q66) * s2 * c2 + q66 * (s4 + c4);
        [[q11b, q12b, q16b], [q12b, q22b, q26b], [q16b, q26b, q66b]]
    }

    /// Thermal expansion in laminate axes (αx, αy, αxy engineering).
    pub fn alpha_xy(&self, angle: f64) -> [f64; 3] {
        let t = angle.to_radians();
        let (c, s) = (t.cos(), t.sin());
        [
            self.alpha1 * c * c + self.alpha2 * s * s,
            self.alpha1 * s * s + self.alpha2 * c * c,
            2.0 * (self.alpha1 - self.alpha2) * s * c,
        ]
    }
}

/// Stress or strain from laminate (x, y) to ply (1, 2) axes. Strains use
/// engineering shear; `engineering` halves and doubles it around the
/// rotation.
fn to_ply(v: &[f64; 3], angle: f64, engineering: bool) -> [f64; 3] {
    let t = angle.to_radians();
    let (c, s) = (t.cos(), t.sin());
    let xy = if engineering { v[2] / 2.0 } else { v[2] };
    let r = [
        c * c * v[0] + s * s * v[1] + 2.0 * s * c * xy,
        s * s * v[0] + c * c * v[1] - 2.0 * s * c * xy,
        -s * c * v[0] + s * c * v[1] + (c * c - s * s) * xy,
    ];
    if engineering {
        [r[0], r[1], 2.0 * r[2]]
    } else {
        r
    }
}

/// Stresses and failure indices of one ply at one face.
#[derive(Debug, Clone, PartialEq)]
pub struct PlyResult {
    pub ply: usize,
    /// Through-thickness position, m from the mid-plane.
    pub z: f64,
    /// Stress in ply axes (σ1, σ2, τ12), Pa.
    pub stress: [f64; 3],
    /// Failure index (1 = failure) by each criterion.
    pub max_stress: f64,
    pub tsai_wu: f64,
    /// Hashin: fibre and matrix modes.
    pub hashin_fibre: f64,
    pub hashin_matrix: f64,
}

impl PlyResult {
    /// The largest failure index of the three criteria.
    pub fn worst(&self) -> f64 {
        self.max_stress
            .max(self.tsai_wu)
            .max(self.hashin_fibre)
            .max(self.hashin_matrix)
    }
}

#[derive(Debug, Clone)]
pub struct Laminate {
    pub plies: Vec<Ply>,
}

impl Laminate {
    pub fn thickness(&self) -> f64 {
        self.plies.iter().map(|p| p.thickness).sum()
    }

    fn z_bounds(&self) -> Vec<(f64, f64)> {
        let mut z = -self.thickness() / 2.0;
        self.plies
            .iter()
            .map(|p| {
                let b = (z, z + p.thickness);
                z += p.thickness;
                b
            })
            .collect()
    }

    /// A, B and D matrices.
    pub fn abd(&self) -> (M3, M3, M3) {
        let (mut a, mut b, mut d) = ([[0.0; 3]; 3], [[0.0; 3]; 3], [[0.0; 3]; 3]);
        for (p, (z0, z1)) in self.plies.iter().zip(self.z_bounds()) {
            let q = p.lamina.q_bar(p.angle);
            for i in 0..3 {
                for j in 0..3 {
                    a[i][j] += q[i][j] * (z1 - z0);
                    b[i][j] += q[i][j] * (z1 * z1 - z0 * z0) / 2.0;
                    d[i][j] += q[i][j] * (z1.powi(3) - z0.powi(3)) / 3.0;
                }
            }
        }
        (a, b, d)
    }

    /// Effective in-plane moduli of a symmetric laminate: Ex, Ey, νxy, Gxy.
    pub fn engineering_constants(&self) -> (f64, f64, f64, f64) {
        let (a, _, _) = self.abd();
        let inv = invert3(&a);
        let h = self.thickness();
        (
            1.0 / (h * inv[0][0]),
            1.0 / (h * inv[1][1]),
            -inv[0][1] / inv[0][0],
            1.0 / (h * inv[2][2]),
        )
    }

    /// Mid-plane strains ε⁰ and curvatures κ under force and moment
    /// resultants (N in N/m, M in N·m/m) and a uniform temperature change.
    pub fn deformation(&self, n: [f64; 3], m: [f64; 3], dt: f64) -> ([f64; 3], [f64; 3]) {
        let (a, b, d) = self.abd();
        // Thermal resultants.
        let (mut nt, mut mt) = ([0.0; 3], [0.0; 3]);
        for (p, (z0, z1)) in self.plies.iter().zip(self.z_bounds()) {
            let qa = mul(&p.lamina.q_bar(p.angle), &p.lamina.alpha_xy(p.angle));
            for i in 0..3 {
                nt[i] += qa[i] * dt * (z1 - z0);
                mt[i] += qa[i] * dt * (z1 * z1 - z0 * z0) / 2.0;
            }
        }
        let rhs: Vec<f64> = (0..3)
            .map(|i| n[i] + nt[i])
            .chain((0..3).map(|i| m[i] + mt[i]))
            .collect();
        let mut k = [[0.0; 6]; 6];
        for i in 0..3 {
            for j in 0..3 {
                k[i][j] = a[i][j];
                k[i][j + 3] = b[i][j];
                k[i + 3][j] = b[i][j];
                k[i + 3][j + 3] = d[i][j];
            }
        }
        let x = solve6(k, rhs.try_into().unwrap());
        ([x[0], x[1], x[2]], [x[3], x[4], x[5]])
    }

    /// Ply stresses and failure indices at the bottom and top of each ply.
    pub fn analyse(&self, n: [f64; 3], m: [f64; 3], dt: f64) -> Vec<PlyResult> {
        let (e0, k) = self.deformation(n, m, dt);
        let mut out = Vec::new();
        for (i, (p, (z0, z1))) in self.plies.iter().zip(self.z_bounds()).enumerate() {
            for z in [z0, z1] {
                let total = [e0[0] + z * k[0], e0[1] + z * k[1], e0[2] + z * k[2]];
                let al = p.lamina.alpha_xy(p.angle);
                let mech = [
                    total[0] - al[0] * dt,
                    total[1] - al[1] * dt,
                    total[2] - al[2] * dt,
                ];
                let sxy = mul(&p.lamina.q_bar(p.angle), &mech);
                let s12 = to_ply(&sxy, p.angle, false);
                out.push(failure(i, z, s12, &p.lamina));
            }
        }
        out
    }
}

/// Failure indices of a ply stress state (σ1, σ2, τ12).
pub fn failure(ply: usize, z: f64, s: [f64; 3], l: &Lamina) -> PlyResult {
    let [s1, s2, t12] = s;
    let max_stress = [
        if s1 >= 0.0 { s1 / l.xt } else { -s1 / l.xc },
        if s2 >= 0.0 { s2 / l.yt } else { -s2 / l.yc },
        t12.abs() / l.s,
    ]
    .into_iter()
    .fold(0.0, f64::max);
    // Tsai-Wu with F12 = −½ √(F11 F22) (Tsai and Hahn).
    let f1 = 1.0 / l.xt - 1.0 / l.xc;
    let f2 = 1.0 / l.yt - 1.0 / l.yc;
    let f11 = 1.0 / (l.xt * l.xc);
    let f22 = 1.0 / (l.yt * l.yc);
    let f66 = 1.0 / (l.s * l.s);
    let f12 = -0.5 * (f11 * f22).sqrt();
    let tw =
        f1 * s1 + f2 * s2 + f11 * s1 * s1 + f22 * s2 * s2 + f66 * t12 * t12 + 2.0 * f12 * s1 * s2;
    // As an index: the load factor λ that brings the criterion to 1 is the
    // root of a λ² + b λ = 1; the index is 1/λ.
    let (qa, qb) = (
        f11 * s1 * s1 + f22 * s2 * s2 + f66 * t12 * t12 + 2.0 * f12 * s1 * s2,
        f1 * s1 + f2 * s2,
    );
    let tsai_wu = if qa > 0.0 {
        let lambda = (-qb + (qb * qb + 4.0 * qa).sqrt()) / (2.0 * qa);
        1.0 / lambda
    } else if qb > 0.0 {
        qb
    } else {
        tw.max(0.0)
    };
    // Hashin (1980), plane stress.
    let hashin_fibre = if s1 >= 0.0 {
        ((s1 / l.xt).powi(2) + (t12 / l.s).powi(2)).sqrt()
    } else {
        -s1 / l.xc
    };
    let hashin_matrix = if s2 >= 0.0 {
        ((s2 / l.yt).powi(2) + (t12 / l.s).powi(2)).sqrt()
    } else {
        let c = (l.yc / (2.0 * l.s)).powi(2) - 1.0;
        let v = (s2 / (2.0 * l.s)).powi(2) + c * s2 / l.yc + (t12 / l.s).powi(2);
        v.max(0.0).sqrt()
    };
    PlyResult {
        ply,
        z,
        stress: s,
        max_stress,
        tsai_wu,
        hashin_fibre,
        hashin_matrix,
    }
}

fn invert3(m: &M3) -> M3 {
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let mut r = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            let (a, b) = ((j + 1) % 3, (j + 2) % 3);
            let (c, d) = ((i + 1) % 3, (i + 2) % 3);
            r[i][j] = (m[a][c] * m[b][d] - m[a][d] * m[b][c]) / det;
        }
    }
    r
}

/// Gaussian elimination with partial pivoting.
fn solve6(mut a: [[f64; 6]; 6], mut b: [f64; 6]) -> [f64; 6] {
    for c in 0..6 {
        let p = (c..6)
            .max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))
            .unwrap();
        a.swap(c, p);
        b.swap(c, p);
        for r in c + 1..6 {
            let f = a[r][c] / a[c][c];
            for k in c..6 {
                a[r][k] -= f * a[c][k];
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = [0.0; 6];
    for r in (0..6).rev() {
        let s: f64 = (r + 1..6).map(|k| a[r][k] * x[k]).sum();
        x[r] = (b[r] - s) / a[r][r];
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T300/5208 graphite/epoxy as commonly tabulated (Tsai and Hahn,
    /// *Introduction to Composite Materials*, 1980). A test lamina only;
    /// it is not in the materials library.
    pub fn t300() -> Lamina {
        Lamina {
            e1: 181e9,
            e2: 10.3e9,
            nu12: 0.28,
            g12: 7.17e9,
            alpha1: 0.02e-6,
            alpha2: 22.5e-6,
            xt: 1500e6,
            xc: 1500e6,
            yt: 40e6,
            yc: 246e6,
            s: 68e6,
        }
    }

    fn lam(angles: &[f64]) -> Laminate {
        Laminate {
            plies: angles
                .iter()
                .map(|&a| Ply {
                    lamina: t300(),
                    thickness: 0.000125,
                    angle: a,
                })
                .collect(),
        }
    }

    #[test]
    fn hot_plies_soften_matrix_only() {
        let l = t300();
        let cold = l.at_temperature(180.0, 200.0, 21.0, 21.0);
        assert_eq!(cold, l);
        let hot = l.at_temperature(180.0, 200.0, 120.0, 21.0);
        let r = ((180.0f64 - 120.0) / (200.0 - 21.0)).sqrt();
        assert_eq!(hot.e1, l.e1);
        assert_eq!(hot.xt, l.xt);
        assert!((hot.e2 / l.e2 - r).abs() < 1e-12);
        assert!((hot.s / l.s - r).abs() < 1e-12);
        let gone = l.at_temperature(180.0, 200.0, 190.0, 21.0);
        assert_eq!(gone.yt, 0.0);
    }

    #[test]
    fn single_ply_recovers_lamina() {
        let l = lam(&[0.0]);
        let (ex, ey, nu, g) = l.engineering_constants();
        assert!((ex / 181e9 - 1.0).abs() < 1e-12);
        assert!((ey / 10.3e9 - 1.0).abs() < 1e-12);
        assert!((nu - 0.28).abs() < 1e-12);
        assert!((g / 7.17e9 - 1.0).abs() < 1e-12);
        // A 90° ply swaps the axes.
        let (ex9, ey9, _, _) = lam(&[90.0]).engineering_constants();
        assert!((ex9 / 10.3e9 - 1.0).abs() < 1e-9 && (ey9 / 181e9 - 1.0).abs() < 1e-9);
    }

    #[test]
    fn quasi_isotropic_and_symmetric() {
        let l = lam(&[0.0, 45.0, -45.0, 90.0, 90.0, -45.0, 45.0, 0.0]);
        let (a, b, _) = l.abd();
        // Quasi-isotropic: A11 = A22, A16 = A26 = 0, A66 = (A11 − A12)/2.
        assert!((a[0][0] / a[1][1] - 1.0).abs() < 1e-12);
        assert!(a[0][2].abs() < 1e-6 * a[0][0] && a[1][2].abs() < 1e-6 * a[0][0]);
        assert!((a[2][2] / ((a[0][0] - a[0][1]) / 2.0) - 1.0).abs() < 1e-12);
        // Symmetric: no bending–stretching coupling.
        assert!(b.iter().flatten().all(|x| x.abs() < 1e-9 * a[0][0]));
        // Quasi-isotropic modulus from the stiffness invariants:
        // E = (U1² − U4²) / U1.
        let q = t300().q();
        let u1 = (3.0 * q[0][0] + 3.0 * q[1][1] + 2.0 * q[0][1] + 4.0 * q[2][2]) / 8.0;
        let u4 = (q[0][0] + q[1][1] + 6.0 * q[0][1] - 4.0 * q[2][2]) / 8.0;
        let (ex, ey, _, _) = l.engineering_constants();
        assert!((ex / ((u1 * u1 - u4 * u4) / u1) - 1.0).abs() < 1e-9, "{ex}");
        assert!((ex / ey - 1.0).abs() < 1e-12);
    }

    #[test]
    fn uniaxial_failure_matches_strengths() {
        let l = lam(&[0.0]);
        let h = l.thickness();
        // Tension at Xt: every index reaches 1.
        let r = l.analyse([1500e6 * h, 0.0, 0.0], [0.0; 3], 0.0);
        for p in &r {
            assert!((p.max_stress - 1.0).abs() < 1e-9);
            assert!((p.hashin_fibre - 1.0).abs() < 1e-9);
            assert!((p.tsai_wu - 1.0).abs() < 1e-9, "{}", p.tsai_wu);
        }
        // Transverse compression at Yc on a 90° ply.
        let r = lam(&[90.0]).analyse([-246e6 * h, 0.0, 0.0], [0.0; 3], 0.0);
        for p in &r {
            assert!((p.stress[1] + 246e6).abs() < 1.0);
            assert!((p.max_stress - 1.0).abs() < 1e-9);
            assert!((p.tsai_wu - 1.0).abs() < 1e-9);
            assert!((p.hashin_matrix - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn free_thermal_expansion_is_stress_free() {
        let l = lam(&[0.0]);
        let r = l.analyse([0.0; 3], [0.0; 3], 100.0);
        assert!(r.iter().all(|p| p.stress.iter().all(|s| s.abs() < 1e-3)));
        // A cross-ply cooled from cure builds transverse tension.
        let r = lam(&[0.0, 90.0, 90.0, 0.0]).analyse([0.0; 3], [0.0; 3], -150.0);
        assert!(r.iter().all(|p| p.stress[1] > 10e6), "{r:?}");
    }

    #[test]
    fn pure_bending_is_antisymmetric() {
        let l = lam(&[0.0, 90.0, 90.0, 0.0]);
        let r = l.analyse([0.0; 3], [10.0, 0.0, 0.0], 0.0);
        let top = r.last().unwrap();
        let bottom = &r[0];
        assert!((top.stress[0] + bottom.stress[0]).abs() < 1e-6 * top.stress[0].abs());
        assert!(top.stress[0] > 0.0);
    }
}
