//! Reader for flight data exported from OpenRocket as CSV
//! (Simulation → Export data).
//!
//! Accepts any field separator (comma, semicolon, tab, space), any comment
//! prefix, and OpenRocket's English column names with whatever units were
//! chosen for export; values are converted to SI. Angles become radians,
//! except latitude and longitude, which stay in degrees as in `.ork` files.

use crate::design::{FlightBranch, FlightEvent};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CsvError {
    #[error("no header line found (expected a commented line like '# Time (s),Altitude (m),...')")]
    NoHeader,
    #[error("column '{0}': unknown unit '{1}'; export with SI units or report this unit")]
    Unit(String, String),
    #[error("line {0}: expected {1} values, found {2}")]
    Width(usize, usize, usize),
    #[error("no 'Time' column")]
    NoTime,
}

/// OpenRocket English column names → data type keys (as in `.ork` files).
pub const COLUMN_NAMES: &[(&str, &str)] = &[
    ("Time", "time"),
    ("Altitude", "altitude"),
    ("Altitude above sea level", "altitude_above_sea"),
    ("Vertical velocity", "velocity_z"),
    ("Total velocity", "velocity_total"),
    ("Vertical acceleration", "acceleration_z"),
    ("Acceleration to the East", "acceleration_x"),
    ("Acceleration to the North", "acceleration_y"),
    ("X body acceleration", "acceleration_bodyx"),
    ("Y body acceleration", "acceleration_bodyy"),
    ("Z body acceleration", "acceleration_bodyz"),
    ("Total acceleration", "acceleration_total"),
    ("Position East of launch", "position_x"),
    ("Position North of launch", "position_y"),
    ("Lateral distance", "position_xy"),
    ("Lateral direction", "position_direction"),
    ("Lateral velocity", "velocity_xy"),
    ("Lateral acceleration", "acceleration_xy"),
    ("Latitude", "latitude"),
    ("Longitude", "longitude"),
    ("Angle of attack", "aoa"),
    ("Roll rate (Z)", "roll_rate"),
    ("Pitch rate (Y)", "pitch_rate"),
    ("Yaw rate (X)", "yaw_rate"),
    ("Vertical orientation (zenith)", "orientation_theta"),
    ("Lateral orientation (azimuth)", "orientation_phi"),
    ("Mass", "mass"),
    ("Motor mass", "motor_mass"),
    ("Longitudinal moment of inertia", "longitudinal_inertia"),
    ("Rotational moment of inertia", "rotational_inertia"),
    ("Gravitational acceleration", "gravity"),
    ("CP location", "cp_location"),
    ("CG location", "cg_location"),
    ("Stability margin calibers", "stability"),
    ("Damping ratio", "damping_ratio"),
    ("Natural frequency", "natural_frequency"),
    ("Mach number", "mach_number"),
    ("Reynolds number", "reynolds_number"),
    ("Thrust", "thrust_force"),
    ("Thrust Pressure Correction", "thrust_correction"),
    ("Thrust-to-weight ratio", "thrust_weight_ratio"),
    ("Drag force", "drag_force"),
    ("Drag coefficient (CD)", "drag_coeff"),
    (
        "Friction drag coefficient (CD_friction)",
        "friction_drag_coeff",
    ),
    (
        "Pressure drag coefficient (CD_pressure)",
        "pressure_drag_coeff",
    ),
    ("Base drag coefficient (CD_base)", "base_drag_coeff"),
    ("Axial drag coefficient (CA)", "axial_drag_coeff"),
    ("Normal force coefficient (CN)", "normal_force_coeff"),
    ("Normal force coefficient", "normal_force_coeff"),
    ("Normal force coefficient derivative (CNα)", "cna"),
    ("Pitch moment coefficient (Cm)", "pitch_moment_coeff"),
    ("Yaw moment coefficient", "yaw_moment_coeff"),
    ("Side force coefficient", "side_force_coeff"),
    ("Roll moment coefficient", "roll_moment_coeff"),
    ("Roll forcing coefficient", "roll_forcing_coeff"),
    ("Roll damping coefficient", "roll_damping_coeff"),
    ("Pitch damping coefficient", "pitch_damping_moment_coeff"),
    ("Yaw damping coefficient", "yaw_damping_moment_coeff"),
    ("Damping moment coefficient", "damping_moment_coeff"),
    (
        "Damping moment coefficient (aerodynamic)",
        "damping_moment_coeff_aerodynamic",
    ),
    (
        "Damping moment coefficient (propulsive)",
        "damping_moment_coeff_propulsive",
    ),
    ("Corrective moment coefficient", "corrective_moment_coeff"),
    ("Coriolis acceleration", "coriolis_acceleration"),
    ("Reference length", "reference_length"),
    ("Reference area", "reference_area"),
    ("Wind velocity", "wind_velocity"),
    ("Wind direction", "wind_direction"),
    ("Air temperature", "air_temperature"),
    ("Air pressure", "air_pressure"),
    ("Air density", "air_density"),
    ("Speed of sound", "speed_of_sound"),
    ("Simulation time step", "time_step"),
    ("Computation time", "computation_time"),
];

/// Unit symbol → (scale, offset) such that SI = value × scale + offset.
fn unit_to_si(unit: &str) -> Option<(f64, f64)> {
    const DEG: f64 = std::f64::consts::PI / 180.0;
    const FT: f64 = 0.3048;
    const LB: f64 = 0.453_592_37;
    const G0: f64 = 9.806_65;
    let u = unit.trim().trim_matches('\u{200b}');
    Some(match u {
        "" => (1.0, 0.0),
        "%" => (0.01, 0.0),
        "s" | "m" | "m/s" | "m/s²" | "kg" | "N" | "Pa" | "K" | "kg/m³" | "m²" | "kg·m²"
        | "kg·m²/s" | "N·m" | "rad" | "rad/s" | "Ns" | "J" | "W" => (1.0, 0.0),
        "ms" => (1e-3, 0.0),
        "min" => (60.0, 0.0),
        "mm" => (1e-3, 0.0),
        "cm" => (1e-2, 0.0),
        "km" => (1e3, 0.0),
        "in" => (0.0254, 0.0),
        "ft" => (FT, 0.0),
        "yd" => (0.9144, 0.0),
        "mi" => (1609.344, 0.0),
        "nmi" => (1852.0, 0.0),
        "ft/s" => (FT, 0.0),
        "km/h" => (1.0 / 3.6, 0.0),
        "mph" => (0.447_04, 0.0),
        "kt" => (1852.0 / 3600.0, 0.0),
        "ft/s²" => (FT, 0.0),
        "G" => (G0, 0.0),
        "g" => (1e-3, 0.0),
        "lb" => (LB, 0.0),
        "oz" => (LB / 16.0, 0.0),
        "lbf" => (LB * G0, 0.0),
        "kgf" => (G0, 0.0),
        "mbar" | "hPa" => (100.0, 0.0),
        "kPa" => (1e3, 0.0),
        "bar" => (1e5, 0.0),
        "atm" => (101_325.0, 0.0),
        "psi" => (6_894.757_293_168, 0.0),
        "inHg" => (3386.389, 0.0),
        "mmHg" => (133.322_387_415, 0.0),
        "°C" => (1.0, 273.15),
        "°F" => (5.0 / 9.0, 273.15 - 32.0 * 5.0 / 9.0),
        "°" => (DEG, 0.0),
        "° N" | "° E" => (1.0, 0.0),
        "°/s" => (DEG, 0.0),
        "r/s" => (2.0 * std::f64::consts::PI, 0.0),
        "rpm" => (2.0 * std::f64::consts::PI / 60.0, 0.0),
        "g/cm³" => (1000.0, 0.0),
        "lb/ft³" => (LB / (FT * FT * FT), 0.0),
        "cm²" => (1e-4, 0.0),
        "mm²" => (1e-6, 0.0),
        "in²" => (0.0254 * 0.0254, 0.0),
        "ft²" => (FT * FT, 0.0),
        "lb·ft²" => (LB * FT * FT, 0.0),
        "lb·in²" => (LB * 0.0254 * 0.0254, 0.0),
        "oz·in²" => (LB / 16.0 * 0.0254 * 0.0254, 0.0),
        "kg·cm²" => (1e-4, 0.0),
        "g·cm²" => (1e-7, 0.0),
        "lbf·ft" => (LB * G0 * FT, 0.0),
        "lbf·in" => (LB * G0 * 0.0254, 0.0),
        _ => return None,
    })
}

/// Split `Name (unit)` at the last ` (`.
fn split_header(h: &str) -> (&str, &str) {
    match h.rfind(" (") {
        Some(i) if h.ends_with(')') => (&h[..i], &h[i + 2..h.len() - 1]),
        _ => (h, ""),
    }
}

pub fn key_for(name: &str) -> String {
    COLUMN_NAMES
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, k)| k.to_string())
        // Unknown names are kept, lower-cased with underscores.
        .unwrap_or_else(|| {
            name.to_lowercase()
                .replace(|c: char| !c.is_alphanumeric(), "_")
        })
}

/// Parse an OpenRocket CSV export into a flight branch with SI columns.
pub fn parse(text: &str) -> Result<FlightBranch, CsvError> {
    let lines: Vec<&str> = text.lines().collect();
    // The header is the last comment line before the first data line that
    // contains a "Time (" column.
    let is_data = |l: &str| {
        l.trim_start()
            .starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.')
    };
    let first_data = lines.iter().position(|l| is_data(l)).unwrap_or(lines.len());
    let header = lines[..first_data]
        .iter()
        .rev()
        .find(|l| l.contains("Time ("))
        .ok_or(CsvError::NoHeader)?;
    let start = header.find("Time (").ok_or(CsvError::NoHeader)?;
    let comment = header[..start].trim();
    let body = &header[start..];
    let sep = [",", ";", "\t"]
        .into_iter()
        .find(|s| body.contains(s))
        .unwrap_or(" ");
    let mut keys = Vec::new();
    let mut convs = Vec::new();
    for h in body.split(sep) {
        let (name, unit) = split_header(h.trim());
        let key = key_for(name);
        let conv =
            unit_to_si(unit).ok_or_else(|| CsvError::Unit(name.to_string(), unit.to_string()))?;
        keys.push(key);
        convs.push(conv);
    }
    if keys.first().map(String::as_str) != Some("time") {
        return Err(CsvError::NoTime);
    }
    let mut branch = FlightBranch {
        name: lines
            .first()
            .map(|l| l.trim_start_matches(comment).trim().to_string())
            .unwrap_or_default(),
        ..Default::default()
    };
    for k in &keys {
        branch.columns.insert(k.clone(), Vec::new());
    }
    for (n, line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if !comment.is_empty() && t.starts_with(comment) || !is_data(t) {
            // "# Event LIFTOFF occurred at t=0.016 seconds"
            if let Some(rest) = t.trim_start_matches(comment).trim().strip_prefix("Event ") {
                let mut parts = rest.split_whitespace();
                let kind = parts
                    .next()
                    .unwrap_or_default()
                    .to_lowercase()
                    .replace('_', "");
                let time = rest
                    .split("t=")
                    .nth(1)
                    .and_then(|s| s.split_whitespace().next())
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(f64::NAN);
                if !branch
                    .events
                    .iter()
                    .any(|e: &FlightEvent| e.kind == kind && e.time == time)
                {
                    branch.events.push(FlightEvent {
                        time,
                        kind,
                        source: None,
                    });
                }
            }
            continue;
        }
        let vals: Vec<&str> = t.split(sep).collect();
        if vals.len() != keys.len() {
            return Err(CsvError::Width(n + 1, keys.len(), vals.len()));
        }
        for ((k, (scale, offset)), v) in keys.iter().zip(&convs).zip(vals) {
            let x: f64 = v.trim().parse().unwrap_or(f64::NAN);
            branch
                .columns
                .get_mut(k)
                .expect("inserted")
                .push(x * scale + offset);
        }
    }
    branch.events.sort_by(|a, b| a.time.total_cmp(&b.time));
    branch.fill_cna();
    Ok(branch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_and_events() {
        let csv = "# Sim\n# Time (s);Altitude (ft);Air temperature (°F);Angle of attack (°);Mach number (\u{200b})\n# Event LAUNCH occurred at t=0 seconds\n0;0;59;0;0\n1;100;50;90;0.5\n";
        let b = parse(csv).unwrap();
        assert_eq!(b.column("altitude").unwrap()[1], 30.48);
        assert!((b.column("air_temperature").unwrap()[0] - 288.15).abs() < 1e-9);
        assert!((b.column("aoa").unwrap()[1] - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert_eq!(b.events[0].kind, "launch");
    }
}
