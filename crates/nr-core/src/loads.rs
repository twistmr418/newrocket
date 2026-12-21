//! Flight loads along the airframe: axial compression and bending moment at
//! every station, at every stored time step from lift-off to apogee.
//!
//! Model (rigid body, quasi-static):
//! - Mass is spread uniformly over each part's length. Parts whose ancestor
//!   overrides the mass of its children are skipped. The motor mass is the
//!   flight's total mass minus the dry mass and sits on the aftmost motor tube
//!   of the attached stages.
//! - Axial: N(x) = m_fwd(x)·(T − D)/M + D. All drag is put at the nose, which
//!   is conservative for every station.
//! - Lateral: normal force F = q·A_ref·C_Nα·α. The angle α is the larger of the
//!   stored angle of attack and a design gust, atan(w/V). The nose carries
//!   C_Nα = 2 (Barrowman) at its own centre of pressure. The fin sets carry the
//!   rest, split by planform area. Inertial relief comes from lateral and
//!   angular acceleration about the centre of mass.

use crate::constants::R_AIR;
use crate::design::{Design, FlightBranch, Geometry};
use serde::Serialize;

#[derive(Debug, Clone)]
pub struct LoadOptions {
    /// Design crosswind gust, m/s. 9 m/s ≈ 20 mph, the usual launch wind limit.
    pub gust_speed: f64,
    /// Cap on the angle of attack used, rad (linear aerodynamics stop here).
    pub max_aoa: f64,
    /// Number of axial bins.
    pub bins: usize,
}

impl Default for LoadOptions {
    fn default() -> Self {
        Self {
            gust_speed: 9.0,
            max_aoa: 15f64.to_radians(),
            bins: 300,
        }
    }
}

/// Force on one fin of a set.
#[derive(Debug, Clone, Serialize)]
pub struct FinLoad {
    pub component: usize,
    /// Normal force on the most loaded fin, N.
    pub force_per_fin: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LoadSample {
    pub time: f64,
    pub mach: f64,
    pub velocity: f64,
    /// Dynamic pressure, Pa.
    pub q: f64,
    /// Static pressure, Pa.
    pub pressure: f64,
    /// Air temperature, K.
    pub air_temperature: f64,
    /// Angle of attack used, rad.
    pub aoa: f64,
    pub thrust: f64,
    pub drag: f64,
    pub mass: f64,
    /// Centre of gravity, m from the nose, and pitch inertia about it,
    /// kg·m², of everything still attached.
    pub cg: f64,
    pub pitch_inertia: f64,
    /// Axial compression at each station, N (negative = tension).
    pub axial: Vec<f64>,
    /// Bending moment at each station, N·m.
    pub moment: Vec<f64>,
    pub fins: Vec<FinLoad>,
    /// Centre of pressure of the modelled normal forces, m from the nose.
    pub cp_model: Option<f64>,
    /// OpenRocket's stored centre of pressure, m from the nose.
    pub cp_openrocket: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LoadResult {
    /// Station positions from the nose tip, m.
    pub stations: Vec<f64>,
    pub samples: Vec<LoadSample>,
    pub warnings: Vec<String>,
}

impl LoadResult {
    /// Index of the station nearest to x.
    pub fn station(&self, x: f64) -> usize {
        let n = self.stations.len() - 1;
        let dx = self.stations[n] / n as f64;
        ((x / dx).round().max(0.0) as usize).min(n)
    }
}

fn col(b: &FlightBranch, name: &str, i: usize) -> f64 {
    b.column(name)
        .and_then(|c| c.get(i))
        .copied()
        .unwrap_or(f64::NAN)
}

const FINS: [&str; 3] = ["trapezoidfinset", "ellipticalfinset", "freeformfinset"];

/// Nose centre of pressure as a fraction of its length.
fn nose_cp_fraction(shape: &str) -> f64 {
    match shape {
        "conical" => 2.0 / 3.0,
        "ogive" => 0.466,
        "ellipsoid" => 0.333,
        _ => 0.5,
    }
}

/// Compute load histories for one simulation.
pub fn analyse(design: &Design, sim: usize, opts: &LoadOptions) -> Result<LoadResult, String> {
    let simulation = design
        .simulations
        .get(sim)
        .ok_or_else(|| format!("no simulation {sim}"))?;
    let branches = &simulation.branches;
    let main = branches
        .first()
        .filter(|b| !b.is_empty())
        .ok_or("simulation has no stored flight data")?;
    for need in [
        "time",
        "velocity_total",
        "mass",
        "air_pressure",
        "air_temperature",
    ] {
        if main.column(need).is_none() {
            return Err(format!("flight data has no '{need}' column"));
        }
    }
    let mut warnings = Vec::new();
    let length = design.length();
    let n = opts.bins.max(10);
    let dx = length / n as f64;
    let stations: Vec<f64> = (0..=n).map(|k| k as f64 * dx).collect();
    let a_ref = std::f64::consts::PI * design.max_radius().powi(2);

    // Stage separation times on the main branch.
    let switch: Vec<Option<f64>> = design
        .stages
        .iter()
        .enumerate()
        .map(|(i, s)| {
            if i == 0 {
                return None;
            }
            // Newer OpenRocket versions store the whole history in a stage's
            // branch, so its separation event, not its first sample, marks
            // when it leaves the stack.
            let own = branches.iter().skip(1).find(|b| b.name == s.name)?;
            own.events
                .iter()
                .chain(main.events.iter())
                .find(|e| {
                    e.kind == "stageseparation" && e.source.as_deref().is_none_or(|src| src == s.id)
                })
                .map(|e| e.time)
                .or_else(|| own.column("time").and_then(|t| t.first().copied()))
        })
        .collect();

    // Parts whose mass is already counted by an ancestor's override.
    let covered = |mut i: usize| -> bool {
        while let Some(p) = design.components[i].parent {
            if design.components[p].overrides_children {
                return true;
            }
            i = p;
        }
        false
    };

    // Dry mass bins per stage.
    let mut dry = vec![vec![0.0; n]; design.stages.len().max(1)];
    for (i, c) in design.components.iter().enumerate() {
        if c.mass <= 0.0 || covered(i) {
            continue;
        }
        let last = dry.len() - 1;
        let bins = &mut dry[c.stage.min(last)];
        // Spread over a window centred on the part's CG so its CG is kept.
        let centre = c.x + c.cg;
        let half = c
            .length
            .min(2.0 * c.cg)
            .min(2.0 * (c.length - c.cg))
            .max(0.0)
            * 0.5;
        let (a, b) = ((centre - half).max(0.0), (centre + half).min(length));
        if b - a < dx {
            let k = ((centre / dx) as usize).min(n - 1);
            bins[k] += c.mass;
        } else {
            for (k, slot) in bins.iter_mut().enumerate() {
                let (lo, hi) = (k as f64 * dx, (k + 1) as f64 * dx);
                let overlap = (hi.min(b) - lo.max(a)).max(0.0);
                *slot += c.mass * overlap / (b - a);
            }
        }
    }
    // Aftmost motor tube of each stage.
    let motor_tube: Vec<Option<(f64, f64)>> = (0..dry.len())
        .map(|s| {
            design
                .components
                .iter()
                .filter(|c| c.stage == s && c.kind == "innertube")
                .map(|c| (c.x, c.x + c.length))
                .max_by(|a, b| a.1.total_cmp(&b.1))
        })
        .collect();

    let nose = design.components.iter().find(|c| c.kind == "nosecone");
    let nose_cp = nose.map(|c| match &c.geometry {
        Geometry::NoseCone { shape, .. } => c.x + nose_cp_fraction(shape) * c.length,
        _ => c.x + 0.5 * c.length,
    });
    let mut fin_sets: Vec<(usize, f64, f64, f64, usize)> = design
        .components
        .iter()
        .enumerate()
        .filter_map(|(i, c)| match &c.geometry {
            Geometry::FinSet { count, shape, .. } if FINS.contains(&c.kind.as_str()) => {
                let per = (*count as f64 / 2.0).max(1.0);
                Some((
                    i,
                    per * shape.area(),
                    c.x + shape.centroid_x(),
                    per,
                    c.stage,
                ))
            }
            _ => None,
        })
        .collect();
    // Tube fins have no blade area to share the lift by, so a design with
    // them shares it by each set's own low-speed lift slope instead. Every
    // tube lifts in the plane of the airflow, so each carries an equal part.
    if design.components.iter().any(|c| c.kind == "tubefinset") {
        let lift = crate::aero::normal_force(design, 0.3, 0.0, None, &[]);
        for p in &lift.parts {
            let c = &design.components[p.component];
            if let Geometry::TubeFinSet { count, .. } = &c.geometry {
                let per = *count as f64 * design.copies(p.component);
                fin_sets.push((p.component, p.cna, p.cp, per.max(1.0), c.stage));
            } else if let Some(f) = fin_sets.iter_mut().find(|f| f.0 == p.component) {
                f.1 = p.cna;
            }
        }
    }
    if main.column("cna").is_none() {
        warnings.push("flight data has no C_Nα column; bending loads not computed".into());
    }

    // Stop at apogee or the first recovery deployment.
    let end = main
        .events
        .iter()
        .filter(|e| e.kind == "apogee" || e.kind == "recoverydevicedeployment")
        .map(|e| e.time)
        .fold(f64::INFINITY, f64::min);

    let times = main.column("time").unwrap_or(&[]);
    let mut samples = Vec::new();
    for (i, &t) in times.iter().enumerate() {
        if t > end {
            break;
        }
        let attached: Vec<bool> = (0..dry.len())
            .map(|s| switch.get(s).copied().flatten().is_none_or(|ts| t < ts))
            .collect();
        let v = col(main, "velocity_total", i);
        let m_flight = col(main, "mass", i);
        let (p, tair) = (
            col(main, "air_pressure", i),
            col(main, "air_temperature", i),
        );
        if !(v.is_finite() && m_flight > 0.0 && p > 0.0 && tair > 0.0) {
            continue;
        }
        let thrust = col(main, "thrust_force", i).max(0.0);
        let thrust = if thrust.is_finite() { thrust } else { 0.0 };
        let drag = col(main, "drag_force", i);
        let drag = if drag.is_finite() { drag } else { 0.0 };

        // Mass bins for the attached stages, with the motor.
        let mut bins = vec![0.0; n];
        for (s, d) in dry.iter().enumerate() {
            if attached[s] {
                bins.iter_mut().zip(d).for_each(|(b, m)| *b += m);
            }
        }
        let dry_total: f64 = bins.iter().sum();
        if dry_total > m_flight {
            bins.iter_mut().for_each(|b| *b *= m_flight / dry_total);
        } else if let Some((a, b)) = (0..dry.len())
            .rev()
            .filter(|s| attached[*s])
            .find_map(|s| motor_tube[s])
        {
            let extra = m_flight - dry_total;
            let (ka, kb) = (
                ((a / dx) as usize).min(n - 1),
                ((b / dx) as usize).min(n - 1),
            );
            let w = (kb - ka + 1) as f64;
            for slot in &mut bins[ka..=kb] {
                *slot += extra / w;
            }
        }
        let mass: f64 = bins.iter().sum();
        let centre = |k: usize| (k as f64 + 0.5) * dx;
        let x_cg = bins
            .iter()
            .enumerate()
            .map(|(k, m)| m * centre(k))
            .sum::<f64>()
            / mass;
        let inertia: f64 = bins
            .iter()
            .enumerate()
            .map(|(k, m)| m * (centre(k) - x_cg).powi(2))
            .sum();

        // Normal forces.
        let rho = p / (R_AIR * tair);
        let q = 0.5 * rho * v * v;
        let aoa_flight = col(main, "aoa", i).abs();
        let aoa_flight = if aoa_flight.is_finite() {
            aoa_flight
        } else {
            0.0
        };
        let aoa_gust = if v > 1.0 {
            (opts.gust_speed / v).atan()
        } else {
            0.0
        };
        let aoa = aoa_flight.max(aoa_gust).min(opts.max_aoa);
        let cna = col(main, "cna", i);
        let mut forces: Vec<(f64, f64)> = Vec::new();
        let mut fins = Vec::new();
        if cna.is_finite() && cna > 0.0 && q > 0.0 {
            let total = q * a_ref * cna * aoa;
            let nose_f = (q * a_ref * 2.0 * aoa).min(total);
            if let Some(x) = nose_cp {
                forces.push((x, nose_f));
            }
            let rest = total - if nose_cp.is_some() { nose_f } else { 0.0 };
            let live: Vec<_> = fin_sets.iter().filter(|f| attached[f.4]).collect();
            let area: f64 = live.iter().map(|f| f.1).sum();
            if area > 0.0 {
                for f in live {
                    let share = rest * f.1 / area;
                    forces.push((f.2, share));
                    fins.push(FinLoad {
                        component: f.0,
                        force_per_fin: share / f.3,
                    });
                }
            } else if rest > 0.0 {
                // No modelled fins (pods): put the remainder where it
                // reproduces OpenRocket's centre of pressure, else at the CG.
                let cp_or = col(main, "cp_location", i);
                let x = match (cp_or.is_finite(), nose_cp) {
                    (true, Some(xn)) => (total * cp_or - nose_f * xn) / rest,
                    (true, None) => cp_or,
                    _ => x_cg,
                };
                forces.push((x.clamp(0.0, length), rest));
            }
        }
        let f_total: f64 = forces.iter().map(|f| f.1).sum();
        let torque: f64 = forces.iter().map(|(x, f)| f * (x - x_cg)).sum();
        let a_y = f_total / mass;
        let alpha = if inertia > 0.0 { torque / inertia } else { 0.0 };

        // Sweep from the nose: moment M(x) = x·S0 − S1 over the loads ahead.
        let mut axial = Vec::with_capacity(n + 1);
        let mut moment = Vec::with_capacity(n + 1);
        let mut sorted = forces.clone();
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut s0, mut s1, mut m_fwd, mut fi, mut k) = (0.0, 0.0, 0.0, 0, 0);
        for &x in &stations {
            while fi < sorted.len() && sorted[fi].0 < x {
                s0 += sorted[fi].1;
                s1 += sorted[fi].1 * sorted[fi].0;
                fi += 1;
            }
            while k < n && centre(k) < x {
                let a = a_y + alpha * (centre(k) - x_cg);
                s0 -= bins[k] * a;
                s1 -= bins[k] * a * centre(k);
                m_fwd += bins[k];
                k += 1;
            }
            axial.push(m_fwd * (thrust - drag) / mass + drag);
            moment.push(x * s0 - s1);
        }
        let cp_model =
            (f_total > 0.0).then(|| forces.iter().map(|(x, f)| x * f).sum::<f64>() / f_total);
        let cp_or = col(main, "cp_location", i);
        samples.push(LoadSample {
            time: t,
            mach: col(main, "mach_number", i),
            velocity: v,
            q,
            pressure: p,
            air_temperature: tair,
            aoa,
            thrust,
            drag,
            mass,
            cg: x_cg,
            pitch_inertia: inertia,
            axial,
            moment,
            fins,
            cp_model,
            cp_openrocket: cp_or.is_finite().then_some(cp_or),
        });
    }
    if samples.is_empty() {
        return Err("no usable flight samples before apogee".into());
    }
    Ok(LoadResult {
        stations,
        samples,
        warnings,
    })
}
