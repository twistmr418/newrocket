//! Python bindings. Thin wrappers only: physics lives in `nr-core`.
// pyo3 0.22 macros trigger this lint on every PyResult signature.
#![allow(clippy::useless_conversion)]

use nr_core::{aerothermal, atmosphere, materials, safety, structures};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyDict;

mod flight;

fn regime(turbulent: bool) -> aerothermal::Regime {
    if turbulent {
        aerothermal::Regime::Turbulent
    } else {
        aerothermal::Regime::Laminar
    }
}

/// Standard atmosphere at a geometric altitude (m). Returns a dict in SI units.
#[pyfunction]
#[pyo3(signature = (altitude_m, delta_t=0.0))]
fn standard_atmosphere<'py>(
    py: Python<'py>,
    altitude_m: f64,
    delta_t: f64,
) -> PyResult<Bound<'py, PyDict>> {
    let a = atmosphere::standard(altitude_m, delta_t)
        .ok_or_else(|| PyValueError::new_err("altitude outside 0..86 km"))?;
    let d = PyDict::new_bound(py);
    d.set_item("temperature", a.temperature)?;
    d.set_item("pressure", a.pressure)?;
    d.set_item("density", a.density)?;
    d.set_item("speed_of_sound", a.speed_of_sound)?;
    d.set_item("viscosity", a.viscosity)?;
    d.set_item("conductivity", a.conductivity)?;
    Ok(d)
}

/// Recovery (adiabatic wall) temperature in K.
#[pyfunction]
#[pyo3(signature = (temperature, mach, turbulent=true))]
fn recovery_temperature(temperature: f64, mach: f64, turbulent: bool) -> f64 {
    aerothermal::recovery_temperature(temperature, mach, regime(turbulent))
}

/// Flat-plate heat transfer coefficient (W/m²K) and heat flux (W/m²).
#[pyfunction]
#[pyo3(signature = (x, velocity, pressure, temperature, mach, wall_temperature, turbulent=true))]
fn flat_plate_heating(
    x: f64,
    velocity: f64,
    pressure: f64,
    temperature: f64,
    mach: f64,
    wall_temperature: f64,
    turbulent: bool,
) -> PyResult<(f64, f64)> {
    if x <= 0.0 {
        return Err(PyValueError::new_err("x must be positive"));
    }
    let r = aerothermal::flat_plate(
        &aerothermal::LocalFlow {
            x,
            velocity,
            pressure,
            temperature,
            mach,
        },
        wall_temperature,
        regime(turbulent),
    );
    Ok((r.h, r.q_conv))
}

/// Fin flutter speed in m/s for a flat-plate fin (Peak of Flight 291 formula).
#[pyfunction]
fn flutter_speed(
    root_chord: f64,
    tip_chord: f64,
    semi_span: f64,
    thickness: f64,
    shear_modulus: f64,
    pressure: f64,
    speed_of_sound: f64,
) -> f64 {
    let fin = structures::FinPlanform {
        root_chord,
        tip_chord,
        semi_span,
        thickness,
    };
    structures::flutter_speed(
        &fin,
        structures::FinSection::Plate,
        shear_modulus,
        pressure,
        speed_of_sound,
    )
}

/// Margin of safety: allowable / (FS * applied) - 1.
#[pyfunction]
#[pyo3(signature = (allowable, applied, factor_of_safety=1.5))]
fn margin_of_safety(allowable: f64, applied: f64, factor_of_safety: f64) -> f64 {
    safety::margin_of_safety(allowable, applied, factor_of_safety)
}

/// Property of a material from a library directory at a temperature (K).
/// Raises ValueError if no data covers that temperature.
#[pyfunction]
fn material_property(
    library_dir: &str,
    material: &str,
    property: &str,
    temperature: f64,
) -> PyResult<f64> {
    let lib = materials::Library::load_dir(std::path::Path::new(library_dir))
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    let m = lib
        .get(material)
        .ok_or_else(|| PyValueError::new_err(format!("no material '{material}'")))?;
    m.property_at(property, temperature)
        .map_err(|e| PyValueError::new_err(e.to_string()))
}

#[pymodule]
fn rocketcooker(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(standard_atmosphere, m)?)?;
    m.add_function(wrap_pyfunction!(recovery_temperature, m)?)?;
    m.add_function(wrap_pyfunction!(flat_plate_heating, m)?)?;
    m.add_function(wrap_pyfunction!(flutter_speed, m)?)?;
    m.add_function(wrap_pyfunction!(margin_of_safety, m)?)?;
    m.add_function(wrap_pyfunction!(material_property, m)?)?;
    flight::register(m)?;
    // Plugin helpers are plain Python, kept beside the Rust source.
    let py = m.py();
    let plugin = PyModule::from_code_bound(
        py,
        include_str!("plugin.py"),
        "rocketcooker/plugin.py",
        "rocketcooker.plugin",
    )?;
    m.add_submodule(&plugin)?;
    py.import_bound("sys")?
        .getattr("modules")?
        .set_item("rocketcooker.plugin", &plugin)?;
    Ok(())
}
