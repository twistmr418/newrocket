//! Aerodynamic heating: recovery temperature, convective heat transfer
//! coefficients and wall temperature response.
//!
//! These are engineering correlations for preliminary design. They carry
//! roughly 20–50 % uncertainty near transition and should be run with
//! conservative (turbulent) defaults and Monte Carlo on correlation factors.

use crate::atmosphere::{conductivity, viscosity};
use crate::constants::{GAMMA_AIR, R_AIR, STEFAN_BOLTZMANN};

/// Prandtl number of air used by the correlations.
pub const PRANDTL: f64 = 0.71;

/// Boundary-layer state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Regime {
    Laminar,
    Turbulent,
}

/// Recovery factor r: √Pr laminar, Pr^(1/3) turbulent.
pub fn recovery_factor(regime: Regime) -> f64 {
    match regime {
        Regime::Laminar => PRANDTL.sqrt(),
        Regime::Turbulent => PRANDTL.cbrt(),
    }
}

/// Stagnation (total) temperature, K.
pub fn stagnation_temperature(t_static: f64, mach: f64) -> f64 {
    t_static * (1.0 + 0.5 * (GAMMA_AIR - 1.0) * mach * mach)
}

/// Recovery (adiabatic wall) temperature, K:
/// T_r = T (1 + r (γ−1)/2 M²).
pub fn recovery_temperature(t_static: f64, mach: f64, regime: Regime) -> f64 {
    t_static * (1.0 + recovery_factor(regime) * 0.5 * (GAMMA_AIR - 1.0) * mach * mach)
}

/// Eckert reference temperature, K: T* = 0.28 T_e + 0.5 T_w + 0.22 T_r.
pub fn eckert_reference_temperature(t_edge: f64, t_wall: f64, t_recovery: f64) -> f64 {
    0.28 * t_edge + 0.5 * t_wall + 0.22 * t_recovery
}

/// Inputs for a local flat-plate or cone heat-transfer estimate.
#[derive(Debug, Clone, Copy)]
pub struct LocalFlow {
    /// Running length from the leading edge or nose tip, m (> 0).
    pub x: f64,
    /// Boundary-layer edge velocity, m/s.
    pub velocity: f64,
    /// Edge static pressure, Pa.
    pub pressure: f64,
    /// Edge static temperature, K.
    pub temperature: f64,
    /// Edge Mach number.
    pub mach: f64,
}

/// Result of a local heat-transfer estimate.
#[derive(Debug, Clone, Copy)]
pub struct LocalHeating {
    /// Heat transfer coefficient, W/(m²·K), defined on (T_r − T_w).
    pub h: f64,
    /// Recovery temperature, K.
    pub t_recovery: f64,
    /// Reynolds number at reference conditions.
    pub reynolds_ref: f64,
    /// Convective heat flux into the wall at the given wall temperature, W/m².
    pub q_conv: f64,
}

/// Mangler-type factor applied to flat-plate results on a sharp cone.
pub fn cone_factor(regime: Regime) -> f64 {
    match regime {
        Regime::Laminar => 3f64.sqrt(),
        // Commonly quoted turbulent cone/flat-plate ratio (≈1.1–1.2).
        Regime::Turbulent => 1.15,
    }
}

/// Local convective heating on a flat plate (fins, body) with fluid
/// properties at the Eckert reference temperature.
///
/// Laminar: Nu = 0.332 Re^½ Pr^⅓; turbulent: Nu = 0.0296 Re^0.8 Pr^⅓.
pub fn flat_plate(flow: &LocalFlow, t_wall: f64, regime: Regime) -> LocalHeating {
    assert!(flow.x > 0.0, "running length must be positive");
    let t_r = recovery_temperature(flow.temperature, flow.mach, regime);
    let t_star = eckert_reference_temperature(flow.temperature, t_wall, t_r);
    let rho = flow.pressure / (R_AIR * t_star);
    let mu = viscosity(t_star);
    let k = conductivity(t_star);
    let re = rho * flow.velocity * flow.x / mu;
    let pr13 = PRANDTL.cbrt();
    let nu = match regime {
        Regime::Laminar => 0.332 * re.sqrt() * pr13,
        Regime::Turbulent => 0.0296 * re.powf(0.8) * pr13,
    };
    let h = nu * k / flow.x;
    LocalHeating {
        h,
        t_recovery: t_r,
        reynolds_ref: re,
        q_conv: h * (t_r - t_wall),
    }
}

/// Same as [`flat_plate`] with the cone factor applied (nose cones).
pub fn sharp_cone(flow: &LocalFlow, t_wall: f64, regime: Regime) -> LocalHeating {
    let mut r = flat_plate(flow, t_wall, regime);
    let f = cone_factor(regime);
    r.h *= f;
    r.q_conv *= f;
    r
}

/// Sutton–Graves stagnation-point heat flux for air, W/m², with a simple
/// hot-wall correction (T_0 − T_w)/(T_0 − 300 K).
///
/// Derived for high-speed entry; at Mach 1–5 treat it as a rough estimate
/// until the Fay–Riddell model lands in Phase 1.
pub fn stagnation_point_sutton_graves(
    density: f64,
    velocity: f64,
    nose_radius: f64,
    t_total: f64,
    t_wall: f64,
) -> f64 {
    const K: f64 = 1.7415e-4;
    let cold = K * (density / nose_radius).sqrt() * velocity.powi(3);
    if t_total <= 300.0 {
        return 0.0;
    }
    cold * ((t_total - t_wall) / (t_total - 300.0))
}

/// Lumped thin-skin wall: areal heat capacity and emissivity.
#[derive(Debug, Clone, Copy)]
pub struct ThinSkin {
    /// Density × specific heat × thickness, J/(m²·K).
    pub areal_capacity: f64,
    /// Surface emissivity, 0..1.
    pub emissivity: f64,
}

impl ThinSkin {
    pub fn new(density: f64, specific_heat: f64, thickness: f64, emissivity: f64) -> Self {
        Self {
            areal_capacity: density * specific_heat * thickness,
            emissivity,
        }
    }

    /// dT_w/dt for convection h (T_r − T_w) minus radiation to ambient T_amb.
    pub fn rate(&self, t_wall: f64, h: f64, t_recovery: f64, t_ambient: f64) -> f64 {
        let q = h * (t_recovery - t_wall)
            - self.emissivity * STEFAN_BOLTZMANN * (t_wall.powi(4) - t_ambient.powi(4));
        q / self.areal_capacity
    }

    /// One classical RK4 step with h, T_r, T_amb held constant over the step.
    pub fn step(&self, t_wall: f64, dt: f64, h: f64, t_recovery: f64, t_ambient: f64) -> f64 {
        let f = |t: f64| self.rate(t, h, t_recovery, t_ambient);
        let k1 = f(t_wall);
        let k2 = f(t_wall + 0.5 * dt * k1);
        let k3 = f(t_wall + 0.5 * dt * k2);
        let k4 = f(t_wall + dt * k3);
        t_wall + dt / 6.0 * (k1 + 2.0 * k2 + 2.0 * k3 + k4)
    }
}

/// Conditions at a stagnation point: behind a normal shock when supersonic.
#[derive(Debug, Clone, Copy)]
pub struct Stagnation {
    /// Total temperature, K.
    pub temperature: f64,
    /// Stagnation pressure at the body (pitot pressure when supersonic), Pa.
    pub pressure: f64,
    pub density: f64,
    pub viscosity: f64,
}

/// Stagnation conditions from free-stream static T (K), p (Pa) and Mach.
pub fn stagnation(t_inf: f64, p_inf: f64, mach: f64) -> Stagnation {
    let g = GAMMA_AIR;
    let t0 = stagnation_temperature(t_inf, mach);
    let p0 = if mach <= 1.0 {
        p_inf * (1.0 + 0.5 * (g - 1.0) * mach * mach).powf(g / (g - 1.0))
    } else {
        // Rayleigh pitot formula.
        let m2 = mach * mach;
        p_inf
            * ((g + 1.0) * m2 / 2.0).powf(g / (g - 1.0))
            * ((g + 1.0) / (2.0 * g * m2 - (g - 1.0))).powf(1.0 / (g - 1.0))
    };
    Stagnation {
        temperature: t0,
        pressure: p0,
        density: p0 / (R_AIR * t0),
        viscosity: viscosity(t0),
    }
}

/// Shape of a blunt stagnation region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blunt {
    /// Rounded nose tip (axisymmetric).
    Sphere,
    /// Rounded fin leading edge (two-dimensional).
    Cylinder,
}

/// Stagnation-point heat transfer coefficient, W/(m²·K), on (T_0 − T_w):
///
/// h = C Pr^−0.6 √(ρ₀ μ₀ du/dx) c_p, with C = 0.763 (sphere) or 0.570
/// (cylinder) and the Newtonian velocity gradient
/// du/dx = (1/R) √(2 (p₀ − p∞) / ρ₀).
///
/// Swept leading edges are reduced by cos^1.5 Λ, a common engineering
/// approximation. Wall-property corrections are neglected.
pub fn stagnation_h(
    t_inf: f64,
    p_inf: f64,
    mach: f64,
    radius: f64,
    shape: Blunt,
    sweep: f64,
) -> f64 {
    if mach <= 0.0 || radius <= 0.0 {
        return 0.0;
    }
    let s = stagnation(t_inf, p_inf, mach);
    let dudx = (2.0 * (s.pressure - p_inf).max(0.0) / s.density).sqrt() / radius;
    let c = match shape {
        Blunt::Sphere => 0.763,
        Blunt::Cylinder => 0.570,
    };
    let h =
        c * PRANDTL.powf(-0.6) * (s.density * s.viscosity * dudx).sqrt() * crate::constants::CP_AIR;
    h * sweep.cos().max(0.0).powf(1.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thin_skin_matches_exponential_solution() {
        // No radiation: T(t) = Tr + (T0 − Tr) exp(−h t / C).
        let skin = ThinSkin::new(2700.0, 897.0, 0.001, 0.0);
        let (h, tr, t0) = (150.0, 500.0, 300.0);
        let mut t = t0;
        let dt = 0.01;
        for _ in 0..1000 {
            t = skin.step(t, dt, h, tr, 300.0);
        }
        let exact = tr + (t0 - tr) * (-h * 10.0 / skin.areal_capacity).exp();
        assert!((t - exact).abs() < 1e-6, "{t} vs {exact}");
    }

    #[test]
    fn turbulent_recovery_is_hotter_than_laminar() {
        assert!(
            recovery_temperature(288.15, 2.0, Regime::Turbulent)
                > recovery_temperature(288.15, 2.0, Regime::Laminar)
        );
    }
}
