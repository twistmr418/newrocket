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
    Some(air(t_std + delta_t, p))
}

/// Geometric altitude (m) at which the standard atmosphere has pressure `p`
/// (Pa): what a barometric altimeter works out. `None` outside the model.
pub fn pressure_altitude(p: f64) -> Option<f64> {
    if !(p > 0.0 && p.is_finite()) {
        return None;
    }
    let mut z = 0.0;
    for _ in 0..60 {
        let a = standard(z, 0.0)?;
        let dz = (a.pressure / p).ln() * R_AIR * a.temperature / G0;
        z += dz;
        if dz.abs() < 1e-7 {
            break;
        }
    }
    Some(z)
}

/// Air model for a flight: the standard atmosphere, or OpenRocket's "extended
/// ISA" anchored to a measured launch-site temperature and pressure.
///
/// The extended model follows OpenRocket's `ExtendedISAModel`: temperature
/// varies linearly from the launch-site value to the standard 216.65 K at
/// 11 km geopotential, pressure follows hydrostatically from the launch-site
/// value, and the standard layers apply above 11 km.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Atmosphere {
    #[default]
    Standard,
    Launch {
        /// Launch-site geometric altitude, m.
        altitude: f64,
        /// Air temperature at the launch site, K.
        temperature: f64,
        /// Air pressure at the launch site, Pa.
        pressure: f64,
    },
}

const TROPOPAUSE: f64 = 11_000.0;
const TROPOPAUSE_T: f64 = 216.65;

impl Atmosphere {
    /// Air at a geometric altitude (m); `None` outside the model.
    pub fn at(&self, geometric_altitude: f64) -> Option<AirState> {
        let Atmosphere::Launch {
            altitude,
            temperature,
            pressure,
        } = *self
        else {
            return standard(geometric_altitude, 0.0);
        };
        let h0 = geopotential(altitude);
        if !(temperature > 0.0 && pressure > 0.0 && h0 < TROPOPAUSE) {
            return standard(geometric_altitude, 0.0);
        }
        let h = geopotential(geometric_altitude);
        if !(-5_000.0..=MAX_GEOPOTENTIAL).contains(&h) {
            return None;
        }
        let lapse = (TROPOPAUSE_T - temperature) / (TROPOPAUSE - h0);
        if h <= TROPOPAUSE {
            let t = temperature + lapse * (h - h0);
            return Some(air(t, layer_pressure(pressure, temperature, lapse, h - h0)));
        }
        // Above the tropopause: standard layers, scaled to stay continuous.
        let p11 = layer_pressure(pressure, temperature, lapse, TROPOPAUSE - h0);
        let z11 = EARTH_RADIUS * TROPOPAUSE / (EARTH_RADIUS - TROPOPAUSE);
        let (s, s11) = (standard(geometric_altitude, 0.0)?, standard(z11, 0.0)?);
        Some(air(s.temperature, s.pressure * p11 / s11.pressure))
    }

    /// Height above the launch site (m) at which a barometric altimeter,
    /// which assumes a standard day, shows `indicated` metres above the pad.
    ///
    /// On a hot day air pressure falls more slowly with height, so the
    /// altimeter reads low: by about 1 % for every 3 °C the air is warmer
    /// than standard. `None` outside the model.
    pub fn height_from_indicated(&self, launch_altitude: f64, indicated: f64) -> Option<f64> {
        if *self == Atmosphere::Standard {
            return Some(indicated);
        }
        let site = pressure_altitude(self.at(launch_altitude)?.pressure)?;
        let p = standard(site + indicated, 0.0)?.pressure;
        // Hydrostatic Newton steps: dz = −dp·R·T/(p·g).
        let mut z = launch_altitude + indicated;
        for _ in 0..30 {
            let a = self.at(z)?;
            let dz = (a.pressure / p).ln() * R_AIR * a.temperature / G0;
            z += dz;
            if dz.abs() < 1e-6 {
                break;
            }
        }
        Some(z - launch_altitude)
    }

    /// Launch-site air temperature, K.
    pub fn launch_temperature(&self, launch_altitude: f64) -> Option<f64> {
        self.at(launch_altitude).map(|a| a.temperature)
    }
}

fn air(t: f64, p: f64) -> AirState {
    AirState {
        temperature: t,
        pressure: p,
        density: p / (R_AIR * t),
        speed_of_sound: (GAMMA_AIR * R_AIR * t).sqrt(),
        viscosity: viscosity(t),
        conductivity: conductivity(t),
    }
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
    #[test]
    fn launch_atmosphere_matches_site_and_standard_aloft() {
        let a = Atmosphere::Launch {
            altitude: 1400.0,
            temperature: 308.15,
            pressure: 86_000.0,
        };
        let site = a.at(1400.0).unwrap();
        assert!((site.temperature - 308.15).abs() < 1e-9);
        assert!((site.pressure - 86_000.0).abs() < 1e-6);
        // Linear to 216.65 K at 11 km geopotential.
        let z11 = EARTH_RADIUS * 11_000.0 / (EARTH_RADIUS - 11_000.0);
        assert!((a.at(z11).unwrap().temperature - 216.65).abs() < 1e-6);
        assert!((a.at(z11 + 5000.0).unwrap().temperature - 216.65).abs() < 1e-6);
        // Pressure is continuous across 11 km.
        let (lo, hi) = (a.at(z11 - 0.01).unwrap(), a.at(z11 + 0.01).unwrap());
        assert!((lo.pressure / hi.pressure - 1.0).abs() < 1e-5);
        // A standard launch day reproduces the standard atmosphere.
        let s = standard(1400.0, 0.0).unwrap();
        let b = Atmosphere::Launch {
            altitude: 1400.0,
            temperature: s.temperature,
            pressure: s.pressure,
        };
        for z in [0.0, 3000.0, 10_000.0, 15_000.0] {
            let (x, y) = (b.at(z).unwrap(), standard(z, 0.0).unwrap());
            assert!((x.temperature - y.temperature).abs() < 1e-6, "{z}");
            assert!((x.pressure / y.pressure - 1.0).abs() < 1e-6, "{z}");
        }
    }

    use super::*;

    #[test]
    fn pressure_altitude_inverts_the_standard_atmosphere() {
        for z in [-300.0, 0.0, 1391.0, 9000.0, 15_000.0, 30_000.0] {
            let p = standard(z, 0.0).unwrap().pressure;
            assert!((pressure_altitude(p).unwrap() - z).abs() < 1e-3, "{z}");
        }
        assert!(pressure_altitude(0.0).is_none());
    }

    #[test]
    fn altimeters_read_low_on_a_hot_day() {
        // A standard day needs no correction.
        assert_eq!(
            Atmosphere::Standard.height_from_indicated(1391.0, 9270.0),
            Some(9270.0)
        );
        let day = |t: f64| Atmosphere::Launch {
            altitude: 1391.0,
            temperature: t,
            pressure: standard(1391.0, 0.0).unwrap().pressure,
        };
        let same = day(standard(1391.0, 0.0).unwrap().temperature);
        assert!((same.height_from_indicated(1391.0, 9270.0).unwrap() - 9270.0).abs() < 0.01);
        // Near the ground the error is the ratio of the temperatures.
        let hot = day(313.15);
        let t_std = standard(1391.0, 0.0).unwrap().temperature;
        let low = hot.height_from_indicated(1391.0, 10.0).unwrap() / 10.0;
        assert!((low / (313.15 / t_std) - 1.0).abs() < 1e-3, "{low}");
        assert!(day(263.15).height_from_indicated(1391.0, 1000.0).unwrap() < 1000.0);
        // Round trip through the hot day's own pressure.
        let z = hot.height_from_indicated(1391.0, 9270.0).unwrap();
        let site = pressure_altitude(hot.at(1391.0).unwrap().pressure).unwrap();
        let back = pressure_altitude(hot.at(1391.0 + z).unwrap().pressure).unwrap() - site;
        assert!((back - 9270.0).abs() < 0.01);
    }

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
