//! Nose cone and transition profiles.
//!
//! Radius formulas ported from OpenRocket's `Transition.Shape`
//! (GPL-3.0, © OpenRocket contributors), so profiles match OpenRocket
//! exactly.

/// Radius at distance `x` from the narrow (fore) end of a shape of `length`
/// whose wide end has `radius`, with OpenRocket's shape parameter.
pub fn radius(shape: &str, x: f64, radius: f64, length: f64, param: f64) -> f64 {
    let x = x.clamp(0.0, length);
    let sq = |v: f64| v.max(0.0).sqrt();
    match shape {
        "conical" => radius * x / length,
        "ogive" => {
            let (mut x, mut length) = (x, length);
            if length < radius {
                x = x * radius / length;
                length = radius;
            }
            if param < 0.0001 {
                return radius * x / length;
            }
            let r = sq((length * length + radius * radius)
                * (((2.0 - param) * length).powi(2) + (param * radius).powi(2))
                / (4.0 * (param * radius).powi(2)));
            let l = length / param;
            let y0 = sq(r * r - l * l);
            sq(r * r - (l - x) * (l - x)) - y0
        }
        "ellipsoid" => {
            let x = x * radius / length;
            sq(2.0 * radius * x - x * x)
        }
        "power" => {
            if param <= 0.00001 {
                if x <= 0.00001 {
                    0.0
                } else {
                    radius
                }
            } else {
                radius * (x / length).powf(param)
            }
        }
        "parabolic" => radius * ((2.0 * x / length - param * (x / length).powi(2)) / (2.0 - param)),
        "haack" => {
            let theta = (1.0 - 2.0 * x / length).clamp(-1.0, 1.0).acos();
            radius
                * sq(
                    (theta - (2.0 * theta).sin() / 2.0 + param * theta.sin().powi(3))
                        / std::f64::consts::PI,
                )
        }
        _ => radius * x / length,
    }
}

/// Radius of a transition at `x` from its fore end, going from `r_fore` to `r_aft`.
pub fn transition_radius(
    shape: &str,
    x: f64,
    r_fore: f64,
    r_aft: f64,
    length: f64,
    param: f64,
) -> f64 {
    if r_aft >= r_fore {
        r_fore + radius(shape, x, r_aft - r_fore, length, param)
    } else {
        r_aft + radius(shape, length - x, r_fore - r_aft, length, param)
    }
}

/// Volume (m³) and centroid (m from the fore end) of a hollow shell of
/// wall `thickness` measured normal to the surface, by integration over
/// `n` slices. Thickness ≥ local radius gives a solid section.
pub fn shell_volume(
    profile: impl Fn(f64) -> f64,
    length: f64,
    thickness: f64,
    n: usize,
) -> (f64, f64) {
    let dx = length / n as f64;
    let (mut vol, mut moment) = (0.0, 0.0);
    for i in 0..n {
        let (x0, x1) = (i as f64 * dx, (i + 1) as f64 * dx);
        let (r0, r1) = (profile(x0), profile(x1));
        let rm = 0.5 * (r0 + r1);
        let slope = (r1 - r0) / dx;
        let t_radial = thickness * (1.0 + slope * slope).sqrt();
        let ri = (rm - t_radial).max(0.0);
        let dv = std::f64::consts::PI * (rm * rm - ri * ri) * dx;
        vol += dv;
        moment += dv * 0.5 * (x0 + x1);
    }
    (
        vol,
        if vol > 0.0 {
            moment / vol
        } else {
            0.5 * length
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ends_and_cone_volume() {
        for s in [
            "conical",
            "ogive",
            "ellipsoid",
            "power",
            "parabolic",
            "haack",
        ] {
            assert!(radius(s, 0.0, 0.05, 0.3, 0.5).abs() < 1e-9, "{s} tip");
            assert!(
                (radius(s, 0.3, 0.05, 0.3, 0.5) - 0.05).abs() < 1e-6,
                "{s} base"
            );
        }
        // Solid cone: V = π r² L / 3, centroid at 3L/4 from the tip.
        let (v, c) = shell_volume(|x| radius("conical", x, 0.05, 0.3, 0.0), 0.3, 1.0, 4000);
        assert!((v - std::f64::consts::PI * 0.05f64.powi(2) * 0.3 / 3.0).abs() / v < 1e-4);
        assert!((c - 0.225).abs() < 1e-3);
    }
}
