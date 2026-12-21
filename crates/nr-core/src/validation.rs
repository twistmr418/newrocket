//! Reference-case runner. Each case in `validation/cases/*.toml` names a
//! model, its inputs and expected outputs with tolerances, plus where the
//! expected values came from. `cargo test` runs every case.

use crate::{aerothermal, atmosphere, safety, structures, thermal};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ReferenceKind {
    /// Published table or report.
    Published,
    /// Closed-form analytic solution of the same equations.
    Analytic,
    /// Independent hand or spreadsheet calculation.
    HandCalculation,
    /// Flight or test data.
    FlightData,
    /// Output of another simulator, such as OpenRocket.
    CrossCode,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expected {
    pub value: f64,
    pub rel_tol: Option<f64>,
    pub abs_tol: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub id: String,
    pub model: String,
    pub description: String,
    pub reference: String,
    pub reference_kind: ReferenceKind,
    pub inputs: BTreeMap<String, f64>,
    pub expected: BTreeMap<String, Expected>,
}

/// Outcome of one expected value.
#[derive(Debug, Clone)]
pub struct Check {
    pub output: String,
    pub expected: f64,
    pub actual: f64,
    pub passed: bool,
}

fn get(inputs: &BTreeMap<String, f64>, key: &str) -> Result<f64, String> {
    inputs
        .get(key)
        .copied()
        .ok_or_else(|| format!("missing input '{key}'"))
}

fn regime(inputs: &BTreeMap<String, f64>) -> Result<aerothermal::Regime, String> {
    Ok(if get(inputs, "turbulent")? != 0.0 {
        aerothermal::Regime::Turbulent
    } else {
        aerothermal::Regime::Laminar
    })
}

/// Run a model by name and return its named outputs.
pub fn run_model(model: &str, i: &BTreeMap<String, f64>) -> Result<BTreeMap<String, f64>, String> {
    let mut out = BTreeMap::new();
    match model {
        "safety.chamis_retention" => {
            out.insert(
                "retention".into(),
                crate::safety::chamis_retention(
                    get(i, "tg_wet")?,
                    get(i, "temperature")?,
                    get(i, "tg_dry")?,
                    get(i, "reference_temperature")?,
                ),
            );
        }
        "atmosphere.standard" => {
            let a = atmosphere::standard(
                get(i, "altitude_m")?,
                i.get("delta_t_K").copied().unwrap_or(0.0),
            )
            .ok_or("altitude out of range")?;
            out.insert("temperature_K".into(), a.temperature);
            out.insert("pressure_Pa".into(), a.pressure);
            out.insert("density_kg_m3".into(), a.density);
            out.insert("speed_of_sound_m_s".into(), a.speed_of_sound);
            out.insert("viscosity_Pa_s".into(), a.viscosity);
        }
        "aerothermal.recovery_temperature" => {
            let t = get(i, "temperature_K")?;
            let m = get(i, "mach")?;
            out.insert(
                "recovery_temperature_K".into(),
                aerothermal::recovery_temperature(t, m, regime(i)?),
            );
            out.insert(
                "stagnation_temperature_K".into(),
                aerothermal::stagnation_temperature(t, m),
            );
        }
        "aerothermal.flat_plate" => {
            let flow = aerothermal::LocalFlow {
                x: get(i, "x_m")?,
                velocity: get(i, "velocity_m_s")?,
                pressure: get(i, "pressure_Pa")?,
                temperature: get(i, "temperature_K")?,
                mach: get(i, "mach")?,
            };
            let r = aerothermal::flat_plate(&flow, get(i, "wall_temperature_K")?, regime(i)?);
            out.insert("h_W_m2K".into(), r.h);
            out.insert("q_W_m2".into(), r.q_conv);
            out.insert("reynolds_ref".into(), r.reynolds_ref);
        }
        "aerothermal.thin_skin" => {
            let skin = aerothermal::ThinSkin::new(
                get(i, "density_kg_m3")?,
                get(i, "specific_heat_J_kgK")?,
                get(i, "thickness_m")?,
                get(i, "emissivity")?,
            );
            let (h, tr, tamb) = (
                get(i, "h_W_m2K")?,
                get(i, "recovery_temperature_K")?,
                get(i, "ambient_K")?,
            );
            let (dt, duration) = (get(i, "dt_s")?, get(i, "duration_s")?);
            let mut t = get(i, "initial_K")?;
            let steps = (duration / dt).round() as usize;
            for _ in 0..steps {
                t = skin.step(t, dt, h, tr, tamb);
            }
            out.insert("wall_temperature_K".into(), t);
        }
        "aerothermal.stagnation" => {
            let (t, p, m) = (
                get(i, "temperature_K")?,
                get(i, "pressure_Pa")?,
                get(i, "mach")?,
            );
            let s = aerothermal::stagnation(t, p, m);
            out.insert("stagnation_temperature_K".into(), s.temperature);
            out.insert("stagnation_pressure_Pa".into(), s.pressure);
            let shape = if get(i, "cylinder")? != 0.0 {
                aerothermal::Blunt::Cylinder
            } else {
                aerothermal::Blunt::Sphere
            };
            out.insert(
                "h_W_m2K".into(),
                aerothermal::stagnation_h(
                    t,
                    p,
                    m,
                    get(i, "radius_m")?,
                    shape,
                    get(i, "sweep_rad")?,
                ),
            );
        }
        "thermal.wall_semi_infinite" => {
            // A thick single-layer wall heated by convection on one face.
            let layer = thermal::Layer {
                thickness: get(i, "thickness_m")?,
                conductivity: get(i, "conductivity_W_mK")?,
                density: get(i, "density_kg_m3")?,
                specific_heat: get(i, "specific_heat_J_kgK")?,
            };
            let cells = get(i, "cells")? as usize;
            let mut wall = thermal::Wall::new(&[layer], 0.0, cells, get(i, "initial_K")?);
            let (h, tr, dt) = (
                get(i, "h_W_m2K")?,
                get(i, "recovery_temperature_K")?,
                get(i, "dt_s")?,
            );
            let steps = (get(i, "duration_s")? / dt).round() as usize;
            for _ in 0..steps {
                wall.step(dt, h, tr, 0.0);
            }
            out.insert(
                "surface_temperature_K".into(),
                wall.surface_temperature(h, tr),
            );
            out.insert("inner_temperature_K".into(), wall.inner_temperature());
        }
        "structures.flutter_speed" => {
            let fin = structures::FinPlanform {
                root_chord: get(i, "root_chord_m")?,
                tip_chord: get(i, "tip_chord_m")?,
                semi_span: get(i, "semi_span_m")?,
                thickness: get(i, "thickness_m")?,
            };
            let v = structures::flutter_speed(
                &fin,
                structures::FinSection::Plate,
                get(i, "shear_modulus_Pa")?,
                get(i, "pressure_Pa")?,
                get(i, "speed_of_sound_m_s")?,
            );
            out.insert("flutter_speed_m_s".into(), v);
            out.insert("aspect_ratio".into(), fin.aspect_ratio());
        }
        "structures.tube" => {
            let tube = structures::Tube {
                outer_diameter: get(i, "outer_diameter_m")?,
                wall: get(i, "wall_m")?,
            };
            out.insert("area_m2".into(), tube.area());
            out.insert("second_moment_m4".into(), tube.second_moment());
            out.insert(
                "peak_compressive_stress_Pa".into(),
                tube.peak_compressive_stress(
                    get(i, "axial_compression_N")?,
                    get(i, "bending_moment_Nm")?,
                ),
            );
            if let (Some(e), Some(nu)) = (i.get("youngs_modulus_Pa"), i.get("poisson_ratio")) {
                out.insert("buckling_stress_Pa".into(), tube.buckling_stress(*e, *nu));
            }
        }
        "safety.margin_of_safety" => {
            out.insert(
                "margin".into(),
                safety::margin_of_safety(
                    get(i, "allowable")?,
                    get(i, "applied")?,
                    get(i, "factor_of_safety")?,
                ),
            );
        }
        other => return Err(format!("unknown model '{other}'")),
    }
    Ok(out)
}

/// Run one case and compare each expected output.
pub fn run_case(case: &Case) -> Result<Vec<Check>, String> {
    let out = run_model(&case.model, &case.inputs)?;
    case.expected
        .iter()
        .map(|(name, exp)| {
            let actual = *out
                .get(name)
                .ok_or_else(|| format!("{}: model has no output '{name}'", case.id))?;
            let tol = exp
                .abs_tol
                .unwrap_or(0.0)
                .max(exp.rel_tol.unwrap_or(0.0) * exp.value.abs());
            if tol == 0.0 {
                return Err(format!("{}: '{name}' needs rel_tol or abs_tol", case.id));
            }
            Ok(Check {
                output: name.clone(),
                expected: exp.value,
                actual,
                passed: (actual - exp.value).abs() <= tol,
            })
        })
        .collect()
}
