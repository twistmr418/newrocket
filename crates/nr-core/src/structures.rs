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

/// Cross-section of a solid fin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinSection {
    /// The same thickness across the chord, square or rounded edges.
    Plate,
    /// Streamlined, thickest in the middle.
    Airfoil,
}

impl FinSection {
    /// From OpenRocket's names: `square`, `rounded` or `airfoil`.
    pub fn from_name(name: &str) -> Self {
        if name == "airfoil" {
            FinSection::Airfoil
        } else {
            FinSection::Plate
        }
    }
    /// Martin's effective shear modulus over the material's,
    /// 6 J / (c t³): J is about c t³/6 for a thin aerofoil and c t³/3 for a
    /// flat plate.
    pub fn stiffness_factor(self) -> f64 {
        match self {
            FinSection::Plate => 2.0,
            FinSection::Airfoil => 1.0,
        }
    }
}

/// Fin flutter speed, m/s, from Martin's criterion (NACA RM L51J30, 1951,
/// later TN 4197):
///
/// V_f = a √( G_E / [39.3/14.696 · AR³ P (λ+1) / (2 (AR+2) (t/c)³)] )
///
/// where G_E is the effective shear modulus of the section
/// ([`FinSection::stiffness_factor`]). For a flat plate this is the formula
/// popularised by Apogee *Peak of Flight* no. 291, whose constant 1.337 has
/// the plate's factor of 2 already in it. That version reads √2 too high for
/// a streamlined fin.
///
/// `shear_modulus` and `pressure` must be in the same units (Pa here).
/// Three streamlined wings that NACA flew to flutter did so 19–31 % below
/// what it gives (validation/flutter_flights), so keep a margin.
pub fn flutter_speed(
    fin: &FinPlanform,
    section: FinSection,
    shear_modulus: f64,
    pressure: f64,
    speed_of_sound: f64,
) -> f64 {
    let ar = fin.aspect_ratio();
    let lambda = fin.taper_ratio();
    let tc = fin.thickness_ratio();
    let denom =
        2.0 * 1.337 * ar.powi(3) * pressure * (lambda + 1.0) / (2.0 * (ar + 2.0) * tc.powi(3));
    speed_of_sound * (section.stiffness_factor() * shear_modulus / denom).sqrt()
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
