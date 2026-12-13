//! Zero-lift drag of the whole rocket: skin friction, pressure (fore-body,
//! fin edges, protuberances) and base drag, as OpenRocket 23.09 computes it
//! (Niskanen 2009, chapter 3.4, after Barrowman and Hoerner), plus the
//! designer's drag overrides.
//!
//! Coefficients are referred to the same area as [`crate::aero`]: the
//! largest body cross-section.

use crate::aero::{fin_geometry, fin_points};
use crate::design::{Component, Design, Geometry};
use std::f64::consts::PI;

const GAMMA: f64 = 1.4;

/// Drag coefficients of the rocket, all on the reference area.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Drag {
    pub friction: f64,
    pub pressure: f64,
    pub base: f64,
    /// Sum of the designer's overrides.
    pub overridden: f64,
}

impl Drag {
    pub fn total(&self) -> f64 {
        self.friction + self.pressure + self.base + self.overridden
    }
}

/// Kinematic viscosity of air as OpenRocket models it (a linear fit of
/// dynamic viscosity in temperature over the ideal-gas density), m²/s.
pub fn kinematic_viscosity(temperature: f64, pressure: f64) -> f64 {
    (3.7291e-06 + 4.9944e-08 * temperature) / (pressure / (287.053 * temperature))
}

/// Roughness height of an OpenRocket surface finish, m.
pub fn roughness(finish: Option<&str>) -> f64 {
    match finish.unwrap_or("normal") {
        "rough" => 500e-6,
        "roughunfinished" => 250e-6,
        "unfinished" => 150e-6,
        "smooth" => 20e-6,
        "optimum" => 5e-6,
        "polished" => 2e-6,
        "finishpolished" => 0.5e-6,
        "mirror" => 0.0,
        _ => 60e-6,
    }
}

/// Pressure coefficient behind a blunt face (Hoerner).
pub fn stagnation_cd(m: f64) -> f64 {
    let p = if m <= 1.0 {
        1.0 + m * m / 4.0 + m.powi(4) / 40.0
    } else {
        1.84 - 0.76 / (m * m) + 0.166 / m.powi(4) + 0.035 / m.powi(6)
    };
    0.85 * p
}

/// Base pressure coefficient (Hoerner).
pub fn base_cd(m: f64) -> f64 {
    if m <= 1.0 {
        0.12 + 0.13 * m * m
    } else {
        0.25 / m
    }
}

/// Axial drag coefficient from the zero-lift total at angle of attack `aoa`:
/// rising to 1.3× at 17° and falling to zero side-on (OpenRocket's fit).
pub fn axial_cd(aoa: f64, cd: f64) -> f64 {
    let a0 = aoa.clamp(0.0, PI);
    let a = if a0 > PI / 2.0 { PI - a0 } else { a0 };
    let s = 17f64.to_radians();
    let mul = if a < s {
        hermite(a, 0.0, s, 1.0, 1.3, 0.0, 0.0)
    } else {
        // Quartic with p(s)=1.3, p'(s)=0, p(π/2)=p'(π/2)=p''(π/2)=0:
        // p = k (x − π/2)³ (x − x0).
        let h = PI / 2.0;
        // p'(s) = 0 → 3(s − x0) + (s − h) = 0.
        let x0 = s + (s - h) / 3.0;
        let k = 1.3 / ((s - h).powi(3) * (s - x0));
        k * (a - h).powi(3) * (a - x0)
    };
    if a0 < PI / 2.0 {
        mul * cd
    } else {
        -mul * cd
    }
}

/// Cubic through (x0, y0), (x1, y1) with slopes d0, d1.
fn hermite(x: f64, x0: f64, x1: f64, y0: f64, y1: f64, d0: f64, d1: f64) -> f64 {
    let h = x1 - x0;
    let t = (x - x0) / h;
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * y0
        + (t3 - 2.0 * t2 + t) * h * d0
        + (-2.0 * t3 + 3.0 * t2) * y1
        + (t3 - t2) * h * d1
}

/// Piecewise-linear table, held constant beyond its ends.
#[derive(Debug, Clone, Default)]
struct Table(Vec<(f64, f64)>);

impl Table {
    fn new(x: &[f64], y: &[f64]) -> Self {
        let mut t = Table::default();
        for (a, b) in x.iter().zip(y) {
            t.add(*a, *b);
        }
        t
    }
    fn add(&mut self, x: f64, y: f64) {
        match self.0.binary_search_by(|p| p.0.total_cmp(&x)) {
            Ok(i) => self.0[i].1 = y,
            Err(i) => self.0.insert(i, (x, y)),
        }
    }
    fn xs(&self) -> Vec<f64> {
        self.0.iter().map(|p| p.0).collect()
    }
    fn at(&self, x: f64) -> f64 {
        let v = &self.0;
        if x <= v[0].0 {
            return v[0].1;
        }
        if x >= v[v.len() - 1].0 {
            return v[v.len() - 1].1;
        }
        let i = v.partition_point(|p| p.0 <= x);
        let ((x1, y1), (x2, y2)) = (v[i - 1], v[i]);
        y1 + (y2 - y1) * (x - x1) / (x2 - x1)
    }
}

/// Fineness-ratio-3 nose pressure drag from free flight (NASA TR R-100).
fn nose_table(name: &str) -> Table {
    match name {
        "ellipsoid" => Table::new(
            &[1.2, 1.25, 1.3, 1.4, 1.6, 2.0, 2.4],
            &[0.110, 0.128, 0.140, 0.148, 0.152, 0.159, 0.162],
        ),
        "x14" => Table::new(
            &[1.2, 1.3, 1.4, 1.6, 1.8, 2.2, 2.6, 3.0, 3.6],
            &[
                0.140, 0.156, 0.169, 0.192, 0.206, 0.227, 0.241, 0.249, 0.252,
            ],
        ),
        "x12" => Table::new(
            &[0.925, 0.95, 1.0, 1.05, 1.1, 1.2, 1.3, 1.7, 2.0],
            &[0.0, 0.014, 0.050, 0.060, 0.059, 0.081, 0.084, 0.085, 0.078],
        ),
        "x34" => Table::new(
            &[0.8, 0.9, 1.0, 1.06, 1.2, 1.4, 1.6, 2.0, 2.8, 3.4],
            &[
                0.0, 0.015, 0.078, 0.121, 0.110, 0.098, 0.090, 0.084, 0.078, 0.074,
            ],
        ),
        "vonkarman" => Table::new(
            &[0.9, 0.95, 1.0, 1.05, 1.1, 1.2, 1.4, 1.6, 2.0, 3.0],
            &[
                0.0, 0.010, 0.027, 0.055, 0.070, 0.081, 0.095, 0.097, 0.091, 0.083,
            ],
        ),
        "lvhaack" => Table::new(
            &[0.9, 0.95, 1.0, 1.05, 1.1, 1.2, 1.4, 1.6, 2.0],
            &[0.0, 0.010, 0.024, 0.066, 0.084, 0.100, 0.114, 0.117, 0.113],
        ),
        "parabolic" => Table::new(
            &[0.95, 0.975, 1.0, 1.05, 1.1, 1.2, 1.4, 1.7],
            &[0.0, 0.016, 0.041, 0.092, 0.109, 0.119, 0.113, 0.108],
        ),
        "parabolic12" => Table::new(
            &[0.8, 0.9, 0.95, 1.0, 1.05, 1.1, 1.3, 1.5, 1.8],
            &[0.0, 0.016, 0.042, 0.100, 0.126, 0.125, 0.100, 0.090, 0.088],
        ),
        "parabolic34" => Table::new(
            &[0.9, 0.95, 1.0, 1.05, 1.1, 1.2, 1.4, 1.7],
            &[0.0, 0.023, 0.073, 0.098, 0.107, 0.106, 0.089, 0.082],
        ),
        _ => {
            // Blunt body.
            let mut t = Table::default();
            let mut m = 0.0;
            while m < 3.0 {
                t.add(m, stagnation_cd(m));
                m += 0.05;
            }
            t
        }
    }
}

/// Conical (param 0) and ogive pressure drag above Mach 1.
fn ogive_table(param: f64, sinphi: f64) -> Table {
    let mut t = Table::default();
    let cd1 = sinphi;
    let cd13 = 2.1 * sinphi * sinphi + 0.6019 * sinphi;
    let d1 = 4.0 / (GAMMA + 1.0) * (1.0 - 0.5 * cd1);
    let d13 = -1.1341 * sinphi;
    let mul = 0.72 * (param - 0.5).powi(2) + 0.82;
    let mut m = 1.0;
    while m < 1.3001 {
        t.add(m, mul * hermite(m, 1.0, 1.3, cd1, cd13, d1, d13));
        m += 0.02;
    }
    let mut m = 1.32;
    while m < 4.0 {
        t.add(
            m,
            mul * (2.1 * sinphi * sinphi + 0.5 * sinphi / (m * m - 1.0).max(0.0).sqrt()),
        );
        m += 0.02;
    }
    t
}

/// Pressure drag coefficient (on its own frontal area) of a nose or
/// shoulder of `shape` with parameter `param`, fineness `fineness` and
/// aft-end slope `sinphi`, at Mach `m`.
fn nose_cd(shape: &str, param: f64, fineness: f64, sinphi: f64, m: f64) -> f64 {
    let cone = |f: f64| 1.0 / (1.0 + 4.0 * f * f).sqrt();
    let blunt = nose_table("blunt");
    let (int1, int2, p) = match shape {
        "conical" => (ogive_table(0.0, sinphi), None, 0.0),
        "ogive" => (ogive_table(param, sinphi), None, 0.0),
        "ellipsoid" => (nose_table("ellipsoid"), None, 0.0),
        "power" => {
            if param <= 0.25 {
                (blunt.clone(), Some(nose_table("x14")), param * 4.0)
            } else if param <= 0.5 {
                (
                    nose_table("x14"),
                    Some(nose_table("x12")),
                    (param - 0.25) * 4.0,
                )
            } else if param <= 0.75 {
                (
                    nose_table("x12"),
                    Some(nose_table("x34")),
                    (param - 0.5) * 4.0,
                )
            } else {
                (
                    nose_table("x34"),
                    Some(ogive_table(0.0, cone(fineness))),
                    (param - 0.75) * 4.0,
                )
            }
        }
        "parabolic" => {
            if param <= 0.5 {
                (
                    ogive_table(0.0, cone(fineness)),
                    Some(nose_table("parabolic12")),
                    param * 2.0,
                )
            } else if param <= 0.75 {
                (
                    nose_table("parabolic12"),
                    Some(nose_table("parabolic34")),
                    (param - 0.5) * 4.0,
                )
            } else {
                (
                    nose_table("parabolic34"),
                    Some(nose_table("parabolic")),
                    (param - 0.75) * 4.0,
                )
            }
        }
        "haack" => (
            nose_table("vonkarman"),
            Some(nose_table("lvhaack")),
            (param * 3.0).min(1.0),
        ),
        _ => (ogive_table(0.0, sinphi), None, 0.0),
    };
    let direct = matches!(shape, "conical" | "ogive");
    let mut t = if direct {
        int1.clone()
    } else {
        Table::default()
    };
    if !direct {
        // Blend the bounding fineness-3 curves, then scale to this fineness.
        let base = match &int2 {
            Some(b) => {
                let mut mix = Table::default();
                for x in int1.xs().into_iter().chain(b.xs()) {
                    mix.add(x, p * b.at(x) + (1.0 - p) * int1.at(x));
                }
                mix
            }
            None => int1.clone(),
        };
        let log4 = (fineness + 1.0).ln() / 4f64.ln();
        for x in base.xs() {
            let stag = blunt.at(x);
            t.add(x, stag * (base.at(x) / stag).powf(log4));
        }
    }
    // Fill the subsonic range with Cd = a M^b + Cd(0).
    let min = t.0[0].0;
    let min_value = t.at(min);
    if min_value >= 0.001 {
        let cd0 = 0.8 * sinphi * sinphi;
        let deriv = (t.at(min + 0.01) - min_value) / 0.01;
        if cd0 < min_value - 0.01 && deriv > 0.01 {
            let b = min * deriv / (min_value - cd0);
            let a = (min_value - cd0) / min.powf(b);
            let mut x = 0.0;
            while x < min {
                t.add(x, a * x.powf(b) + cd0);
                x += 0.05;
            }
        }
    }
    t.at(m)
}

/// Fore and aft radius of an in-line body part (a zero-length part is a
/// disc at its larger radius).
fn end_radii(c: &Component) -> Option<(f64, f64)> {
    let f = c.geometry.radius_at(0.0, c.length)?;
    let a = c.geometry.radius_at(c.length, c.length)?;
    Some(if c.length > 0.0 {
        (f, a)
    } else {
        (f.max(a), f.max(a))
    })
}

fn is_body(c: &Component) -> bool {
    matches!(c.kind.as_str(), "nosecone" | "transition" | "bodytube")
}

/// Whether a part, or an ancestor that covers its sub-parts, has a drag
/// override.
fn overridden(design: &Design, ci: usize) -> bool {
    let c = &design.components[ci];
    if c.cd_override.is_some() {
        return true;
    }
    let mut p = c.parent;
    while let Some(i) = p {
        let a = &design.components[i];
        if a.cd_override.is_some() && a.cd_override_children {
            return true;
        }
        p = a.parent;
    }
    false
}

fn ancestor_overridden(design: &Design, ci: usize) -> bool {
    let mut p = design.components[ci].parent;
    while let Some(i) = p {
        let a = &design.components[i];
        if a.cd_override.is_some() && a.cd_override_children {
            return true;
        }
        p = a.parent;
    }
    false
}

/// Product of the instance counts of the pod sets and side boosters around
/// a part.
fn pod_copies(design: &Design, mut ci: usize) -> f64 {
    let mut m = 1.0;
    while let Some(p) = design.components[ci].parent {
        let c = &design.components[p];
        if matches!(c.kind.as_str(), "podset" | "parallelstage") {
            m *= c.instances.max(1) as f64;
        }
        ci = p;
    }
    m
}

/// Wetted area of a body part, m².
fn wet_area(c: &Component) -> f64 {
    let n = 200;
    let dx = c.length / n as f64;
    (0..n)
        .map(|i| {
            let r0 = c.geometry.radius_at(i as f64 * dx, c.length).unwrap_or(0.0);
            let r1 = c
                .geometry
                .radius_at((i + 1) as f64 * dx, c.length)
                .unwrap_or(0.0);
            PI * (r0 + r1) * (r1 - r0).hypot(dx)
        })
        .sum()
}

/// Shape name and parameter of a nose or transition.
fn shape_of(c: &Component) -> (&str, f64) {
    match &c.geometry {
        Geometry::NoseCone {
            shape,
            shape_parameter,
            ..
        } => (shape.as_str(), *shape_parameter),
        Geometry::Transition { shape, .. } => (shape.as_str(), 1.0),
        _ => ("conical", 0.0),
    }
}

/// Zero-lift drag of the parts of stages in `active` (all when empty) at
/// Mach `mach`, airspeed `speed` (m/s) and kinematic viscosity `nu` (m²/s).
pub fn drag(design: &Design, mach: f64, speed: f64, nu: f64, active: &[usize]) -> Drag {
    let r_ref = design.max_radius();
    let a_ref = PI * r_ref * r_ref;
    if a_ref <= 0.0 {
        return Drag::default();
    }
    let is_active = |c: &Component| active.is_empty() || active.contains(&c.stage);
    let parts: Vec<usize> = design
        .components
        .iter()
        .enumerate()
        .filter(|(_, c)| is_active(c))
        .map(|(i, _)| i)
        .collect();

    // Aerodynamic length: the extent of the outside parts.
    let (mut x_min, mut x_max) = (f64::INFINITY, f64::NEG_INFINITY);
    for &i in &parts {
        let c = &design.components[i];
        match &c.geometry {
            // A swept fin's tip can reach past its root.
            Geometry::FinSet { shape, .. } => {
                for [x, _] in fin_points(shape) {
                    x_min = x_min.min(c.x + x);
                    x_max = x_max.max(c.x + x);
                }
            }
            _ if is_body(c) || matches!(c.geometry, Geometry::TubeFinSet { .. }) => {
                x_min = x_min.min(c.x);
                x_max = x_max.max(c.x + c.length);
            }
            _ => {}
        }
    }
    let length = (x_max - x_min).max(1e-6);
    let re = speed * length / nu;

    // Turbulent skin friction with compressibility (OpenRocket's default:
    // no perfect finish).
    let mut cf = if re < 1e4 {
        1.48e-2
    } else {
        1.0 / (1.5 * re.ln() - 5.6).powi(2)
    };
    let c1 = if mach < 1.1 {
        1.0 - 0.1 * mach * mach
    } else {
        1.0
    };
    let c2 = if mach > 0.9 {
        1.0 / (1.0 + 0.15 * mach * mach).powf(0.58)
    } else {
        1.0
    };
    cf *= blend(mach, c1, c2);
    let rough_corr = if mach < 0.9 {
        1.0 - 0.1 * mach * mach
    } else if mach > 1.1 {
        1.0 / (1.0 + 0.18 * mach * mach)
    } else {
        blend(mach, 1.0 - 0.1 * 0.81, 1.0 / (1.0 + 0.18 * 1.21))
    };
    let part_cf = |c: &Component| {
        let limited = 0.032 * (roughness(c.finish.as_deref()) / length).powf(0.2) * rough_corr;
        cf.max(limited)
    };
    let stag = stagnation_cd(mach);
    let base = base_cd(mach);

    // In-line bodies, in order, grouped by the assembly they sit in.
    let neighbours = |i: usize| {
        let c = &design.components[i];
        let line: Vec<usize> = design
            .components
            .iter()
            .enumerate()
            .filter(|(_, o)| is_body(o) && o.parent == c.parent)
            .map(|(j, _)| j)
            .collect();
        let k = line.iter().position(|&j| j == i).unwrap();
        let pick = |j: Option<&usize>| {
            j.map(|&j| &design.components[j])
                .filter(|o| is_active(o))
                .and_then(end_radii)
        };
        (
            pick(k.checked_sub(1).and_then(|k| line.get(k))),
            pick(line.get(k + 1)),
        )
    };

    let mut d = Drag::default();
    let (mut body_friction, mut max_r) = (0.0, 0.0f64);
    let (mut bx_min, mut bx_max) = (f64::INFINITY, f64::NEG_INFINITY);
    for &i in &parts {
        let c = &design.components[i];
        let copies = pod_copies(design, i);
        if let Some(cd) = c.cd_override {
            if !ancestor_overridden(design, i) {
                d.overridden += cd * copies * c.instances.max(1) as f64;
            }
        }
        if overridden(design, i) {
            continue;
        }
        let ccf = part_cf(c);
        if is_body(c) {
            let Some((rf, ra)) = end_radii(c) else {
                continue;
            };
            body_friction += copies * ccf * wet_area(c) / a_ref;
            bx_min = bx_min.min(c.x);
            bx_max = bx_max.max(c.x + c.length);
            max_r = max_r.max(rf.max(ra));
            let frontal = PI * (rf * rf - ra * ra).abs();
            // Pressure drag of the part itself.
            let mut p = if (rf - ra).abs() < 1e-9 {
                0.0
            } else if c.length < 0.001 {
                (if rf < ra { stag } else { base }) * frontal / a_ref
            } else {
                let fineness = c.length / (2.0 * (ra - rf).abs());
                if ra < rf {
                    // Boat tail, from base drag.
                    if fineness >= 3.0 {
                        0.0
                    } else {
                        let cd = base * frontal / a_ref;
                        if fineness <= 1.0 {
                            cd
                        } else {
                            cd * (3.0 - fineness) / 2.0
                        }
                    }
                } else {
                    let r = c
                        .geometry
                        .radius_at(0.99 * c.length, c.length)
                        .unwrap_or(ra);
                    let sinphi = (ra - r) / (ra - r).hypot(0.01 * c.length);
                    let (shape, param) = shape_of(c);
                    nose_cd(shape, param, fineness, sinphi, mach) * frontal / a_ref
                }
            };
            let (prev, next) = neighbours(i);
            // Step up from the part ahead.
            let prev_r = prev.map_or(0.0, |p| p.1);
            if prev_r < rf {
                p += stag * PI * (rf * rf - prev_r * prev_r) / a_ref;
            }
            d.pressure += copies * p;
            // Base behind a step down.
            let next_r = next.map_or(0.0, |n| n.0);
            if next_r < ra {
                d.base += copies * base * PI * (ra * ra - next_r * next_r) / a_ref;
            }
            continue;
        }
        match &c.geometry {
            Geometry::FinSet {
                count,
                shape,
                thickness,
                cross_section,
                ..
            } => {
                let g = fin_geometry(shape);
                if g.area < 1e-12 {
                    continue;
                }
                let n = copies * *count as f64;
                let mac = if g.mac_length > 0.0 {
                    g.mac_length
                } else {
                    1.0
                };
                d.friction += n * ccf * (1.0 + 2.0 * thickness / mac) * 2.0 * g.area / a_ref;
                let fore = match cross_section.as_str() {
                    "square" => stag,
                    _ => {
                        if mach < 0.9 {
                            (1.0 - mach * mach).powf(-0.417) - 1.0
                        } else if mach < 1.0 {
                            1.0 - 1.785 * (mach - 0.9)
                        } else {
                            1.214 - 0.502 / (mach * mach) + 0.1095 / mach.powi(4)
                        }
                    }
                };
                let mut cd = fore * g.cos_gamma_lead * g.cos_gamma_lead;
                cd += match cross_section.as_str() {
                    "square" => base,
                    "rounded" => base / 2.0,
                    _ => 0.0,
                };
                d.pressure += n * cd * g.span * thickness / a_ref;
            }
            Geometry::TubeFinSet {
                count,
                outer_radius,
                thickness,
            } => {
                let n = copies * *count as f64;
                let body_r = c
                    .parent
                    .and_then(|p| {
                        let b = &design.components[p];
                        b.geometry.radius_at(c.x - b.x, b.length)
                    })
                    .unwrap_or(0.0);
                let ro = *outer_radius;
                let ri = (ro - thickness).max(0.0);
                let dd = ((body_r + ro).powi(2) - ro * ro).max(0.0).sqrt();
                let theta1 = (ro / (ro + body_r)).acos();
                let theta2 = PI / 2.0 - theta1;
                let interstice = dd * ro - ro * ro * theta1 - body_r * body_r * theta2;
                let wetted = c.length * 2.0 * (PI - theta1) * ro - c.length * 2.0 * theta2 * body_r;
                d.friction += n * ccf * wetted / a_ref;
                d.pressure += n
                    * (tube_cd(c, ro, ri, mach, speed, nu, stag, base, a_ref)
                        + (stag + base) * interstice / a_ref);
            }
            Geometry::Tube {
                outer_radius,
                thickness,
            } if c.kind == "launchlug" => {
                let ri = (outer_radius - thickness).max(0.0);
                d.pressure += copies
                    * c.instances.max(1) as f64
                    * tube_cd(c, *outer_radius, ri, mach, speed, nu, stag, base, a_ref);
            }
            Geometry::RailButton {
                outer_diameter,
                inner_diameter,
                height,
                inner_height,
            } => {
                let area =
                    height * outer_diameter - (outer_diameter - inner_diameter) * inner_height;
                let n = c.instances.max(1);
                let mut sum = 0.0;
                if mach > 1e-9 {
                    for k in 0..n {
                        let x = c.x + k as f64 * c.instance_separation;
                        let rex = speed * x / nu;
                        let del = 0.37 * x / rex.powf(0.2);
                        let m = if *height > del {
                            (height - 0.5 * del) * mach / height
                        } else {
                            (height / 2.0) / del * mach
                        };
                        sum += button_cd(m) * m * m / (mach * mach);
                    }
                    sum /= n as f64;
                } else {
                    sum = 8.786395072609939e-4;
                }
                d.pressure += copies * n as f64 * sum * stag * area / a_ref;
            }
            _ => {}
        }
    }
    // Body friction, corrected for the body's fineness.
    if max_r > 0.0 {
        let fb = (bx_max - bx_min + 0.0001) / max_r;
        d.friction += (1.0 + 1.0 / (2.0 * fb)) * body_friction;
    }
    d
}

/// Linear blend from `below` (M ≤ 0.9) to `above` (M ≥ 1.1).
fn blend(m: f64, below: f64, above: f64) -> f64 {
    if m < 0.9 {
        below
    } else if m < 1.1 {
        above * (m - 0.9) / 0.2 + below * (1.1 - m) / 0.2
    } else {
        above
    }
}

/// Cylinder drag across the flow (Gowen and Perkins, NACA TN 2960).
fn button_cd(m: f64) -> f64 {
    let x = [0.0, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 1.0, 1.6, 2.0, 2.8, 100.0];
    let y = [
        1.2, 1.22, 1.25, 1.3, 1.4, 1.5, 1.6, 2.1, 1.5, 1.45, 1.33, 1.33,
    ];
    Table::new(&x, &y).at(m)
}

/// Drag of an open tube end-on: internal pipe friction (Swamee–Jain,
/// Darcy–Weisbach) plus its annulus face.
#[allow(clippy::too_many_arguments)]
fn tube_cd(
    c: &Component,
    ro: f64,
    ri: f64,
    mach: f64,
    speed: f64,
    nu: f64,
    stag: f64,
    base: f64,
    a_ref: f64,
) -> f64 {
    if speed < 1e-9 {
        return 0.0;
    }
    let inner = PI * ri * ri;
    let frontal = PI * ro * ro - inner;
    let mut tube = 0.0;
    if inner > 1e-12 {
        let dia = 2.0 * ri;
        let re = speed * dia / nu;
        let eps = roughness(c.finish.as_deref());
        let mut f = 0.25 / (eps / (3.7 * dia) + 5.74 / re.powf(0.9)).log10().powi(2);
        if mach > 1.0 {
            f /= (mach * mach - 1.0).sqrt();
        }
        // Δp / q over the length, as a coefficient on the bore.
        tube = f * c.length / dia;
    }
    (tube * inner + 0.7 * (stag + base) * frontal) / a_ref
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axial_multiplier_shape() {
        assert!((axial_cd(0.0, 1.0) - 1.0).abs() < 1e-12);
        assert!((axial_cd(17f64.to_radians(), 1.0) - 1.3).abs() < 1e-9);
        assert!(axial_cd(PI / 2.0, 1.0).abs() < 1e-9);
        assert!(axial_cd(PI, 1.0) < 0.0);
    }

    #[test]
    fn blunt_coefficients() {
        // Hoerner: 0.85 at rest, base 0.12.
        assert!((stagnation_cd(0.0) - 0.85).abs() < 1e-12);
        assert!((base_cd(0.0) - 0.12).abs() < 1e-12);
        // Continuous through Mach 1.
        assert!((base_cd(1.0) - 0.25).abs() < 1e-12);
    }
}
