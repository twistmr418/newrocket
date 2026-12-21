//! Self-contained HTML viewer: a 3D model of the rocket coloured by peak
//! temperature, temperature over the flight, structural margin or verdict.

use crate::design::{Design, FinShape, Geometry};
use crate::heating::HeatingResult;
use crate::report::Report;
use crate::shapes;
use crate::strength::StrengthResult;
use serde_json::{json, Value};

const TEMPLATE: &str = include_str!("../assets/viewer.html");

pub fn fin_outline(shape: &FinShape) -> Vec<[f64; 2]> {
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
                    "around": s.around.iter().map(|a| json!({
                        "azimuth": a.azimuth,
                        "peak": a.peak_surface_temperature,
                        "surface": a.surface,
                    })).collect::<Vec<_>>(),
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
            "component": pr.component,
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

/// Profile of a nose, transition or body tube as (x from the tip, radius)
/// points, or `None` for other parts.
pub(crate) fn body_profile(c: &crate::design::Component, n: usize) -> Option<Vec<[f64; 2]>> {
    match &c.geometry {
        Geometry::NoseCone {
            shape,
            shape_parameter,
            aft_radius,
            flipped,
            ..
        } => Some(
            (0..=n)
                .map(|i| {
                    // Cluster points toward the tip where the profile curves most.
                    let f = (i as f64 / n as f64).powi(2);
                    let x = if *flipped { 1.0 - f } else { f } * c.length;
                    let r = shapes::radius(
                        shape,
                        f * c.length,
                        *aft_radius,
                        c.length,
                        *shape_parameter,
                    );
                    [c.x + x, r]
                })
                .collect::<Vec<_>>(),
        )
        .map(|mut p| {
            p.sort_by(|a, b| a[0].total_cmp(&b[0]));
            p
        }),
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
    }
}

/// Every part's shape for the app's 3D scene, indexed like
/// `design.components`: outer bodies as profiles of revolution, fin sets as
/// outlines, and the parts inside (tubes, rings, recovery, motors) as
/// simple solids so a cut-away can show them. Lengths in metres, x from
/// the nose tip.
pub fn geometry(design: &Design, aliases: Option<&crate::materials::Aliases>) -> Value {
    let mut parts = Vec::new();
    for (i, c) in design.components.iter().enumerate() {
        let material = c.material.as_ref().map(|m| m.name.clone());
        let library_id = aliases.and_then(|a| a.resolve_part(&c.name, material.as_deref()));
        let mut v = json!({
            "index": i,
            "id": c.id,
            "name": c.name,
            "kind": c.kind,
            "parent": c.parent,
            "stage": c.stage,
            "x": c.x,
            "length": c.length,
            "mass": c.mass,
            "material": material,
            "library_id": library_id,
        });
        if let Some(a) = &c.appearance {
            v["appearance"] = json!(a);
        }
        let offsets = design.offsets(i);
        if offsets != [[0.0, 0.0]] {
            v["offsets"] = json!(offsets);
        }
        if let Some(p) = body_profile(c, 48) {
            v["shape"] = json!("body");
            v["profile"] = json!(p);
            if let Geometry::NoseCone { thickness, .. }
            | Geometry::Transition { thickness, .. }
            | Geometry::Tube { thickness, .. } = &c.geometry
            {
                v["thickness"] = json!(thickness);
            }
        } else {
            let root_radius = c
                .parent
                .and_then(|p| match design.components[p].geometry {
                    Geometry::Tube { outer_radius, .. } => Some(outer_radius),
                    _ => None,
                })
                .unwrap_or_else(|| design.max_radius());
            match &c.geometry {
                Geometry::FinSet {
                    count,
                    shape,
                    thickness,
                    cant,
                    roll,
                    cross_section,
                    tab,
                    ..
                } => {
                    if let Some([h, l, front]) = tab {
                        v["tab"] = json!({ "height": h, "length": l, "front": front });
                    }
                    v["shape"] = json!("fins");
                    v["count"] = json!(count);
                    v["outline"] = json!(fin_outline(shape));
                    v["thickness"] = json!(thickness);
                    v["cant"] = json!(cant);
                    v["roll"] = json!(roll);
                    v["cross_section"] = json!(cross_section);
                    v["root_radius"] = json!(root_radius);
                }
                Geometry::TubeFinSet {
                    count,
                    outer_radius,
                    thickness,
                    roll,
                } => {
                    v["shape"] = json!("tubefins");
                    v["root_radius"] = json!(root_radius);
                    v["count"] = json!(count);
                    v["outer_radius"] = json!(outer_radius);
                    v["thickness"] = json!(thickness);
                    v["roll"] = json!(roll);
                }
                Geometry::Tube {
                    outer_radius,
                    thickness,
                } => {
                    v["shape"] = json!(if c.kind == "launchlug" { "lug" } else { "tube" });
                    v["outer_radius"] = json!(outer_radius);
                    v["inner_radius"] = json!((outer_radius - thickness).max(0.0));
                }
                Geometry::Ring {
                    outer_radius,
                    inner_radius,
                } => {
                    v["shape"] = json!("ring");
                    v["outer_radius"] = json!(outer_radius);
                    v["inner_radius"] = json!(inner_radius);
                }
                Geometry::Recovery { area, .. } => {
                    v["shape"] = json!("recovery");
                    v["canopy_radius"] = json!((area / std::f64::consts::PI).sqrt());
                }
                Geometry::RailButton {
                    outer_diameter,
                    height,
                    ..
                } => {
                    v["shape"] = json!("railbutton");
                    v["outer_radius"] = json!(0.5 * outer_diameter);
                    v["height"] = json!(height);
                }
                _ => {
                    v["shape"] = json!("other");
                }
            }
        }
        parts.push(v);
    }
    // Motors of the default configuration, inside their mounts.
    let mut motors = Vec::new();
    let config = design.default_config.as_deref();
    for m in &design.motor_mounts {
        let Some(mm) = config.and_then(|c| m.motors.get(c)) else {
            continue;
        };
        let c = &design.components[m.component];
        let length = design.motor_for(mm).map_or(mm.length, |k| k.length);
        motors.push(json!({
            "mount": m.component,
            "name": format!("{} {}", mm.manufacturer, mm.designation),
            "x": c.x + c.length + m.overhang - length,
            "length": length,
            "radius": 0.5 * mm.diameter,
            "count": m.count,
            "offsets": design.offsets(m.component),
        }));
    }
    json!({
        "name": design.name,
        "designer": design.designer,
        "length": design.length(),
        "max_radius": design.max_radius(),
        "parts": parts,
        "motors": motors,
    })
}

/// A stored flight for the 3D replay: every branch (the rocket, then each
/// dropped stage) with time, position, orientation and the readouts the
/// app shows, thinned to at most `max_points` samples per branch, and the
/// flight events.
pub fn flight(design: &Design, sim: usize, max_points: usize) -> Value {
    let Some(s) = design.simulations.get(sim) else {
        return Value::Null;
    };
    let keys = [
        ("time", "time"),
        ("altitude", "altitude"),
        ("east", "position_x"),
        ("north", "position_y"),
        ("zenith", "orientation_theta"),
        ("azimuth", "orientation_phi"),
        ("speed", "velocity_total"),
        ("mach", "mach_number"),
        ("thrust", "thrust_force"),
        ("acceleration", "acceleration_total"),
        ("aoa", "aoa"),
        ("air", "air_temperature"),
        ("pressure", "air_pressure"),
    ];
    let branches: Vec<Value> = s
        .branches
        .iter()
        .filter(|b| !b.is_empty())
        .map(|b| {
            let n = b.len();
            let step = n.div_ceil(max_points.max(2)).max(1);
            let mut idx: Vec<usize> = (0..n).step_by(step).collect();
            if idx.last() != Some(&(n - 1)) {
                idx.push(n - 1);
            }
            let mut cols = serde_json::Map::new();
            for (name, key) in keys {
                if let Some(c) = b.column(key) {
                    cols.insert(
                        name.to_string(),
                        json!(idx.iter().map(|&i| c[i]).collect::<Vec<_>>()),
                    );
                }
            }
            let events: Vec<Value> = b
                .events
                .iter()
                .map(|e| {
                    let part = e
                        .source
                        .as_ref()
                        .and_then(|id| design.components.iter().position(|c| &c.id == id));
                    json!({"time": e.time, "kind": e.kind, "part": part})
                })
                .collect();
            json!({"name": b.name, "columns": cols, "events": events})
        })
        .collect();
    json!({
        "name": s.name,
        "summary": s.summary,
        "branches": branches,
    })
}

/// Monte Carlo landings for the app's landing map: every landing point
/// (east, north in metres from the pad), and per body the mean point, the
/// 1σ ellipse and the radii holding 50 % and 95 % of the landings, plus
/// apogee and landing-speed statistics.
pub fn landings(results: &crate::montecarlo::Results) -> Value {
    let stats = |s: Option<crate::montecarlo::Stats>| {
        s.map(|s| {
            json!({"mean": s.mean, "sd": s.sd, "min": s.min, "max": s.max,
                   "p05": s.quantile(0.05), "p95": s.quantile(0.95)})
        })
    };
    let points: Vec<Value> = results
        .runs
        .iter()
        .filter(|r| r.error.is_none())
        .flat_map(|r| {
            r.landings.iter().map(move |l| {
                json!({"body": l.body, "east": l.east, "north": l.north,
                       "speed": l.speed, "apogee": r.apogee})
            })
        })
        .collect();
    let bodies: Vec<Value> = results
        .dispersions()
        .iter()
        .map(|d| {
            json!({
                "body": d.body, "n": d.n,
                "mean_east": d.mean_east, "mean_north": d.mean_north,
                "sigma_major": d.sigma_major, "sigma_minor": d.sigma_minor,
                "major_bearing": d.major_bearing,
                "r50": d.containment_radius(0.5), "r95": d.containment_radius(0.95),
                "mean_range": d.mean_range(),
            })
        })
        .collect();
    json!({
        "runs": results.runs.len(),
        "failed": results.failed(),
        "points": points,
        "bodies": bodies,
        "apogee": stats(results.apogee()),
        "landing_velocity": stats(results.landing_velocity()),
        "max_mach": stats(results.max_mach()),
    })
}
