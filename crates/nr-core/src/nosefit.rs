//! The OpenRocket nose shape closest to a measured profile, such as one
//! taken from a CAD model: shape, shape parameter, length and base radius,
//! with any shoulder behind the base.

use crate::shapes;
use serde::Serialize;

/// A shape the fit tries, with the range of its parameter.
const SHAPES: [(&str, f64, f64); 6] = [
    ("conical", 0.0, 0.0),
    ("ogive", 0.0, 1.0),
    ("ellipsoid", 0.0, 0.0),
    ("power", 0.05, 1.0),
    ("parabolic", 0.0, 1.0),
    ("haack", 0.0, 1.0 / 3.0),
];

#[derive(Debug, Clone, Serialize)]
pub struct NoseFit {
    pub shape: String,
    pub parameter: f64,
    /// m, tip to base (the shoulder not included).
    pub length: f64,
    pub radius: f64,
    /// RMS and largest difference in radius from the measured profile, m.
    pub rms: f64,
    pub max_error: f64,
    /// Shoulder behind the base, when the profile steps in there: length
    /// and radius, m.
    pub shoulder: Option<[f64; 2]>,
    /// How close the other shapes came, best first: (shape, parameter, RMS).
    pub others: Vec<(String, f64, f64)>,
    /// The fitted profile, (distance from the tip, radius) in m, for drawing.
    pub curve: Vec<[f64; 2]>,
}

fn errors(shape: &str, param: f64, pts: &[[f64; 2]], length: f64, radius: f64) -> (f64, f64) {
    let mut sum = 0.0;
    let mut max: f64 = 0.0;
    for &[x, r] in pts {
        let e = shapes::radius(shape, x, radius, length, param) - r;
        sum += e * e;
        max = max.max(e.abs());
    }
    ((sum / pts.len() as f64).sqrt(), max)
}

/// Fits `profile`: (distance from the tip, radius) in m, in any order, with
/// the tip at 0.
pub fn fit(profile: &[[f64; 2]]) -> Option<NoseFit> {
    let mut pts: Vec<[f64; 2]> = profile
        .iter()
        .copied()
        .filter(|p| p[0].is_finite() && p[1].is_finite())
        .collect();
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]));
    pts.retain(|p| p[0] >= 0.0);
    let rmax = pts.iter().map(|p| p[1]).fold(0.0, f64::max);
    let total = pts.last()?[0];
    if rmax <= 0.0 || total <= 0.0 || pts.len() < 4 {
        return None;
    }
    // The base is the last point at full radius; behind it is a shoulder.
    let base = pts
        .iter()
        .rposition(|p| p[1] >= 0.99 * rmax)
        .unwrap_or(pts.len() - 1);
    let length = pts[base][0];
    let behind: Vec<f64> = pts[base + 1..].iter().map(|p| p[1]).collect();
    let shoulder = (total - length > 0.02 * length && !behind.is_empty()).then(|| {
        let mut r = behind.clone();
        r.sort_by(f64::total_cmp);
        [total - length, r[r.len() / 2]]
    });
    let body: Vec<[f64; 2]> = pts[..=base].to_vec();
    if length <= 0.0 {
        return None;
    }
    let mut results: Vec<(String, f64, f64, f64)> = Vec::new();
    for (shape, lo, hi) in SHAPES {
        let score = |p: f64| errors(shape, p, &body, length, rmax).0;
        let (mut best_p, mut best) = (lo, score(lo));
        if hi > lo {
            let n = 100;
            for i in 1..=n {
                let p = lo + (hi - lo) * i as f64 / n as f64;
                let s = score(p);
                if s < best {
                    (best_p, best) = (p, s);
                }
            }
            // Golden-section refinement around the best grid point.
            let step = (hi - lo) / 100.0;
            let (mut a, mut b) = ((best_p - step).max(lo), (best_p + step).min(hi));
            let g = 0.5 * (5f64.sqrt() - 1.0);
            for _ in 0..40 {
                let (c, d) = (b - g * (b - a), a + g * (b - a));
                if score(c) < score(d) {
                    b = d;
                } else {
                    a = c;
                }
            }
            let p = 0.5 * (a + b);
            if score(p) < best {
                (best_p, best) = (p, score(p));
            }
        }
        let max = errors(shape, best_p, &body, length, rmax).1;
        results.push((shape.to_string(), best_p, best, max));
    }
    results.sort_by(|a, b| a.2.total_cmp(&b.2));
    let (shape, parameter, rms, max_error) = results[0].clone();
    let curve = (0..=60)
        .map(|i| {
            let x = length * i as f64 / 60.0;
            [x, shapes::radius(&shape, x, rmax, length, parameter)]
        })
        .collect();
    Some(NoseFit {
        curve,
        shape,
        parameter,
        length,
        radius: rmax,
        rms,
        max_error,
        shoulder,
        others: results[1..]
            .iter()
            .map(|r| (r.0.clone(), r.1, r.2))
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(shape: &str, param: f64, length: f64, radius: f64) -> Vec<[f64; 2]> {
        (0..=80)
            .map(|i| {
                let x = length * i as f64 / 80.0;
                [x, shapes::radius(shape, x, radius, length, param)]
            })
            .collect()
    }

    #[test]
    fn recovers_each_shape_and_parameter() {
        for (shape, param) in [
            ("conical", 0.0),
            ("ogive", 1.0),
            ("ogive", 0.5),
            ("ellipsoid", 0.0),
            ("power", 0.5),
            ("parabolic", 0.75),
            ("haack", 0.0),
            ("haack", 1.0 / 3.0),
        ] {
            let f = fit(&sample(shape, param, 0.2, 0.03)).unwrap();
            assert_eq!(f.shape, shape, "{shape} {param}: got {f:?}");
            assert!((f.parameter - param).abs() < 0.01, "{shape}: {f:?}");
            assert!((f.length - 0.2).abs() < 1e-9 && (f.radius - 0.03).abs() < 1e-9);
            assert!(f.rms < 1e-5, "{shape}: {f:?}");
            assert!(f.shoulder.is_none());
        }
    }

    #[test]
    fn finds_the_shoulder_behind_the_base() {
        let mut p = sample("ogive", 1.0, 0.15, 0.025);
        p.push([0.15 + 0.0005, 0.024]);
        p.push([0.15 + 0.03, 0.024]);
        let f = fit(&p).unwrap();
        assert_eq!(f.shape, "ogive");
        let [l, r] = f.shoulder.unwrap();
        assert!((l - 0.03).abs() < 1e-9 && (r - 0.024).abs() < 1e-9, "{f:?}");
    }
}
