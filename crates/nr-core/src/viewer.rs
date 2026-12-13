//! Self-contained HTML viewer: a 3D model of the rocket coloured by peak
//! temperature, temperature over the flight, structural margin or verdict.

use crate::design::{Design, FinShape, Geometry};
use crate::heating::HeatingResult;
use crate::report::Report;
use crate::shapes;
use crate::strength::StrengthResult;
use serde_json::{json, Value};

const TEMPLATE: &str = include_str!("../assets/viewer.html");

fn fin_outline(shape: &FinShape) -> Vec<[f64; 2]> {
    match shape {
        FinShape::Trapezoid {
            root_chord,
            tip_chord,
            sweep,
            height,
        } => vec![
            [0.0, 0.0],
            [*sweep, *height],
            [sweep + tip_chord, *height],
            [*root_chord, 0.0],
        ],
        FinShape::Elliptical { root_chord, height } => (0..=24)
            .map(|i| {
                let th = std::f64::consts::PI * i as f64 / 24.0;
                [0.5 * root_chord * (1.0 - th.cos()), height * th.sin()]
            })
            .collect(),
        FinShape::Freeform { points } => points.clone(),
    }
}

/// Build the viewer page.
pub fn render(
    design: &Design,
    report: &Report,
    heating: &HeatingResult,
    strength: Option<&StrengthResult>,
    factor_of_safety: f64,
) -> String {
    page(&data(design, report, heating, strength, factor_of_safety))
}

/// The viewer page around `data` (from [`data`]).
pub fn page(data: &Value) -> String {
    // `</` inside the JSON would end the script element early.
    let text = data.to_string().replace("</", "<\\/");
    TEMPLATE.replace("/*DATA*/", &text)
}

/// What the viewer draws: parts, profiles, temperatures and margins.
pub fn data(
    design: &Design,
    report: &Report,
    heating: &HeatingResult,
    strength: Option<&StrengthResult>,
    factor_of_safety: f64,
) -> Value {
    let mut parts = Vec::new();
    let (mut t_lo, mut t_hi, mut t_end) = (f64::INFINITY, f64::NEG_INFINITY, 0.0_f64);
    let mut peak_lo = f64::INFINITY;
    for pr in &report.parts {
        let c = &design.components[pr.component];
        let ph = heating.parts.iter().find(|p| p.component == pr.component);
        let ps = strength.and_then(|s| s.parts.iter().find(|p| p.component == pr.component));
        let mut stations: Vec<(f64, Value)> = Vec::new();
        for s in ph.map(|p| p.stations.as_slice()).unwrap_or(&[]) {
            for h in &s.history {
                t_lo = t_lo.min(h[1]);
                t_end = t_end.max(h[0]);
            }
            t_hi = t_hi.max(s.peak_surface_temperature);
            peak_lo = peak_lo.min(s.peak_surface_temperature);
            let history: Vec<[f64; 2]> = s.history.iter().map(|h| [h[0], h[1]]).collect();
            let chord = if c.length > 0.0 {
                (s.x - c.x) / c.length
            } else {
                0.0
            };
            stations.push((
                s.x,
                json!({
                    "x": s.x,
                    "chord": chord,
                    "span": s.span_fraction,
                    "peak": s.peak_surface_temperature,
                    "history": history,
                }),
            ));
        }
        stations.sort_by(|a, b| a.0.total_cmp(&b.0));
        let stations: Vec<Value> = stations.into_iter().map(|s| s.1).collect();
        let checks: Vec<Value> = pr
            .checks
            .iter()
            .map(|k| json!({"name": k.name, "status": k.status, "detail": k.detail}))
            .collect();
        let mut v = json!({
            "name": pr.name,
            "status": pr.status,
            "material": pr.library_id.clone().or(pr.material.clone()),
            "peak_temperature": pr.peak_surface_temperature,
            "peak_stress": pr.peak_stress,
            "utilisation": pr.utilisation,
            "checks": checks,
            "stations": stations,
            "util_profile": ps.map(|p| p.utilisation_profile.clone()).unwrap_or_default(),
            "fe_map": ps.map(|p| p.fe_map.clone()).unwrap_or_default(),
            "fe_allowable": ps.and_then(|p| p.fe_allowable),
        });
        let n = 32;
        let profile: Option<Vec<[f64; 2]>> = match &c.geometry {
            Geometry::NoseCone {
                shape,
                shape_parameter,
                aft_radius,
                ..
            } => Some(
                (0..=n)
                    .map(|i| {
                        // Cluster points toward the tip where the profile curves most.
                        let f = (i as f64 / n as f64).powi(2);
                        let x = f * c.length;
                        [
                            c.x + x,
                            shapes::radius(shape, x, *aft_radius, c.length, *shape_parameter),
                        ]
                    })
                    .collect(),
            ),
            Geometry::Transition {
                shape,
                fore_radius,
                aft_radius,
                ..
            } => Some(
                (0..=n)
                    .map(|i| {
                        let x = c.length * i as f64 / n as f64;
                        [
                            c.x + x,
                            shapes::transition_radius(
                                shape,
                                x,
                                *fore_radius,
                                *aft_radius,
                                c.length,
                                1.0,
                            ),
                        ]
                    })
                    .collect(),
            ),
            Geometry::Tube { outer_radius, .. } if c.kind == "bodytube" => {
                Some(vec![[c.x, *outer_radius], [c.x + c.length, *outer_radius]])
            }
            _ => None,
        };
        if let Some(p) = profile {
            v["kind"] = json!("body");
            v["profile"] = json!(p);
        } else if let Geometry::FinSet {
            count,
            shape,
            thickness,
            ..
        } = &c.geometry
        {
            let root_radius = c
                .parent
                .and_then(|p| match design.components[p].geometry {
                    Geometry::Tube { outer_radius, .. } => Some(outer_radius),
                    _ => None,
                })
                .unwrap_or_else(|| design.max_radius());
            v["kind"] = json!("fin");
            v["x"] = json!(c.x);
            v["count"] = json!(count);
            v["outline"] = json!(fin_outline(shape));
            v["thickness"] = json!(thickness);
            v["root_chord"] = json!(shape.root_chord());
            v["span"] = json!(shape.height());
            v["root_radius"] = json!(root_radius);
            v["rotation"] = json!(0.0);
        } else {
            v["kind"] = json!("other");
        }
        parts.push(v);
    }
    if !t_lo.is_finite() {
        (t_lo, t_hi) = (273.15, 373.15);
    }
    json!({
        "design": report.design,
        "simulation": report.simulation,
        "max_mach": report.max_mach,
        "status": report.status,
        "assumptions": report.assumptions,
        "warnings": report.warnings,
        "length": design.length(),
        "max_radius": design.max_radius(),
        "factor_of_safety": factor_of_safety,
        "temperature_range": [t_lo, t_hi.max(t_lo + 1.0)],
        // Peak colours span only the peaks, so differences between parts show.
        "peak_range": [peak_lo.min(t_hi), t_hi.max(peak_lo.min(t_hi) + 1.0)],
        "flight_end": t_end,
        "parts": parts,
    })
}
