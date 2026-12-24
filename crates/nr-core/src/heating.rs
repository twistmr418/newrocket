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
use crate::shock;
use crate::thermal::{Layer, Wall};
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
    /// Model fins with 3D conduction (chordwise, spanwise and through the
    /// thickness) instead of separate 1D stations.
    pub fin_conduction: bool,
    /// Model nose cones with 2D axisymmetric conduction (along the profile
    /// and through the wall) instead of separate 1D stations.
    pub nose_conduction: bool,
    /// Heat the windward side: above Mach 1, surfaces are turned further
    /// into the flow by the flight's angle of attack (tangent cone on
    /// noses and the body, tangent wedge on fin faces).
    pub windward: bool,
    /// Steady crosswind the windward side is heated in, m/s: the angle of
    /// attack used is at least atan(crosswind / speed).
    pub gust_speed: f64,
    /// Also heat each body, nose and transition surface station at this
    /// many angles round the rocket, from windward (0°) to leeward (180°),
    /// for a heat map all the way round. 0 heats the windward side only.
    pub around: usize,
}

impl Default for HeatingOptions {
    fn default() -> Self {
        Self {
            transition_reynolds: None,
            nose_tip_radius: 0.002,
            emissivity: 0.85,
            max_dt: 0.02,
            cells: 12,
            fin_conduction: false,
            nose_conduction: false,
            windward: true,
            gust_speed: 0.0,
            around: 0,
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
    /// Temperature halfway through the wall (`wall_thickness`) at the times
    /// of `history`, K.
    #[serde(skip)]
    pub mid: Vec<f64>,
    /// Heat flux into the surface from the air at the times of `history`,
    /// W/m² (negative while the air cools it).
    #[serde(skip)]
    pub flux: Vec<f64>,
    /// The same station round the rocket (`HeatingOptions::around`), from
    /// windward to leeward. Empty when not computed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub around: Vec<AroundResult>,
}

/// One station at one angle round the rocket.
#[derive(Debug, Clone, Serialize)]
pub struct AroundResult {
    /// Angle from the windward side, rad (0 windward, π leeward).
    pub azimuth: f64,
    pub peak_surface_temperature: f64,
    pub peak_inner_temperature: f64,
    /// Surface temperature at the times of the station's `history`, K.
    pub surface: Vec<f64>,
    /// Halfway through the wall, at the inner face, K, and the heat flux,
    /// W/m², at the same times.
    #[serde(skip)]
    pub mid: Vec<f64>,
    #[serde(skip)]
    pub inner: Vec<f64>,
    #[serde(skip)]
    pub flux: Vec<f64>,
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
    /// A fin face behind the nose shock: as `BehindNose`, turned into the
    /// flow as a wedge at angle of attack.
    Fin,
}

/// Slope angle of a nose or transition profile at `x` from its fore end.
fn profile_angle(c: &Component, x: f64) -> f64 {
    let r = |x: f64| c.geometry.radius_at(x, c.length).unwrap_or(0.0);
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
        Geometry::NoseCone {
            thickness,
            flipped: false,
            ..
        } if *thickness > 0.0 => {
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
        // A flipped nose (tail cone) faces aft like a transition.
        Geometry::Transition { thickness, .. }
        | Geometry::Tube { thickness, .. }
        | Geometry::NoseCone { thickness, .. }
            if *thickness > 0.0 && c.is_external() =>
        {
            for f in [0.1, 0.5, 0.9] {
                let x = c.x + f * c.length;
                let mut st = surf(format!("{:.0}% length", f * 100.0), x, x, false, *thickness);
                if c.kind != "bodytube" {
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
                        edge: Edge::Fin,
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

/// `f` over `items` on every core, results in order.
pub(crate) fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(items.len().max(1));
    if threads <= 1 {
        return items.iter().map(f).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut out: Vec<(usize, R)> = std::thread::scope(|sc| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                sc.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(it) = items.get(i) else { break };
                        mine.push((i, f(it)));
                    }
                    mine
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("worker panicked"))
            .collect()
    });
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, r)| r).collect()
}

/// Run the heating analysis for one simulation of a design.
/// Fin sets whose leading edge the nose shock crosses at some point above
/// Mach 1. Where a shock meets a leading edge, shock–shock interference can
/// raise local heating far above the edge's own stagnation value (up to 17×
/// in NASA's hypersonic tests, Keyes and Hains 1973, NASA TN D-7139,
/// NTRS 19730016556); that is not modelled, so this only warns. The nose
/// shock is taken as the straight conical shock of the nose's equivalent
/// cone from its tip.
fn nose_shock_on_fins(design: &Design, main: &FlightBranch, nose_angle: f64) -> Vec<String> {
    let Some(nose) = design.components.iter().find(|c| c.kind == "nosecone") else {
        return Vec::new();
    };
    let Some(mach) = main.column("mach_number") else {
        return Vec::new();
    };
    // Shock half-angle at each distinct Mach number above 1 (to 0.01).
    let mut keys: Vec<i64> = mach
        .iter()
        .filter(|m| m.is_finite() && **m > 1.0)
        .map(|m| (m * 100.0).round() as i64)
        .collect();
    keys.sort_unstable();
    keys.dedup();
    let shocks: Vec<(f64, f64)> = keys
        .iter()
        .filter_map(|k| {
            let m = *k as f64 / 100.0;
            shock::taylor_maccoll_cached(m, nose_angle).map(|(beta, _)| (m, beta))
        })
        .collect();
    let mut out = Vec::new();
    for c in &design.components {
        let Geometry::FinSet { shape, .. } = &c.geometry else {
            continue;
        };
        let Some(parent) = c.parent.map(|p| &design.components[p]) else {
            continue;
        };
        let Some(r_body) = parent.geometry.radius_at(c.x - parent.x, parent.length) else {
            continue;
        };
        let span = shape.height();
        let dx = c.x - nose.x;
        if span <= 0.0 || dx <= 0.0 {
            continue;
        }
        if let Some((m, frac)) = shocks.iter().find_map(|&(m, beta)| {
            let r = dx * beta.tan();
            (r > r_body && r < r_body + span).then_some((m, (r - r_body) / span))
        }) {
            out.push(format!(
                "'{}': the nose shock crosses its leading edge at Mach {m:.2} ({:.0} % of the span out); where a shock meets a leading edge, interference heating can be several times the edge's own stagnation heating, which is not modelled",
                c.name,
                frac * 100.0
            ));
        }
    }
    out
}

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
            "max Mach {max_mach:.2}: above Mach 1, nose and transition surfaces use tangent-cone (Taylor–Maccoll) or Prandtl–Meyer edge conditions, the body and fins the flow behind the nose shock at free-stream pressure; stagnation stations account for the bow shock{}",
            if opts.windward {
                format!("; surfaces are heated on the windward side, turned into the flow by the flight's angle of attack or atan({:.0} m/s crosswind / speed), whichever is larger (tangent cone on the nose and body, tangent wedge on fin faces)", opts.gust_speed)
            } else {
                String::new()
            }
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
    warnings.extend(nose_shock_on_fins(design, &branches[0], nose_angle));
    // Plan every part, then run all stations (each angle round the body
    // too) in parallel: they are independent.
    enum Work<'a> {
        Done,
        Nose2d(f64, Vec<(&'a FlightBranch, usize)>),
        Fin3d(f64, Vec<(&'a FlightBranch, usize)>),
        Stations(Vec<StationSpec>, Vec<(&'a FlightBranch, usize)>),
    }
    let mut parts = Vec::new();
    let mut work: Vec<(Option<WallMaterial>, Work)> = Vec::new();
    for (ci, c) in design.components.iter().enumerate() {
        let specs = stations_for(c, opts);
        if specs.is_empty() {
            continue;
        }
        parts.push(PartHeating {
            component: ci,
            name: c.name.clone(),
            kind: c.kind.clone(),
            material: None,
            skipped: None,
            stations: vec![],
        });
        let mat = match wall_material(c, lib, aliases) {
            Ok(m) => m,
            Err(e) => {
                parts.last_mut().expect("pushed").skipped = Some(e);
                work.push((None, Work::Done));
                continue;
            }
        };
        let history = stage_history(design, branches, c.stage);
        let w = match &c.geometry {
            Geometry::NoseCone {
                thickness,
                flipped: false,
                ..
            } if opts.nose_conduction && *thickness > 0.0 => Work::Nose2d(*thickness, history),
            Geometry::FinSet { thickness, .. } if opts.fin_conduction => {
                Work::Fin3d(*thickness, history)
            }
            _ => Work::Stations(specs, history),
        };
        work.push((Some(mat), w));
    }
    // One job per part (2D/3D conduction) or per station and angle.
    let mut jobs: Vec<(usize, usize, usize)> = Vec::new(); // (part, station, angle)
    for (pi, (_, w)) in work.iter().enumerate() {
        match w {
            Work::Done => {}
            Work::Nose2d(..) | Work::Fin3d(..) => jobs.push((pi, 0, 0)),
            Work::Stations(specs, _) => {
                for (si, spec) in specs.iter().enumerate() {
                    let round = matches!(spec.kind, StationKind::Surface { .. })
                        && !matches!(spec.edge, Edge::Fin)
                        && opts.windward;
                    let n = if opts.around >= 2 && round {
                        opts.around
                    } else {
                        1
                    };
                    jobs.extend((0..n).map(|k| (pi, si, k)));
                }
            }
        }
    }
    let ran = par_map(&jobs, |&(pi, si, k)| {
        let (mat, w) = &work[pi];
        let mat = mat.as_ref().expect("planned with a material");
        let c = &design.components[parts[pi].component];
        match w {
            Work::Nose2d(t, h) => run_nose_2d(c, *t, mat, h, opts),
            Work::Fin3d(t, h) => match &c.geometry {
                Geometry::FinSet { shape, .. } => {
                    run_fin_3d(c, shape, *t, mat, h, opts, nose_angle)
                }
                _ => Vec::new(),
            },
            Work::Stations(specs, h) => {
                let side = if k == 0 {
                    1.0
                } else {
                    (std::f64::consts::PI * k as f64 / (opts.around - 1) as f64).cos()
                };
                vec![run_station(&specs[si], mat, h, opts, nose_angle, side)]
            }
            Work::Done => Vec::new(),
        }
    });
    // Put the results back in order; angle 0 is the station itself.
    let mut results = jobs.iter().zip(ran).peekable();
    for (pi, (mat, w)) in work.into_iter().enumerate() {
        let part = &mut parts[pi];
        match w {
            Work::Done => continue,
            Work::Nose2d(..) | Work::Fin3d(..) => {
                if let Some((_, r)) = results.next() {
                    part.stations = r;
                }
            }
            Work::Stations(specs, _) => {
                for si in 0..specs.len() {
                    let mut angles: Vec<StationResult> = Vec::new();
                    while let Some(((p, s, _), _)) = results.peek() {
                        if *p != pi || *s != si {
                            break;
                        }
                        let (_, mut r) = results.next().expect("peeked");
                        angles.push(r.pop().expect("one station"));
                    }
                    let mut st = angles[0].clone();
                    if angles.len() > 1 {
                        let n = angles.len();
                        st.around = angles
                            .iter()
                            .enumerate()
                            .map(|(k, r)| AroundResult {
                                azimuth: std::f64::consts::PI * k as f64 / (n - 1) as f64,
                                peak_surface_temperature: r.peak_surface_temperature,
                                peak_inner_temperature: r.peak_inner_temperature,
                                surface: r.history.iter().map(|h| h[1]).collect(),
                                mid: r.mid.clone(),
                                inner: r.history.iter().map(|h| h[2]).collect(),
                                flux: r.flux.clone(),
                            })
                            .collect();
                    }
                    part.stations.push(st);
                }
            }
        }
        part.material = mat;
    }
    Ok(HeatingResult {
        parts,
        max_mach,
        warnings,
    })
}

/// A fin set heated as one 3D body (see [`crate::conduction`]). Reports
/// stations at the same places as the 1D model (leading edge, 25 % and 75 %
/// chord at 10, 50 and 90 % span) plus the root bond line at 25, 50 and
/// 75 % chord; "inner" is the mid-plane.
fn run_fin_3d(
    c: &Component,
    shape: &FinShape,
    thickness: f64,
    mat: &WallMaterial,
    hist: &[(&FlightBranch, usize)],
    opts: &HeatingOptions,
    nose_angle: f64,
) -> Vec<StationResult> {
    use crate::conduction::{FinBody, FinConduction};
    let root = shape.root_chord();
    let tip = shape.equivalent_tip_chord();
    let (sweep, le_sweep) = match shape {
        FinShape::Trapezoid { sweep, height, .. } if *height > 0.0 => {
            (*sweep, (sweep / height).atan())
        }
        _ => ((root - tip) / 2.0, 0.0),
    };
    let body = FinBody {
        root_chord: root,
        tip_chord: tip,
        sweep,
        span: shape.height(),
        thickness,
        conductivity: mat.conductivity,
        density: mat.density,
        specific_heat: mat.specific_heat,
        emissivity: opts.emissivity,
    };
    let t_init = hist
        .first()
        .map(|(b, i)| col(b, "air_temperature", *i))
        .filter(|t| t.is_finite())
        .unwrap_or(288.15);
    let (nx, ny, nz) = (24, 10, 12);
    let mut fin = FinConduction::stretched(body.clone(), nx, ny, nz, 2.0, t_init);
    // Reported points: (label, column, row, chord fraction, span fraction).
    let row = |eta: f64| ((eta * ny as f64) as usize).min(ny - 1);
    let col_at = |f: f64| {
        (0..nx)
            .min_by(|&a, &b| {
                (fin.chord_fraction(a) - f)
                    .abs()
                    .total_cmp(&(fin.chord_fraction(b) - f).abs())
            })
            .unwrap_or(0)
    };
    let mut points: Vec<(String, usize, usize)> = Vec::new();
    for eta in [0.1, 0.5, 0.9] {
        let tag = format!("{:.0}% span", eta * 100.0);
        points.push((format!("leading edge, {tag} (3D)"), 0, row(eta)));
        for f in [0.25, 0.75] {
            points.push((
                format!("{:.0}% chord, {tag} (3D)", f * 100.0),
                col_at(f),
                row(eta),
            ));
        }
    }
    for f in [0.25, 0.5, 0.75] {
        points.push((
            format!("root bond line, {:.0}% chord (3D)", f * 100.0),
            col_at(f),
            0,
        ));
    }
    let mut res: Vec<StationResult> = points
        .iter()
        .map(|(label, i, j)| {
            let eta = fin.eta(*j);
            let le_x = c.x + eta * sweep;
            StationResult {
                label: label.clone(),
                x: le_x + if *i == 0 { 0.0 } else { fin.run_length(*i, *j) },
                span_fraction: eta,
                kind: if *i == 0 {
                    StationKind::Stagnation {
                        radius: thickness / 2.0,
                        cylinder: true,
                        sweep: le_sweep,
                    }
                } else {
                    StationKind::Surface {
                        run_length: fin.run_length(*i, *j),
                        cone: false,
                    }
                },
                wall_thickness: thickness,
                peak_surface_temperature: t_init,
                peak_surface_time: 0.0,
                peak_inner_temperature: t_init,
                peak_inner_time: 0.0,
                peak_heat_flux: 0.0,
                history: Vec::new(),
                mid: Vec::new(),
                flux: Vec::new(),
                around: Vec::new(),
            }
        })
        .collect();
    let mut edges = std::collections::HashMap::new();
    let sample_every = (hist.len() / 300).max(1);
    let max_dt = opts.max_dt;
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
        let flow = (
            mid("velocity_total"),
            mid("mach_number"),
            mid("air_temperature"),
            mid("air_pressure"),
            mid("aoa"),
        );
        let ta = flow.2;
        // Films for this flight interval, at the wall temperatures it
        // starts with.
        let mut faces = vec![(0.0, ta); nx * ny];
        for j in 0..ny {
            for i in 0..nx {
                let kind = StationKind::Surface {
                    run_length: fin.run_length(i, j).max(1e-4),
                    cone: false,
                };
                faces[j * nx + i] = film(
                    &kind,
                    Edge::Fin,
                    flow,
                    fin.surface_temperature(i, j),
                    opts,
                    nose_angle,
                    &mut edges,
                    1.0,
                );
            }
        }
        let le_kind = StationKind::Stagnation {
            radius: thickness / 2.0,
            cylinder: true,
            sweep: le_sweep,
        };
        let le = film(
            &le_kind,
            Edge::BehindNose,
            flow,
            t_init,
            opts,
            nose_angle,
            &mut edges,
            1.0,
        );
        let n = (span / slow_step(max_dt, flow.1)).ceil().max(1.0) as usize;
        let dt = span / n as f64;
        for kstep in 0..n {
            fin.step(dt, &|i, j, _| faces[j * nx + i], &|_, _| le, ta);
            let t = t0 + dt * (kstep + 1) as f64;
            for (r, (_, i, j)) in res.iter_mut().zip(&points) {
                let ts = if *i == 0 {
                    fin.edge_temperature(*j)
                } else {
                    fin.surface_temperature(*i, *j)
                };
                let ti = fin.mid_temperature(*i, *j);
                if ts > r.peak_surface_temperature {
                    r.peak_surface_temperature = ts;
                    r.peak_surface_time = t;
                }
                if ti > r.peak_inner_temperature {
                    r.peak_inner_temperature = ti;
                    r.peak_inner_time = t;
                }
                let (h, tr) = if *i == 0 { le } else { faces[j * nx + i] };
                r.peak_heat_flux = r.peak_heat_flux.max(h * (tr - ts));
            }
        }
        if w % sample_every == 0 {
            for (r, (_, i, j)) in res.iter_mut().zip(&points) {
                let ts = if *i == 0 {
                    fin.edge_temperature(*j)
                } else {
                    fin.surface_temperature(*i, *j)
                };
                r.history.push([t1, ts, fin.mid_temperature(*i, *j)]);
                r.mid.push(fin.quarter_temperature(*i, *j));
                let (h, tr) = if *i == 0 { le } else { faces[j * nx + i] };
                r.flux.push(h * (tr - ts));
            }
        }
    }
    res
}

/// Time step for the 2D/3D bodies: the 1D step while the flow heats, a
/// longer one (still implicit and stable) below Mach 0.3, where films are
/// weak and the descent is long.
fn slow_step(max_dt: f64, mach: f64) -> f64 {
    if mach.is_finite() && mach >= 0.3 {
        max_dt
    } else {
        max_dt.max(0.25)
    }
}

/// A nose cone heated as one axisymmetric body (see
/// [`crate::conduction::NoseConduction`]): stagnation heating on the tip
/// ring, cone heating with tangent-cone edge conditions elsewhere. Reports
/// the tip and the 10–90 % length stations of the 1D model plus the aft
/// end (the shoulder joint); "inner" is the inner face.
fn run_nose_2d(
    c: &Component,
    thickness: f64,
    mat: &WallMaterial,
    hist: &[(&FlightBranch, usize)],
    opts: &HeatingOptions,
) -> Vec<StationResult> {
    use crate::conduction::NoseConduction;
    let r = |x: f64| c.geometry.radius_at(x, c.length).unwrap_or(0.0);
    let t_init = hist
        .first()
        .map(|(b, i)| col(b, "air_temperature", *i))
        .filter(|t| t.is_finite())
        .unwrap_or(288.15);
    let (ns, nz) = (40, 12);
    let mut nose = NoseConduction::new(
        &r,
        c.length,
        thickness,
        mat.conductivity,
        mat.density,
        mat.specific_heat,
        opts.emissivity,
        ns,
        nz,
        1.5,
        t_init,
    );
    // Surface angles rounded to 1° so rings share tangent-cone solutions.
    let step = 1f64.to_radians();
    let angle_key: Vec<i64> = (0..ns)
        .map(|i| (profile_angle(c, nose.x(i)) / step).round() as i64)
        .collect();
    let nearest = |x: f64| {
        (0..ns)
            .min_by(|&a, &b| (nose.x(a) - x).abs().total_cmp(&(nose.x(b) - x).abs()))
            .unwrap_or(0)
    };
    let mut points: Vec<(String, usize)> = vec![("tip (2D)".into(), 0)];
    for f in [0.1, 0.3, 0.5, 0.7, 0.9] {
        points.push((
            format!("{:.0}% length (2D)", f * 100.0),
            nearest(f * c.length),
        ));
    }
    points.push(("aft end, shoulder joint (2D)".into(), ns - 1));
    let mut res: Vec<StationResult> = points
        .iter()
        .map(|(label, i)| StationResult {
            label: label.clone(),
            x: c.x + if *i == 0 { 0.0 } else { nose.x(*i) },
            span_fraction: 0.0,
            kind: if *i == 0 {
                StationKind::Stagnation {
                    radius: opts.nose_tip_radius,
                    cylinder: false,
                    sweep: 0.0,
                }
            } else {
                StationKind::Surface {
                    run_length: nose.run_length(*i),
                    cone: true,
                }
            },
            wall_thickness: nose.wall[*i],
            peak_surface_temperature: t_init,
            peak_surface_time: 0.0,
            peak_inner_temperature: t_init,
            peak_inner_time: 0.0,
            peak_heat_flux: 0.0,
            history: Vec::new(),
            mid: Vec::new(),
            flux: Vec::new(),
            around: Vec::new(),
        })
        .collect();
    let mut edges: std::collections::HashMap<
        i64,
        std::collections::HashMap<i64, shock::EdgeRatios>,
    > = Default::default();
    let tip_kind = StationKind::Stagnation {
        radius: opts.nose_tip_radius,
        cylinder: false,
        sweep: 0.0,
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
        let flow = (
            mid("velocity_total"),
            mid("mach_number"),
            mid("air_temperature"),
            mid("air_pressure"),
            mid("aoa"),
        );
        let ta = flow.2;
        let films: Vec<(f64, f64)> = (0..ns)
            .map(|i| {
                let kind = if i == 0 {
                    tip_kind.clone()
                } else {
                    StationKind::Surface {
                        run_length: nose.run_length(i).max(1e-4),
                        cone: true,
                    }
                };
                film(
                    &kind,
                    Edge::Surface(angle_key[i] as f64 * step),
                    flow,
                    nose.surface_temperature(i),
                    opts,
                    0.0,
                    edges.entry(angle_key[i]).or_default(),
                    1.0,
                )
            })
            .collect();
        let n = (span / slow_step(opts.max_dt, flow.1)).ceil().max(1.0) as usize;
        let dt = span / n as f64;
        for kstep in 0..n {
            nose.step(dt, &|i, _| films[i], ta);
            let t = t0 + dt * (kstep + 1) as f64;
            for (r, (_, i)) in res.iter_mut().zip(&points) {
                let ts = nose.surface_temperature(*i);
                let ti = nose.inner_temperature(*i);
                if ts > r.peak_surface_temperature {
                    r.peak_surface_temperature = ts;
                    r.peak_surface_time = t;
                }
                if ti > r.peak_inner_temperature {
                    r.peak_inner_temperature = ti;
                    r.peak_inner_time = t;
                }
                let (h, tr) = films[*i];
                r.peak_heat_flux = r.peak_heat_flux.max(h * (tr - ts));
            }
        }
        if w % sample_every == 0 {
            for (r, (_, i)) in res.iter_mut().zip(&points) {
                let ts = nose.surface_temperature(*i);
                r.history.push([t1, ts, nose.inner_temperature(*i)]);
                r.mid.push(nose.mid_temperature(*i));
                let (h, tr) = films[*i];
                r.flux.push(h * (tr - ts));
            }
        }
    }
    res
}

/// Heat transfer coefficient and recovery temperature at a station for one
/// flight sample (speed, Mach, air temperature, air pressure, angle of
/// attack) and wall temperature `tw`.
#[allow(clippy::too_many_arguments)]
fn film(
    kind: &StationKind,
    edge: Edge,
    (v, m, ta, pa, aoa): (f64, f64, f64, f64, f64),
    tw: f64,
    opts: &HeatingOptions,
    nose_angle: f64,
    edges: &mut std::collections::HashMap<i64, shock::EdgeRatios>,
    side: f64,
) -> (f64, f64) {
    if !(v > 1.0 && m.is_finite() && ta.is_finite() && pa.is_finite()) {
        return (0.0, ta);
    }
    match *kind {
        StationKind::Surface { run_length, cone } => {
            let flow = if m > 1.0 {
                // Angle of attack in quarter degrees, up to 30°.
                let a_key = if opts.windward {
                    let flight = if aoa.is_finite() { aoa.abs() } else { 0.0 };
                    let a = flight.max((opts.gust_speed / v).atan());
                    // `side` is cos(azimuth): 1 windward, −1 leeward.
                    (a.to_degrees().min(30.0) * 4.0 * side).round() as i64
                } else {
                    0
                };
                let key = (m * 500.0).round() as i64 * 1024 + a_key + 512;
                let e = *edges.entry(key).or_insert_with(|| {
                    let mk = key.div_euclid(1024) as f64 / 500.0;
                    let ak = key.rem_euclid(1024) - 512;
                    windward_edge(edge, mk, (ak as f64 / 4.0).to_radians(), nose_angle)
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
}

/// Edge state on the windward side at angle of attack `a`: the surface
/// turned `a` further into the flow.
fn windward_edge(edge: Edge, m: f64, a: f64, nose_angle: f64) -> shock::EdgeRatios {
    match edge {
        Edge::Surface(angle) => shock::tangent_cone(m, angle + a),
        Edge::BehindNose => {
            let e = shock::behind_nose(m, nose_angle);
            shock::compound(e, shock::tangent_cone(e.mach, a))
        }
        Edge::Fin => {
            let e = shock::behind_nose(m, nose_angle);
            shock::compound(e, shock::tangent_wedge(e.mach, a))
        }
    }
}

fn run_station(
    spec: &StationSpec,
    mat: &WallMaterial,
    hist: &[(&FlightBranch, usize)],
    opts: &HeatingOptions,
    nose_angle: f64,
    side: f64,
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
        mid: Vec::new(),
        flux: Vec::new(),
        around: Vec::new(),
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
        let (v, m, ta, pa, aoa) = (
            mid("velocity_total"),
            mid("mach_number"),
            mid("air_temperature"),
            mid("air_pressure"),
            mid("aoa"),
        );
        let tw = wall.temperature[0];
        let (h, tr) = film(
            &spec.kind,
            spec.edge,
            (v, m, ta, pa, aoa),
            tw,
            opts,
            nose_angle,
            &mut edges,
            side,
        );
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
            let ts = wall.surface_temperature(h, tr);
            res.history.push([t1, ts, wall.inner_temperature()]);
            res.mid.push(wall.mid_temperature());
            res.flux.push(h * (tr - ts));
        }
    }
    res
}
