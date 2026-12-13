//! Closed-form structural checks: tube stress, shell buckling, fin flutter.

use std::f64::consts::PI;

/// Thin- or thick-walled circular tube section.
#[derive(Debug, Clone, Copy)]
pub struct Tube {
    /// Outer diameter, m.
    pub outer_diameter: f64,
    /// Wall thickness, m.
    pub wall: f64,
}

impl Tube {
    fn radii(&self) -> (f64, f64) {
        let ro = 0.5 * self.outer_diameter;
        (ro, ro - self.wall)
    }

    /// Cross-section area, m².
    pub fn area(&self) -> f64 {
        let (ro, ri) = self.radii();
        PI * (ro * ro - ri * ri)
    }

    /// Second moment of area about a diameter, m⁴.
    pub fn second_moment(&self) -> f64 {
        let (ro, ri) = self.radii();
        PI / 4.0 * (ro.powi(4) - ri.powi(4))
    }

    /// Peak compressive stress magnitude from axial compression N (N, positive
    /// = compression) and bending moment M (N·m): σ = N/A + M·c/I, Pa.
    pub fn peak_compressive_stress(&self, axial_compression: f64, bending_moment: f64) -> f64 {
        let (ro, _) = self.radii();
        axial_compression / self.area() + bending_moment.abs() * ro / self.second_moment()
    }

    /// Axial buckling stress of a thin isotropic cylinder with the NASA SP-8007
    /// knockdown γ = 1 − 0.901 (1 − e^(−φ)), φ = (1/16) √(R/t), Pa.
    pub fn buckling_stress(&self, youngs_modulus: f64, poisson: f64) -> f64 {
        let r = 0.5 * (self.outer_diameter - self.wall); // mid-surface radius
        let t = self.wall;
        let classical = youngs_modulus * t / (r * (3.0 * (1.0 - poisson * poisson)).sqrt());
        classical * sp8007_knockdown(r, t)
    }
}

/// NASA SP-8007 knockdown factor for axially compressed cylinders.
pub fn sp8007_knockdown(radius: f64, thickness: f64) -> f64 {
    let phi = (radius / thickness).sqrt() / 16.0;
    1.0 - 0.901 * (1.0 - (-phi).exp())
}

/// Trapezoidal fin geometry for the flutter estimate.
#[derive(Debug, Clone, Copy)]
pub struct FinPlanform {
    /// Root chord, m.
    pub root_chord: f64,
    /// Tip chord, m.
    pub tip_chord: f64,
    /// Semi-span (root to tip, perpendicular to body), m.
    pub semi_span: f64,
    /// Fin thickness, m.
    pub thickness: f64,
}

impl FinPlanform {
    pub fn area(&self) -> f64 {
        0.5 * (self.root_chord + self.tip_chord) * self.semi_span
    }
    pub fn aspect_ratio(&self) -> f64 {
        self.semi_span * self.semi_span / self.area()
    }
    pub fn taper_ratio(&self) -> f64 {
        self.tip_chord / self.root_chord
    }
    /// Thickness ratio using the root chord, as in the hobby formula.
    pub fn thickness_ratio(&self) -> f64 {
        self.thickness / self.root_chord
    }
}

/// Fin flutter speed, m/s, from the NACA TN 4197–derived formula popularised
/// by Apogee *Peak of Flight* no. 291:
///
/// V_f = a √( G / [1.337 AR³ P (λ+1) / (2 (AR+2) (t/c)³)] )
///
/// `shear_modulus` and `pressure` must be in the same units (Pa here).
/// Expect 10–20 % scatter, more for wood and composites.
pub fn flutter_speed(
    fin: &FinPlanform,
    shear_modulus: f64,
    pressure: f64,
    speed_of_sound: f64,
) -> f64 {
    let ar = fin.aspect_ratio();
    let lambda = fin.taper_ratio();
    let tc = fin.thickness_ratio();
    let denom = 1.337 * ar.powi(3) * pressure * (lambda + 1.0) / (2.0 * (ar + 2.0) * tc.powi(3));
    speed_of_sound * (shear_modulus / denom).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solid_rod_area() {
        let t = Tube {
            outer_diameter: 0.02,
            wall: 0.01,
        };
        assert!((t.area() - PI * 1e-4).abs() < 1e-12);
    }

    #[test]
    fn knockdown_bounds() {
        let k = sp8007_knockdown(0.05, 0.001);
        assert!(k > 0.099 && k < 1.0);
    }
}
