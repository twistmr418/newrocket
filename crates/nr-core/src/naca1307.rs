//! Fin–body interference for trapezoidal fins on a cylinder, from NACA
//! Report 1307 (Pitts, Nielsen and Kaattari, 1957), as OpenRocket 26 applies
//! it. A port of OpenRocket's `NACA1307FinBodyInterference` (GPLv3), chart
//! digitisations included.
//!
//! The report splits the lift of a fin pair on a body into the fin's own
//! lift in the presence of the body (K_W(B), equation 14) and the lift the
//! fins induce on the body (K_B(W)), with the body load's centre of
//! pressure from slender-body theory, lifting-line theory (appendix D) or
//! the supersonic planar pressure field (equations 23/25, 66/69), faired by
//! charts 15 and 16. Classic Barrowman uses a single factor 1 + r/s.

const SUBSONIC_MACH: f64 = 0.9;
const SUPERSONIC_MACH: f64 = 1.5;
const MAX_RS: f64 = 0.6;
const EDGE: f64 = 1.0e-6;
const TINY: f64 = 1.0e-11;
const PLANAR_CRITERION: f64 = 4.0;
const PLANAR_TRANSITION_WIDTH: f64 = 0.25;
const BETA_M_LIMIT: f64 = 1.0e-10;
const CHART_3_MIN_BA: f64 = 2.0;
const CHART_3_TRANSITION_WIDTH: f64 = 0.25;

const CHART_RS: [f64; 4] = [0.0, 0.2, 0.4, 0.6];

const C15_GUIDE_X: [f64; 9] = [0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0];
const C15_GUIDE_W: [f64; 9] = [0.0, 0.23, 0.43, 0.61, 0.75, 0.86, 0.94, 0.985, 1.0];
const C15_RECT_X: [f64; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
const C15_RECT_W: [[f64; 5]; 4] = [
    [0.0, 0.10, 0.70, 0.94, 1.0],
    [0.0, 0.359, 0.705, 0.872, 1.0],
    [0.0, 0.336, 0.690, 0.858, 1.0],
    [0.0, 0.275, 0.550, 0.775, 1.0],
];
const C15_RADIUS_SCALE: [[[f64; 4]; 3]; 3] = [
    [
        [1.00, 0.98, 0.94, 0.90],
        [1.00, 0.97, 0.92, 0.87],
        [1.00, 0.97, 0.92, 0.87],
    ],
    [
        [1.00, 0.98, 0.93, 0.88],
        [1.00, 0.98, 0.93, 0.88],
        [1.00, 0.97, 0.92, 0.87],
    ],
    [
        [1.00, 1.00, 1.00, 1.00],
        [1.00, 0.98, 0.94, 0.90],
        [1.00, 0.97, 0.92, 0.87],
    ],
];

const C3_RS: [f64; 10] = [0.0, 0.05, 0.10, 0.15, 0.20, 0.30, 0.40, 0.60, 0.80, 1.0];
const C3_BA: [f64; 3] = [2.0, 3.0, 4.0];
const C3_K: [[f64; 10]; 3] = [
    [
        1.000, 0.944, 0.875, 0.852, 0.865, 0.905, 0.925, 0.960, 0.985, 1.000,
    ],
    [
        1.000, 0.945, 0.915, 0.920, 0.940, 0.960, 0.973, 0.990, 0.998, 1.000,
    ],
    [
        1.000, 0.960, 0.944, 0.950, 0.965, 0.978, 0.986, 0.996, 1.000, 1.000,
    ],
];

const GAUSS_NODES: [f64; 16] = [
    -0.989_400_934_991_649_9,
    -0.944_575_023_073_232_6,
    -0.865_631_202_387_831_8,
    -0.755_404_408_355_003,
    -0.617_876_244_402_643_8,
    -0.458_016_777_657_227_4,
    -0.281_603_550_779_258_9,
    -0.095_012_509_837_637_4,
    0.095_012_509_837_637_4,
    0.281_603_550_779_258_9,
    0.458_016_777_657_227_4,
    0.617_876_244_402_643_8,
    0.755_404_408_355_003,
    0.865_631_202_387_831_8,
    0.944_575_023_073_232_6,
    0.989_400_934_991_649_9,
];
const GAUSS_WEIGHTS: [f64; 16] = [
    0.027_152_459_411_754_1,
    0.062_253_523_938_647_9,
    0.095_158_511_682_492_8,
    0.124_628_971_255_533_9,
    0.149_595_988_816_576_7,
    0.169_156_519_395_002_5,
    0.182_603_415_044_923_6,
    0.189_450_610_455_068_5,
    0.189_450_610_455_068_5,
    0.182_603_415_044_923_6,
    0.169_156_519_395_002_5,
    0.149_595_988_816_576_7,
    0.124_628_971_255_533_9,
    0.095_158_511_682_492_8,
    0.062_253_523_938_647_9,
    0.027_152_459_411_754_1,
];

const C16_BA: [f64; 17] = [
    0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0, 5.5, 6.0, 6.5, 7.0, 7.5, 8.0,
];
const fn c16(head: [f64; 9]) -> [f64; 17] {
    let mut out = [1.0; 17];
    let mut i = 0;
    while i < 9 {
        out[i] = head[i];
        i += 1;
    }
    out
}
const C16_W: [[[f64; 17]; 3]; 3] = [
    [
        c16([0.0, 0.48, 0.68, 0.80, 0.88, 0.93, 0.96, 0.98, 1.0]),
        c16([0.0, 0.44, 0.67, 0.80, 0.88, 0.93, 0.96, 0.98, 1.0]),
        c16([0.0, 0.45, 0.66, 0.79, 0.86, 0.91, 0.94, 0.97, 1.0]),
    ],
    [
        c16([0.0, 0.35, 0.57, 0.71, 0.82, 0.90, 0.95, 0.99, 1.0]),
        c16([0.0, 0.34, 0.54, 0.70, 0.82, 0.90, 0.94, 0.97, 1.0]),
        c16([0.0, 0.45, 0.66, 0.79, 0.86, 0.91, 0.94, 0.97, 1.0]),
    ],
    [
        [
            0.0, 0.15, 0.29, 0.41, 0.53, 0.64, 0.73, 0.80, 0.86, 0.90, 0.94, 0.96, 0.98, 0.99, 1.0,
            1.0, 1.0,
        ],
        c16([0.0, 0.30, 0.50, 0.65, 0.76, 0.84, 0.90, 0.95, 1.0]),
        c16([0.0, 0.45, 0.66, 0.79, 0.86, 0.91, 0.94, 0.97, 1.0]),
    ],
];
const C16_RADIUS_SCALE: [[[f64; 4]; 3]; 3] = [
    [
        [1.00, 1.05, 1.10, 1.15],
        [1.00, 1.02, 1.04, 1.06],
        [1.00, 1.00, 1.00, 1.00],
    ],
    [
        [1.00, 1.15, 1.10, 1.05],
        [1.00, 1.08, 1.05, 1.02],
        [1.00, 1.00, 1.00, 1.00],
    ],
    [
        [1.00, 1.75, 1.75, 1.75],
        [1.00, 1.12, 1.08, 1.05],
        [1.00, 1.00, 1.00, 1.00],
    ],
];

/// One trapezoidal fin pair on a cylinder.
#[derive(Debug, Clone, Copy)]
pub struct FinBody {
    /// Body radius at the fin root, m.
    pub body_radius: f64,
    /// Exposed span from the body surface to the tip, m.
    pub span: f64,
    pub root_chord: f64,
    pub tip_chord: f64,
    /// Axial offset of the tip leading edge behind the root leading edge, m.
    pub sweep: f64,
    /// Aspect ratio of the two exposed panels joined.
    pub aspect_ratio: f64,
    /// End of the constant-radius body behind the fin root leading edge, m.
    pub body_end: f64,
}

/// Interference factors: fin lift in the presence of the body and the
/// load carried over onto the body, both over the isolated fin's lift; the
/// body load's CP from the root leading edge (m); and the incidence factor
/// for canted fins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Factors {
    pub fin: f64,
    pub body: f64,
    pub body_cp: f64,
    pub incidence: f64,
}

#[derive(Clone, Copy)]
struct BodyResult {
    factor: f64,
    cp: f64,
}

fn lerp(a: f64, b: f64, f: f64) -> f64 {
    a + f * (b - a)
}

fn smooth_step(v: f64) -> f64 {
    v * v * (3.0 - 2.0 * v)
}

fn curve(xs: &[f64], ys: &[f64], x: f64) -> f64 {
    if x <= xs[0] {
        return ys[0];
    }
    for i in 1..xs.len() {
        if x <= xs[i] {
            return lerp(ys[i - 1], ys[i], (x - xs[i - 1]) / (xs[i] - xs[i - 1]));
        }
    }
    ys[ys.len() - 1]
}

fn radius_family(v: [f64; 4], rs: f64) -> f64 {
    let r = rs.clamp(0.0, MAX_RS);
    if r <= CHART_RS[1] {
        lerp(v[0], v[1], r / CHART_RS[1])
    } else if r <= CHART_RS[2] {
        lerp(v[1], v[2], (r - CHART_RS[1]) / (CHART_RS[2] - CHART_RS[1]))
    } else {
        lerp(v[2], v[3], (r - CHART_RS[2]) / (CHART_RS[3] - CHART_RS[2]))
    }
}

fn blend(start: BodyResult, end: BodyResult, f: f64) -> BodyResult {
    let factor = lerp(start.factor, end.factor, f);
    let moment = lerp(start.factor * start.cp, end.factor * end.cp, f);
    BodyResult {
        factor,
        cp: if factor > TINY { moment / factor } else { 0.0 },
    }
}

/// Equation 14: fin lift in the presence of the body over isolated-fin
/// lift, with τ = r/s (s the semispan from the axis).
pub fn fin_in_body(tau: f64) -> f64 {
    if tau.is_nan() || tau <= EDGE {
        return 1.0;
    }
    if tau >= 1.0 {
        return 2.0;
    }
    let inv = 1.0 / tau;
    let angle = 0.5 * (0.5 * (inv - tau)).atan() + std::f64::consts::FRAC_PI_4;
    let braces = (1.0 + tau.powi(4)) * angle - tau * tau * (inv - tau + 2.0 * tau.atan());
    (2.0 / std::f64::consts::PI) * braces / (1.0 - tau).powi(2)
}

/// Equation 21 through its identity with equation 14.
pub fn body_in_fin(tau: f64, fin: f64) -> f64 {
    ((1.0 + tau).powi(2) - fin).max(0.0)
}

/// Equation 19: incidence (cant) factor, with r/s.
pub fn incidence(rs: f64) -> f64 {
    if rs.is_nan() || rs <= EDGE || rs >= 1.0 {
        return 1.0;
    }
    use std::f64::consts::PI;
    let tau = 1.0 / rs;
    let t2 = tau * tau;
    let tm1 = tau - 1.0;
    let angle = ((t2 - 1.0) / (t2 + 1.0)).clamp(-1.0, 1.0).asin();
    let common = (t2 + 1.0).powi(2) / (t2 * tm1 * tm1);
    let braces = PI * PI * (tau + 1.0).powi(2) / (4.0 * t2) + PI * common * angle
        - 2.0 * PI * (tau + 1.0) / (tau * tm1)
        + common * angle * angle
        - 4.0 * (tau + 1.0) * angle / (tau * tm1)
        + 8.0 / (tm1 * tm1) * ((t2 + 1.0) / (2.0 * tau)).ln();
    braces / (PI * PI)
}

/// Incidence factor as the report's selection guide chooses it: chart 3
/// for rectangular fins with βA > 2, equation 19 otherwise.
pub fn incidence_selected(rs: f64, mach: f64, aspect_ratio: f64, rectangular: bool) -> f64 {
    let slender = incidence(rs);
    if !rectangular || mach <= 1.0 || aspect_ratio <= TINY {
        return slender;
    }
    let ba = (mach * mach - 1.0).sqrt() * aspect_ratio;
    if ba <= CHART_3_MIN_BA {
        return slender;
    }
    let r = rs.clamp(0.0, 1.0);
    let k: Vec<f64> = C3_K.iter().map(|row| curve(&C3_RS, row, r)).collect();
    let chart = if ba <= C3_BA[1] {
        lerp(k[0], k[1], (ba - C3_BA[0]) / (C3_BA[1] - C3_BA[0]))
    } else if ba <= C3_BA[2] {
        lerp(k[1], k[2], (ba - C3_BA[1]) / (C3_BA[2] - C3_BA[1]))
    } else {
        lerp(k[2], 1.0, (1.0 - C3_BA[2] / ba).clamp(0.0, 1.0))
    };
    if ba < CHART_3_MIN_BA + CHART_3_TRANSITION_WIDTH {
        let f = ((ba - CHART_3_MIN_BA) / CHART_3_TRANSITION_WIDTH).clamp(0.0, 1.0);
        return lerp(slender, chart, smooth_step(f));
    }
    chart
}

impl FinBody {
    fn rs(&self) -> f64 {
        self.body_radius / (self.body_radius + self.span)
    }
    fn taper(&self) -> f64 {
        self.tip_chord / self.root_chord
    }
    fn le_fraction(&self) -> f64 {
        let max = self.root_chord - self.tip_chord;
        if max <= EDGE {
            0.0
        } else {
            (self.sweep / max).clamp(0.0, 1.0)
        }
    }
    fn rectangular(&self) -> bool {
        (self.root_chord - self.tip_chord).abs() <= TINY * self.root_chord.abs().max(1.0)
    }

    /// Whether the report's charts cover this geometry: r/s up to 0.6, no
    /// forward-swept leading edge or aft-swept trailing edge, the body
    /// running past the root trailing edge, and not the one chart-15 panel
    /// the report leaves out.
    pub fn applicable(&self) -> bool {
        if self.body_radius <= TINY
            || self.span <= TINY
            || self.root_chord <= TINY
            || self.tip_chord < 0.0
            || self.tip_chord > self.root_chord
            || self.aspect_ratio <= TINY
            || self.body_end.is_nan()
            || self.body_end + EDGE < self.root_chord
        {
            return false;
        }
        let te_sweep = self.sweep + self.tip_chord - self.root_chord;
        let missing = self.taper() < 0.5 - EDGE && self.le_fraction() < 0.5 - EDGE;
        self.rs() <= MAX_RS + EDGE && self.sweep >= -EDGE && te_sweep <= EDGE && !missing
    }

    /// The factors at Mach `mach`, given the fin pair's lift-curve slope
    /// on its own exposed area (per radian).
    pub fn factors(&self, mach: f64, wing_slope: f64) -> Factors {
        let rs = self.rs();
        let fin = fin_in_body(rs);
        let inc = incidence_selected(rs, mach, self.aspect_ratio, self.rectangular());
        let body = if mach <= SUBSONIC_MACH {
            self.subsonic(mach, fin)
        } else if mach >= SUPERSONIC_MACH {
            self.supersonic(mach, wing_slope, fin)
        } else {
            let a = self.subsonic(SUBSONIC_MACH, fin);
            let b = self.supersonic(SUPERSONIC_MACH, wing_slope, fin);
            blend(
                a,
                b,
                (mach - SUBSONIC_MACH) / (SUPERSONIC_MACH - SUBSONIC_MACH),
            )
        };
        Factors {
            fin,
            body: body.factor,
            body_cp: body.cp,
            incidence: inc,
        }
    }

    fn slender_cp(&self) -> f64 {
        self.sweep / 2.0
    }

    /// Appendix D, equation D5, along the quarter-chord line.
    fn lifting_line_cp(&self) -> f64 {
        let (mut wo, mut tw) = (0.0, 0.0);
        let scale = self.span / 2.0;
        for (n, w) in GAUSS_NODES.iter().zip(GAUSS_WEIGHTS) {
            let off = scale * (n + 1.0);
            let eta = self.body_radius + off;
            let circ = (1.0 - (off / self.span).powi(2)).max(0.0).sqrt();
            let weight = w * circ / (eta * eta);
            tw += weight;
            wo += weight * off;
        }
        if tw <= TINY {
            return self.root_chord / 4.0;
        }
        let qc_sweep = self.sweep + self.tip_chord / 4.0 - self.root_chord / 4.0;
        self.root_chord / 4.0 + (wo / tw) * qc_sweep / self.span
    }

    fn subsonic(&self, mach: f64, fin: f64) -> BodyResult {
        let factor = body_in_fin(self.rs(), fin);
        let beta = (1.0 - mach * mach).max(0.0).sqrt();
        let w = self.chart16(beta * self.aspect_ratio, self.rs());
        BodyResult {
            factor,
            cp: lerp(self.slender_cp(), self.lifting_line_cp(), w),
        }
    }

    fn supersonic(&self, mach: f64, wing_slope: f64, fin: f64) -> BodyResult {
        let slender_factor = body_in_fin(self.rs(), fin);
        let slender = BodyResult {
            factor: slender_factor,
            cp: self.slender_cp(),
        };
        if mach <= 1.0 || wing_slope <= TINY {
            return slender;
        }
        let beta = (mach * mach - 1.0).sqrt();
        let criterion = (1.0 + self.taper()) * self.aspect_ratio * (beta + self.sweep / self.span);
        let low = self.low_aspect(beta, wing_slope, slender_factor);
        if criterion <= PLANAR_CRITERION {
            return low;
        }
        let planar = match self.planar(beta, wing_slope) {
            Some(p) if p.factor.is_finite() && p.cp.is_finite() && p.factor >= 0.0 => p,
            _ => return low,
        };
        if criterion < PLANAR_CRITERION + PLANAR_TRANSITION_WIDTH {
            let f = ((criterion - PLANAR_CRITERION) / PLANAR_TRANSITION_WIDTH).clamp(0.0, 1.0);
            return blend(low, planar, smooth_step(f));
        }
        planar
    }

    fn low_aspect(&self, beta: f64, wing_slope: f64, slender_factor: f64) -> BodyResult {
        let fallback = BodyResult {
            factor: slender_factor,
            cp: self.slender_cp(),
        };
        let boundary_ba =
            PLANAR_CRITERION / (1.0 + self.taper()) - self.aspect_ratio * self.sweep / self.span;
        let boundary_beta = boundary_ba / self.aspect_ratio;
        if boundary_beta <= TINY {
            return self.planar(beta, wing_slope).unwrap_or(fallback);
        }
        let Some(boundary) = self.planar(boundary_beta, wing_slope) else {
            return fallback;
        };
        if !boundary.cp.is_finite() {
            return fallback;
        }
        let x = (beta / boundary_beta).clamp(0.0, 1.0);
        let w = self.chart15(x, self.rs());
        BodyResult {
            factor: slender_factor,
            cp: lerp(self.slender_cp(), boundary.cp, w),
        }
    }

    /// Equations 23/25 and 66/69 integrated over the body, clipped at its end.
    fn planar(&self, beta: f64, wing_slope: f64) -> Option<BodyResult> {
        let d = 2.0 * self.body_radius;
        let eta_end = d.min(self.body_end / beta);
        if eta_end <= TINY {
            return None;
        }
        let mut m = if self.sweep <= EDGE {
            f64::INFINITY
        } else {
            self.span / self.sweep
        };
        let mut beta_m = beta * m;
        if beta_m.is_finite() && (beta_m - 1.0).abs() < BETA_M_LIMIT {
            beta_m = 1.0;
            m = 1.0 / beta;
        }
        let (mut lift, mut moment) = (0.0, 0.0);
        let es = eta_end / 2.0;
        for (ni, wi) in GAUSS_NODES.iter().zip(GAUSS_WEIGHTS) {
            let eta = es * (ni + 1.0);
            let lower = beta * eta;
            let upper = (self.root_chord + lower).min(self.body_end);
            if upper <= lower {
                continue;
            }
            let xs = (upper - lower) / 2.0;
            let xc = (upper + lower) / 2.0;
            let (mut sl, mut sm) = (0.0, 0.0);
            for (nj, wj) in GAUSS_NODES.iter().zip(GAUSS_WEIGHTS) {
                let xi = xc + xs * nj;
                let p = kernel(beta, m, beta_m, eta, xi);
                sl += wj * p;
                sm += wj * xi * p;
            }
            lift += wi * xs * sl;
            moment += wi * xs * sm;
        }
        lift *= es;
        moment *= es;
        if lift <= TINY {
            return Some(BodyResult {
                factor: 0.0,
                cp: 0.0,
            });
        }
        use std::f64::consts::PI;
        let area = self.span * (self.root_chord + self.tip_chord);
        let factor = if beta_m > 1.0 || beta_m.is_infinite() {
            let edge = if beta_m.is_infinite() {
                1.0
            } else {
                beta_m / (beta_m * beta_m - 1.0).sqrt()
            };
            8.0 * edge * lift / (PI * beta * area * wing_slope)
        } else {
            16.0 * beta_m.powf(1.5) * lift / (PI * beta * (beta_m + 1.0) * area * wing_slope)
        };
        Some(BodyResult {
            factor,
            cp: moment / lift,
        })
    }

    fn chart15(&self, x: f64, rs: f64) -> f64 {
        let fam = |sweep: usize| {
            let t = |taper: usize| {
                let r = |radius: usize| {
                    if sweep == 0 && taper == 2 {
                        curve(&C15_RECT_X, &C15_RECT_W[radius], x)
                    } else {
                        let s = (x * C15_RADIUS_SCALE[sweep][taper][radius]).clamp(0.0, 1.0);
                        curve(&C15_GUIDE_X, &C15_GUIDE_W, s)
                    }
                };
                radius_family([r(0), r(1), r(2), r(3)], rs)
            };
            taper_family(t(0), t(1), t(2), self.taper())
        };
        sweep_family(fam(0), fam(1), fam(2), self.le_fraction())
    }

    fn chart16(&self, ba: f64, rs: f64) -> f64 {
        let fam = |sweep: usize| {
            let t = |taper: usize| {
                let c = &C16_W[sweep][taper];
                let r =
                    |radius: usize| curve(&C16_BA, c, ba * C16_RADIUS_SCALE[sweep][taper][radius]);
                radius_family([r(0), r(1), r(2), r(3)], rs)
            };
            taper_family(t(0), t(1), t(2), self.taper())
        };
        sweep_family(fam(0), fam(1), fam(2), self.le_fraction())
    }
}

fn taper_family(zero: f64, half: f64, full: f64, taper: f64) -> f64 {
    if taper <= 0.5 {
        lerp(zero, half, 2.0 * taper)
    } else {
        lerp(half, full, 2.0 * taper - 1.0)
    }
}

fn sweep_family(no_le: f64, no_mid: f64, no_te: f64, le_fraction: f64) -> f64 {
    if le_fraction <= 0.5 {
        lerp(no_le, no_mid, 2.0 * le_fraction)
    } else {
        lerp(no_mid, no_te, 2.0 * le_fraction - 1.0)
    }
}

fn kernel(beta: f64, m: f64, beta_m: f64, eta: f64, xi: f64) -> f64 {
    if beta_m.is_infinite() {
        return (beta * eta / xi).clamp(-1.0, 1.0).acos();
    }
    if beta_m > 1.0 {
        return ((xi / beta + beta_m * eta) / (eta + m * xi))
            .clamp(-1.0, 1.0)
            .acos();
    }
    ((xi / beta - eta) / (eta + m * xi)).max(0.0).sqrt()
}

/// The scalar factor OpenRocket 26 falls back on outside the charts (and
/// past the linear range): (1 + τ)² subsonic, fading to 1 + τ by Mach 1.5.
pub fn fallback_factor(tau: f64, mach: f64) -> f64 {
    let k = 1.0 + tau;
    if mach <= SUBSONIC_MACH {
        k * k
    } else if mach >= SUPERSONIC_MACH {
        k
    } else {
        k + (SUPERSONIC_MACH - mach) / (SUPERSONIC_MACH - SUBSONIC_MACH) * tau * k
    }
}

/// Weight of the NACA model against the fallback: 1 up to 10° angle of
/// attack, fading smoothly to 0 at the 20° stall angle.
pub fn applicability_weight(aoa: f64) -> f64 {
    let (lin, stall) = (10f64.to_radians(), 20f64.to_radians());
    if !aoa.is_finite() || !(0.0..stall).contains(&aoa) {
        return 0.0;
    }
    if aoa <= lin {
        return 1.0;
    }
    1.0 - smooth_step((aoa - lin) / (stall - lin))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slender_limits() {
        // No body: no interference. Equations 14 and 21 sum to (1 + τ)².
        assert_eq!(fin_in_body(0.0), 1.0);
        for tau in [0.1, 0.3, 0.5, 0.8] {
            let k = fin_in_body(tau);
            assert!((k + body_in_fin(tau, k) - (1.0 + tau).powi(2)).abs() < 1e-12);
            assert!(k > 1.0 && k < 2.0);
        }
        // Closed form of equation 14 at r/s = 0.2 (Pitts, Nielsen and Kaattari).
        assert!(
            (fin_in_body(0.2) - 1.161_638_67).abs() < 1e-8,
            "{}",
            fin_in_body(0.2)
        );
        assert!((incidence(0.0) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn body_cp_regimes_are_continuous() {
        let f = FinBody {
            body_radius: 0.05,
            span: 0.1,
            root_chord: 0.15,
            tip_chord: 0.075,
            sweep: 0.06,
            aspect_ratio: 2.0 * 0.1 * 0.1 / (0.1 * 0.1125),
            body_end: 0.3,
        };
        assert!(f.applicable());
        let slope = 2.0;
        let mut prev: Option<Factors> = None;
        let mut m = 0.1;
        while m < 3.0 {
            let x = f.factors(m, slope);
            assert!(x.body.is_finite() && x.body_cp.is_finite(), "M{m}: {x:?}");
            assert!(x.body_cp > -0.05 && x.body_cp < 0.35, "M{m}: {x:?}");
            if let Some(p) = prev {
                assert!(
                    (x.body - p.body).abs() < 0.08,
                    "jump at M{m}: {p:?} → {x:?}"
                );
                assert!((x.body_cp - p.body_cp).abs() < 0.02, "CP jump at M{m}");
            }
            prev = Some(x);
            m += 0.01;
        }
    }
}
