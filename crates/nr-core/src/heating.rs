//! Aerodynamic heating of every external part along a stored flight.
//!
//! Each part gets surface stations. Each station has a convective model
//! (flat plate or cone with Eckert reference temperature, or a stagnation
//! point for nose tips and fin leading edges) and a 1D wall that is stepped
//! through the flight's Mach, altitude and air-temperature history.

use crate::aerothermal::{self, Blunt, LocalFlow, Regime};
use crate::constants::{GAMMA_AIR, R_AIR};
use crate::design::{Component, Design, FinShape, FlightBranch, Geometry};
use crate::materials::{Aliases, Library};
use crate::thermal::{Layer, Wall};
use crate::{shapes, shock};
use serde::Serialize;

/// Analysis options.
#[derive(Debug, Clone)]
pub struct HeatingOptions {
    /// Transition Reynolds number; `None` treats every boundary layer as
    /// turbulent (conservative default).
    pub transition_reynolds: Option<f64>,
    /// Nose-tip radius for stagnation heating, m. OpenRocket noses are
    /// sharp; real tips are slightly rounded.
    pub nose_tip_radius: f64,
    /// Surface emissivity.
    pub emissivity: f64,
    /// Largest wall time step, s.
    pub max_dt: f64,
    /// Cells through each wall.
    pub cells: usize,
}

impl Default for HeatingOptions {
    fn default() -> Self {
        Self {
            transition_reynolds: None,
            nose_tip_radius: 0.002,
            emissivity: 0.85,
            max_dt: 0.02,
            cells: 12,
        }
    }
}

/// Where and how a station is heated.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StationKind {
    /// Boundary-layer heating at `run_length` from the start of the boundary layer.
    Surface { run_length: f64, cone: bool },
    /// Stagnation heating on a rounded tip or edge.
    Stagnation {
        radius: f64,
        cylinder: bool,
        sweep: f64,
    },
}

/// Thermal properties used for a part, and where they came from.
#[derive(Debug, Clone, Serialize)]
pub struct WallMaterial {
    pub design_name: String,
    /// Library entry used, if any.
    pub library_id: Option<String>,
    pub density: f64,
    pub conductivity: f64,
    pub specific_heat: f64,
}

/// Heating history of one station.
#[derive(Debug, Clone, Serialize)]
pub struct StationResult {
    pub label: String,
    /// Absolute axial position from the nose tip, m.
    pub x: f64,
    /// Fraction of the fin span (0 at root) for fin stations, else 0.
    pub span_fraction: f64,
    pub kind: StationKind,
    /// Wall thickness modelled, m.
    pub wall_thickness: f64,
    pub peak_surface_temperature: f64,
    pub peak_surface_time: f64,
    pub peak_inner_temperature: f64,
    pub peak_inner_time: f64,
    pub peak_heat_flux: f64,
    /// Down-sampled history: time (s), surface T (K), inner T (K).
    pub history: Vec<[f64; 3]>,
}

/// Heating of one part.
#[derive(Debug, Clone, Serialize)]
pub struct PartHeating {
    pub component: usize,
    pub name: String,
    pub kind: String,
    pub material: Option<WallMaterial>,
    /// Why the part was not analysed, if it was not.
    pub skipped: Option<String>,
    pub stations: Vec<StationResult>,
}

impl PartHeating {
    pub fn peak_surface(&self) -> Option<(f64, f64)> {
        self.stations
            .iter()
            .map(|s| (s.peak_surface_temperature, s.peak_surface_time))
            .max_by(|a, b| a.0.total_cmp(&b.0))
    }
    pub fn peak_inner(&self) -> Option<(f64, f64)> {
        self.stations
            .iter()
            .map(|s| (s.peak_inner_temperature, s.peak_inner_time))
            .max_by(|a, b| a.0.total_cmp(&b.0))
    }
}

/// Heating results for a whole design and flight.
#[derive(Debug, Clone, Serialize)]
pub struct HeatingResult {
    pub parts: Vec<PartHeating>,
    pub max_mach: f64,
    pub warnings: Vec<String>,
}

/// Resolve wall thermal properties for a part.
pub fn wall_material(
    c: &Component,
    lib: &Library,
    aliases: &Aliases,
) -> Result<WallMaterial, String> {
    let m = c.material.as_ref().ok_or("no material in design")?;
    let id = aliases
        .resolve_part(&c.name, Some(&m.name))
        .ok_or_else(|| {
            format!(
                "material '{}' not in library; add an alias or assign one with --assign",
                m.name
            )
        })?;
    let entry = lib
        .get(id)
        .ok_or_else(|| format!("alias points to missing library entry '{id}'"))?;
    let at = 293.15;
    let k = entry
        .property_at("conductivity", at)
        .map_err(|_| format!("'{id}' has no conductivity"))?;
    let cp = entry
        .property_at("specific_heat", at)
        .map_err(|_| format!("'{id}' has no specific heat"))?;
    let rho = if m.kind == "bulk" && m.density > 0.0 {
        m.density
    } else {
        entry
            .property_at("density", at)
            .map_err(|_| format!("'{id}' has no density"))?
    };
    Ok(WallMaterial {
        design_name: m.name.clone(),
        library_id: Some(id.to_string()),
        density: rho,
        conductivity: k,
        specific_heat: cp,
    })
}

struct StationSpec {
    label: String,
    x: f64,
    span_fraction: f64,
    kind: StationKind,
    thickness: f64,
    /// How the boundary-layer edge state follows from the free stream
    /// above Mach 1.
    edge: Edge,
}

/// Supersonic edge model for a surface station.
#[derive(Debug, Clone, Copy)]
enum Edge {
    /// Tangent cone (compression) or Prandtl–Meyer expansion at this
    /// surface angle to the flow, rad.
    Surface(f64),
    /// Behind the nose shock: free-stream pressure, less total pressure.
    BehindNose,
}

/// Slope angle of a nose or transition profile at `x` from its fore end.
fn profile_angle(c: &Component, x: f64) -> f64 {
    let r = |x: f64| match &c.geometry {
        Geometry::NoseCone {
            shape,
            shape_parameter,
            aft_radius,
            ..
        } => shapes::radius(shape, x, *aft_radius, c.length, *shape_parameter),
        Geometry::Transition {
            shape,
            fore_radius,
            aft_radius,
            ..
        } => shapes::transition_radius(shape, x, *fore_radius, *aft_radius, c.length, 1.0),
        _ => 0.0,
    };
    let h = (1e-3 * c.length).max(1e-6);
    let (a, b) = ((x - h).max(0.0), (x + h).min(c.length));
    if b <= a {
        return 0.0;
    }
    ((r(b) - r(a)) / (b - a)).atan()
}

fn stations_for(c: &Component, opts: &HeatingOptions) -> Vec<StationSpec> {
    let mut v = Vec::new();
    let surf = |label: String, x: f64, run: f64, cone: bool, t: f64| StationSpec {
        label,
        x,
        span_fraction: 0.0,
        kind: StationKind::Surface {
            run_length: run.max(1e-4),
            cone,
        },
        thickness: t,
        edge: Edge::BehindNose,
    };
    match &c.geometry {
        Geometry::NoseCone { thickness, .. } if *thickness > 0.0 => {
            v.push(StationSpec {
                label: "tip".into(),
                x: c.x,
                span_fraction: 0.0,
                kind: StationKind::Stagnation {
                    radius: opts.nose_tip_radius,
                    cylinder: false,
                    sweep: 0.0,
                },
                thickness: *thickness,
                edge: Edge::BehindNose,
            });
            for f in [0.1, 0.3, 0.5, 0.7, 0.9] {
                let s = f * c.length;
                let mut st = surf(
                    format!("{:.0}% length", f * 100.0),
                    c.x + s,
                    s,
                    true,
                    *thickness,
                );
                st.edge = Edge::Surface(profile_angle(c, s));
                v.push(st);
            }
        }
        Geometry::Transition { thickness, .. } | Geometry::Tube { thickness, .. }
            if *thickness > 0.0 && c.is_external() =>
        {
            for f in [0.1, 0.5, 0.9] {
                let x = c.x + f * c.length;
                let mut st = surf(format!("{:.0}% length", f * 100.0), x, x, false, *thickness);
                if c.kind == "transition" {
                    st.edge = Edge::Surface(profile_angle(c, f * c.length));
                }
                v.push(st);
            }
        }
        Geometry::FinSet {
            shape, thickness, ..
        } if *thickness > 0.0 => {
            let half = 0.5 * thickness;
            // Leading-edge sweep and its axial offset at the tip.
            let (le_sweep, le_offset) = match shape {
                FinShape::Trapezoid { sweep, height, .. } if *height > 0.0 => {
                    ((sweep / height).atan(), *sweep)
                }
                _ => (0.0, 0.0),
            };
            for eta in [0.1, 0.5, 0.9] {
                let le_x = c.x + eta * le_offset;
                let chord = match shape {
                    FinShape::Trapezoid {
                        root_chord,
                        tip_chord,
                        ..
                    } => root_chord + eta * (tip_chord - root_chord),
                    FinShape::Elliptical { root_chord, .. } => {
                        root_chord * (1.0 - eta * eta).sqrt()
                    }
                    FinShape::Freeform { .. } => shape.root_chord() * (1.0 - eta),
                };
                let tag = format!("{:.0}% span", eta * 100.0);
                v.push(StationSpec {
                    label: format!("leading edge, {tag}"),
                    x: le_x,
                    span_fraction: eta,
                    kind: StationKind::Stagnation {
                        radius: half,
                        cylinder: true,
                        sweep: le_sweep,
                    },
                    thickness: half,
                    edge: Edge::BehindNose,
                });
                for f in [0.25, 0.75] {
                    let run = f * chord.max(1e-3);
                    v.push(StationSpec {
                        label: format!("{:.0}% chord, {tag}", f * 100.0),
                        x: le_x + run,
                        span_fraction: eta,
                        kind: StationKind::Surface {
                            run_length: run,
                            cone: false,
                        },
                        thickness: half,
                        edge: Edge::BehindNose,
                    });
                }
            }
        }
        _ => {}
    }
    v
}

/// Flight history a part in `stage` experiences: the main branch until a
/// branch named after the stage starts, then that branch.
fn stage_history<'a>(
    design: &Design,
    branches: &'a [FlightBranch],
    stage: usize,
) -> Vec<(&'a FlightBranch, usize)> {
    let main = &branches[0];
    let mut idx: Vec<(&FlightBranch, usize)> = Vec::new();
    let own = design
        .stages
        .get(stage)
        .and_then(|s| branches.iter().skip(1).find(|b| b.name == s.name));
    let switch_t = own.and_then(|b| b.column("time").and_then(|t| t.first().copied()));
    let times = main.column("time").unwrap_or(&[]);
    for (i, t) in times.iter().enumerate() {
        if switch_t.is_some_and(|s| *t >= s) {
            break;
        }
        idx.push((main, i));
    }
    if let Some(b) = own {
        idx.extend((0..b.len()).map(|i| (b, i)));
    }
    idx
}

fn col(b: &FlightBranch, name: &str, i: usize) -> f64 {
    b.column(name)
        .and_then(|c| c.get(i))
        .copied()
        .unwrap_or(f64::NAN)
}

/// Run the heating analysis for one simulation of a design.
pub fn analyse(
    design: &Design,
    sim: usize,
    lib: &Library,
    aliases: &Aliases,
    opts: &HeatingOptions,
) -> Result<HeatingResult, String> {
    let simulation = design
        .simulations
        .get(sim)
        .ok_or_else(|| format!("no simulation {sim}"))?;
    let branches = &simulation.branches;
    if branches.is_empty() || branches[0].is_empty() {
        return Err(format!(
            "simulation '{}' has no stored flight data; run it in OpenRocket and save",
            simulation.name
        ));
    }
    for need in [
        "time",
        "velocity_total",
        "mach_number",
        "air_temperature",
        "air_pressure",
    ] {
        if branches[0].column(need).is_none() {
            return Err(format!("flight data has no '{need}' column"));
        }
    }
    let max_mach = branches
        .iter()
        .filter_map(|b| b.max("mach_number"))
        .fold(0.0, f64::max);
    let mut warnings = Vec::new();
    if max_mach > 1.0 {
        warnings.push(format!(
            "max Mach {max_mach:.2}: above Mach 1, nose and transition surfaces use tangent-cone (Taylor–Maccoll) or Prandtl–Meyer edge conditions, the body and fins the flow behind the nose shock at free-stream pressure; stagnation stations account for the bow shock"
        ));
    }
    // Equivalent cone of the nose, for the total pressure its shock takes
    // from the flow along the body.
    let nose_angle = design
        .components
        .iter()
        .find(|c| c.kind == "nosecone")
        .and_then(|c| match c.geometry {
            Geometry::NoseCone { aft_radius, .. } if c.length > 0.0 => {
                Some((aft_radius / c.length).atan())
            }
            _ => None,
        })
        .unwrap_or(0.0);
    let mut parts = Vec::new();
    for (ci, c) in design.components.iter().enumerate() {
        let specs = stations_for(c, opts);
        if specs.is_empty() {
            continue;
        }
        let mut part = PartHeating {
            component: ci,
            name: c.name.clone(),
            kind: c.kind.clone(),
            material: None,
            skipped: None,
            stations: vec![],
        };
        let mat = match wall_material(c, lib, aliases) {
            Ok(m) => m,
            Err(e) => {
                part.skipped = Some(e);
                parts.push(part);
                continue;
            }
        };
        let history = stage_history(design, branches, c.stage);
        for spec in specs {
            part.stations
                .push(run_station(&spec, &mat, &history, opts, nose_angle));
        }
        part.material = Some(mat);
        parts.push(part);
    }
    Ok(HeatingResult {
        parts,
        max_mach,
        warnings,
    })
}

fn run_station(
    spec: &StationSpec,
    mat: &WallMaterial,
    hist: &[(&FlightBranch, usize)],
    opts: &HeatingOptions,
    nose_angle: f64,
) -> StationResult {
    // Edge ratios depend only on Mach number here: cache them.
    let mut edges: std::collections::HashMap<i64, shock::EdgeRatios> = Default::default();
    let layer = Layer {
        thickness: spec.thickness,
        conductivity: mat.conductivity,
        density: mat.density,
        specific_heat: mat.specific_heat,
    };
    let t_init = hist
        .first()
        .map(|(b, i)| col(b, "air_temperature", *i))
        .filter(|t| t.is_finite())
        .unwrap_or(288.15);
    let mut wall = Wall::new(&[layer], opts.emissivity, opts.cells, t_init);
    let mut res = StationResult {
        label: spec.label.clone(),
        x: spec.x,
        span_fraction: spec.span_fraction,
        kind: spec.kind.clone(),
        wall_thickness: spec.thickness,
        peak_surface_temperature: t_init,
        peak_surface_time: 0.0,
        peak_inner_temperature: t_init,
        peak_inner_time: 0.0,
        peak_heat_flux: 0.0,
        history: Vec::new(),
    };
    let sample_every = (hist.len() / 300).max(1);
    for w in 1..hist.len() {
        let (b0, i0) = hist[w - 1];
        let (b1, i1) = hist[w];
        let (t0, t1) = (col(b0, "time", i0), col(b1, "time", i1));
        let span = t1 - t0;
        if span.is_nan() || span <= 0.0 {
            continue;
        }
        let mid = |n: &str| {
            let (a, b) = (col(b0, n, i0), col(b1, n, i1));
            if a.is_finite() && b.is_finite() {
                0.5 * (a + b)
            } else if b.is_finite() {
                b
            } else {
                a
            }
        };
        let (v, m, ta, pa) = (
            mid("velocity_total"),
            mid("mach_number"),
            mid("air_temperature"),
            mid("air_pressure"),
        );
        let (h, tr) = if v > 1.0 && m.is_finite() && ta.is_finite() && pa.is_finite() {
            match spec.kind {
                StationKind::Surface { run_length, cone } => {
                    let flow = if m > 1.0 {
                        let key = (m * 500.0).round() as i64;
                        let e = *edges.entry(key).or_insert_with(|| {
                            let mk = key as f64 / 500.0;
                            match spec.edge {
                                Edge::Surface(angle) => shock::tangent_cone(mk, angle),
                                Edge::BehindNose => shock::behind_nose(mk, nose_angle),
                            }
                        });
                        let te = ta * e.temperature;
                        LocalFlow {
                            x: run_length,
                            velocity: e.mach * (GAMMA_AIR * R_AIR * te).sqrt(),
                            pressure: pa * e.pressure,
                            temperature: te,
                            mach: e.mach,
                        }
                    } else {
                        LocalFlow {
                            x: run_length,
                            velocity: v,
                            pressure: pa,
                            temperature: ta,
                            mach: m,
                        }
                    };
                    let tw = wall.temperature[0];
                    let lam = aerothermal::flat_plate(&flow, tw, Regime::Laminar);
                    let turbulent = opts
                        .transition_reynolds
                        .is_none_or(|re| lam.reynolds_ref > re);
                    let r = if turbulent {
                        if cone {
                            aerothermal::sharp_cone(&flow, tw, Regime::Turbulent)
                        } else {
                            aerothermal::flat_plate(&flow, tw, Regime::Turbulent)
                        }
                    } else if cone {
                        aerothermal::sharp_cone(&flow, tw, Regime::Laminar)
                    } else {
                        lam
                    };
                    (r.h, r.t_recovery)
                }
                StationKind::Stagnation {
                    radius,
                    cylinder,
                    sweep,
                } => {
                    let shape = if cylinder {
                        Blunt::Cylinder
                    } else {
                        Blunt::Sphere
                    };
                    (
                        aerothermal::stagnation_h(ta, pa, m, radius, shape, sweep),
                        aerothermal::stagnation_temperature(ta, m),
                    )
                }
            }
        } else {
            (0.0, ta)
        };
        let n = (span / opts.max_dt).ceil().max(1.0) as usize;
        let dt = span / n as f64;
        for k in 0..n {
            wall.step(dt, h, tr, ta);
            let t = t0 + dt * (k + 1) as f64;
            let ts = wall.surface_temperature(h, tr);
            let ti = wall.inner_temperature();
            if ts > res.peak_surface_temperature {
                res.peak_surface_temperature = ts;
                res.peak_surface_time = t;
            }
            if ti > res.peak_inner_temperature {
                res.peak_inner_temperature = ti;
                res.peak_inner_time = t;
            }
            res.peak_heat_flux = res.peak_heat_flux.max(h * (tr - ts));
        }
        if w % sample_every == 0 {
            res.history.push([
                t1,
                wall.surface_temperature(h, tr),
                wall.inner_temperature(),
            ]);
        }
    }
    res
}
