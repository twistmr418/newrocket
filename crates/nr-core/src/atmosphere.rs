//! US Standard Atmosphere 1976 (identical to ISA below 86 km geometric altitude).

use crate::constants::{EARTH_RADIUS, G0, GAMMA_AIR, R_AIR};

/// Air state at one altitude.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AirState {
    /// Static temperature, K.
    pub temperature: f64,
    /// Static pressure, Pa.
    pub pressure: f64,
    /// Density, kg/m³.
    pub density: f64,
    /// Speed of sound, m/s.
    pub speed_of_sound: f64,
    /// Dynamic viscosity, Pa·s.
    pub viscosity: f64,
    /// Thermal conductivity, W/(m·K).
    pub conductivity: f64,
}

/// Layer base geopotential heights (m) and lapse rates (K/m).
const LAYERS: [(f64, f64); 7] = [
    (0.0, -0.0065),
    (11_000.0, 0.0),
    (20_000.0, 0.001),
    (32_000.0, 0.0028),
    (47_000.0, 0.0),
    (51_000.0, -0.0028),
    (71_000.0, -0.002),
];
const T0: f64 = 288.15;
const P0: f64 = 101_325.0;
/// Upper geopotential limit of the model, m (86 km geometric).
pub const MAX_GEOPOTENTIAL: f64 = 84_852.0;

/// Geometric altitude (m) to geopotential altitude (m).
pub fn geopotential(geometric: f64) -> f64 {
    EARTH_RADIUS * geometric / (EARTH_RADIUS + geometric)
}

/// Dynamic viscosity of air by Sutherland's law, Pa·s.
pub fn viscosity(t: f64) -> f64 {
    1.458e-6 * t.powf(1.5) / (t + 110.4)
}

/// Thermal conductivity of air (US Standard Atmosphere 1976 eq. 53), W/(m·K).
pub fn conductivity(t: f64) -> f64 {
    2.648_151e-3 * t.powf(1.5) / (t + 245.4 * 10f64.powf(-12.0 / t))
}

/// Standard atmosphere at a geometric altitude in metres, with an optional
/// sea-level temperature offset (ISA+ΔT, applied uniformly).
///
/// Returns `None` outside 0..86 km, rather than extrapolating.
pub fn standard(geometric_altitude: f64, delta_t: f64) -> Option<AirState> {
    let h = geopotential(geometric_altitude);
    if !(-5_000.0..=MAX_GEOPOTENTIAL).contains(&h) {
        return None;
    }
    let mut t_base = T0;
    let mut p_base = P0;
    let mut idx = 0;
    // Walk up through layers, accumulating base temperature and pressure.
    for i in 0..LAYERS.len() {
        let (hb, lapse) = LAYERS[i];
        let top = if i + 1 < LAYERS.len() {
            LAYERS[i + 1].0
        } else {
            f64::INFINITY
        };
        idx = i;
        if h <= top || i + 1 == LAYERS.len() {
            break;
        }
        let dh = top - hb;
        let t_top = t_base + lapse * dh;
        p_base = layer_pressure(p_base, t_base, lapse, dh);
        t_base = t_top;
    }
    let (hb, lapse) = LAYERS[idx];
    let dh = h - hb;
    let t_std = t_base + lapse * dh;
    let p = layer_pressure(p_base, t_base, lapse, dh);
    let t = t_std + delta_t;
    Some(AirState {
        temperature: t,
        pressure: p,
        density: p / (R_AIR * t),
        speed_of_sound: (GAMMA_AIR * R_AIR * t).sqrt(),
        viscosity: viscosity(t),
        conductivity: conductivity(t),
    })
}

fn layer_pressure(p_base: f64, t_base: f64, lapse: f64, dh: f64) -> f64 {
    if lapse == 0.0 {
        p_base * (-G0 * dh / (R_AIR * t_base)).exp()
    } else {
        p_base * (t_base / (t_base + lapse * dh)).powf(G0 / (R_AIR * lapse))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sea_level() {
        let a = standard(0.0, 0.0).unwrap();
        assert!((a.temperature - 288.15).abs() < 1e-9);
        assert!((a.pressure - 101_325.0).abs() < 1e-6);
        assert!((a.density - 1.225).abs() < 1e-3);
        assert!((a.speed_of_sound - 340.294).abs() < 1e-2);
    }

    #[test]
    fn refuses_out_of_range() {
        assert!(standard(90_000.0, 0.0).is_none());
    }
}
