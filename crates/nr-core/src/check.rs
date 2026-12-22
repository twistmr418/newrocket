//! The whole "Will it survive?" check in one call: fly or pick a flight,
//! heat every part, load it, check strength, recovery and the launch rail,
//! and build the report. The command-line tool and the desktop app both
//! use this.

use crate::design::Design;
use crate::heating::{self, HeatingOptions, HeatingResult};
use crate::loads::{self, LoadOptions, LoadResult};
use crate::materials::{Aliases, Library};
use crate::rail::{self, RailOptions, RailResult};
use crate::recovery::{self, RecoveryOptions, RecoveryResult};
use crate::report::{self, Report, ReportOptions};
use crate::separation;
use crate::strength::{self, StrengthOptions, StrengthResult};

/// Everything the user can set for a check.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct CheckOptions {
    /// Stored simulation to check; `None` picks the one with the highest
    /// Mach number.
    pub sim: Option<usize>,
    /// Fly every stored simulation with our simulator, not only the ones
    /// OpenRocket left without data.
    pub simulate: bool,
    /// Fly simulations that have no data (off when the flight comes from a
    /// CSV or an altimeter log).
    pub fly_missing: bool,
    pub fea: bool,
    pub conduction: bool,
    pub adhesive: Option<String>,
    pub resin: Option<String>,
    pub transition_re: Option<f64>,
    pub tip_radius: Option<f64>,
    pub gust: f64,
    /// Heat body surfaces at this many angles round the rocket (0 = windward only).
    pub around: usize,
    pub fs: f64,
    pub opening_shock: f64,
    /// (part name, library id) material assignments.
    pub assign: Vec<(String, String)>,
    /// Notes from the caller (motor data, log fits) added to the
    /// assumptions.
    pub notes: Vec<String>,
}

impl Default for CheckOptions {
    fn default() -> Self {
        CheckOptions {
            sim: None,
            simulate: false,
            fly_missing: true,
            fea: false,
            conduction: false,
            adhesive: None,
            resin: None,
            transition_re: None,
            tip_radius: None,
            gust: LoadOptions::default().gust_speed,
            around: 0,
            fs: StrengthOptions::default().factor_of_safety,
            opening_shock: RecoveryOptions::default().opening_shock_factor,
            assign: Vec::new(),
            notes: Vec::new(),
        }
    }
}

/// Everything a check produces.
pub struct CheckOutput {
    pub sim: usize,
    pub report: Report,
    pub heating: HeatingResult,
    pub loads: Option<LoadResult>,
    pub strength: Option<StrengthResult>,
    pub recovery: RecoveryResult,
    pub rail: Option<RailResult>,
    /// Notes from flying the design (all simulations, not only this one).
    pub sim_notes: Vec<String>,
    /// Temperature, heat flux, stress and bending over the flight, for the
    /// app's 3D views (see [`crate::fields`]).
    pub fields: serde_json::Value,
}

impl CheckOutput {
    /// The full results as JSON (what `nr check --json` writes).
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "report": self.report,
            "recovery": self.recovery,
            "rail": self.rail,
            "heating": self.heating,
            "load_envelope": self.strength.as_ref().map(|s| &s.envelope),
            "loads_at_max_q": self.loads.as_ref().and_then(|l| l.samples.iter().max_by(|a, b| a.q.total_cmp(&b.q))),
        })
    }
}

/// Run the check. Flies missing flights (and every flight with
/// `simulate`) in `design`, which is why it is mutable.
pub fn run(
    design: &mut Design,
    lib: &Library,
    aliases: &Aliases,
    o: &CheckOptions,
) -> Result<CheckOutput, String> {
    let mut sim_notes = Vec::new();
    if o.fly_missing || o.simulate {
        sim_notes = crate::sim::fill_flights(design, o.simulate);
    }
    let mut aliases = aliases.clone();
    aliases.know_library(lib);
    for (part, id) in &o.assign {
        lib.get(id)
            .ok_or(format!("'{id}' is not in the materials library"))?;
        if !design
            .components
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(part))
        {
            return Err(format!("no part named '{part}' to assign a material to"));
        }
        aliases.parts.push((part.clone(), id.clone()));
    }
    for id in o.adhesive.iter().chain(o.resin.iter()) {
        lib.get(id)
            .ok_or(format!("'{id}' is not in the materials library"))?;
    }
    let design = &*design;
    // Default: the stored simulation with the highest Mach number.
    let sim = match o.sim {
        Some(s) if s < design.simulations.len() => s,
        Some(s) => return Err(format!("there is no simulation {s}")),
        None => (0..design.simulations.len())
            .filter(|&i| {
                design.simulations[i]
                    .branches
                    .first()
                    .is_some_and(|b| !b.is_empty())
            })
            .max_by(|&x, &y| {
                let m = |i: usize| {
                    design.simulations[i]
                        .summary
                        .get("maxmach")
                        .copied()
                        .unwrap_or(0.0)
                };
                m(x).total_cmp(&m(y))
            })
            .ok_or_else(|| {
                let why: Vec<&str> = sim_notes
                    .iter()
                    .filter(|n| n.contains("thrust curve") || n.contains("could not be simulated"))
                    .map(|s| s.as_str())
                    .collect();
                if why.is_empty() {
                    "the design has no flight: no stored data, and no motor to simulate with"
                        .to_string()
                } else {
                    format!("the design has no flight to check: {}", why.join("; "))
                }
            })?,
    };
    // A flight that could not be flown: say why, not just that data is missing.
    if design.simulations[sim]
        .branches
        .first()
        .is_none_or(|b| b.is_empty())
    {
        let name = &design.simulations[sim].name;
        let mine: Vec<&String> = sim_notes
            .iter()
            .filter(|n| n.contains(&format!("'{name}'")))
            .collect();
        let why: Vec<&String> = if mine.is_empty() {
            sim_notes
                .iter()
                .filter(|n| n.contains("thrust curve"))
                .collect()
        } else {
            mine
        };
        return Err(if why.is_empty() {
            format!("'{name}' has no flight data and could not be flown: it needs a motor with a thrust curve")
        } else {
            why.iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        });
    }
    let mut hopts = HeatingOptions {
        transition_reynolds: o.transition_re,
        fin_conduction: o.conduction,
        nose_conduction: o.conduction,
        gust_speed: o.gust,
        around: o.around,
        ..Default::default()
    };
    if let Some(r) = o.tip_radius {
        hopts.nose_tip_radius = r;
    }
    let heating = heating::analyse(design, sim, lib, &aliases, &hopts)?;
    let mut assumptions = vec![
        match hopts.transition_reynolds {
            None => "boundary layers fully turbulent (conservative)".to_string(),
            Some(re) => format!("boundary-layer transition at Re = {re:.0}"),
        },
        format!(
            "nose tip radius {:.1} mm for stagnation heating",
            hopts.nose_tip_radius * 1000.0
        ),
        format!(
            "surface emissivity {:.2}; inner wall faces insulated (no heat lost inwards)",
            hopts.emissivity
        ),
        "fins heated equally on both faces; leading edges are semicircles of the fin thickness"
            .to_string(),
    ];
    if o.conduction {
        assumptions.push("--conduction: each fin is one 3D body (24 × 10 × 12 cells), so leading-edge heat spreads along the chord and towards the root; fins that are not trapezoids are modelled as their equivalent trapezoid; the root is insulated from the body tube (conservative for the bond line). Each nose cone is one axisymmetric body (40 rings along the profile × 12 through the wall; solid noses down to the axis), so tip heat spreads aft; its inner face and shoulder are insulated".to_string());
    }
    assumptions.extend(
        sim_notes
            .iter()
            .filter(|n| n.starts_with(&format!("'{}'", design.simulations[sim].name)))
            .cloned(),
    );
    assumptions.push("joints: a coupler is checked in bending (σ = M·r/I) where its body tube ends inside it, taking the whole flight bending moment there and ignoring the glue; with --adhesive the fin root glue line (fin thickness plus both fillets wide) is checked in peel (6·F·y/(c·w²)) and shear (F/(c·w)) at the hottest temperature near the root; centering rings are annular plates clamped to the body tube and guided by the motor tube, sharing the motor's peak thrust equally, and with --adhesive their bond to the motor tube and the engine block's bond (carrying all the thrust) are checked in shear".to_string());
    if o.around >= 2 {
        assumptions.push(format!("heat map round the body: body, nose and transition surfaces are also heated at {} angles from windward to leeward, each turned into the flow by the angle of attack × cos(angle round); the leeward side expands (Prandtl–Meyer), and flow separation there is not modelled", o.around));
    }
    assumptions.push("nose cone joint: after burnout the rocket slows at (D − T)/m, and the joint carries the front's mass times that less the nose cone's own drag; without a stated strength it must be a fit that lifts the rocket by its nose cone with the factor of safety to spare; air trapped in the tube is reported but not judged, and other slip joints are not checked".to_string());
    assumptions.extend(o.notes.iter().cloned());
    let ropts = ReportOptions {
        adhesive: o.adhesive.clone(),
        resin: o.resin.clone(),
        ..Default::default()
    };
    let lopts = LoadOptions {
        gust_speed: o.gust,
        ..Default::default()
    };
    let sopts = StrengthOptions {
        factor_of_safety: o.fs,
        resin_tg: o.resin.as_deref().and_then(|id| lib.get(id)).and_then(|r| {
            r.limit("glass_transition_wet")
                .or_else(|| r.limit("glass_transition"))
                .map(|tg| (tg, format!("{} Tg {:.0} °C", r.name, tg - 273.15)))
        }),
        fea: o.fea,
        adhesive: o.adhesive.clone(),
        motor_config: design.simulations[sim].motor_config.clone(),
        ..Default::default()
    };
    let mut warnings = Vec::new();
    let (load_result, strength_result) = match loads::analyse(design, sim, &lopts) {
        Ok(l) => {
            let st = strength::analyse(design, &l, Some(&heating), lib, &aliases, &sopts);
            warnings.extend(l.warnings.iter().cloned());
            (Some(l), Some(st))
        }
        Err(e) => {
            warnings.push(format!("structural checks skipped: {e}"));
            (None, None)
        }
    };
    let rec_defaults = RecoveryOptions::default();
    assumptions.extend([
        format!(
            "loads from lift-off to apogee; angle of attack at least a {:.0} m/s crosswind gust, capped at {:.0}°",
            lopts.gust_speed,
            lopts.max_aoa.to_degrees()
        ),
        "all drag applied at the nose; nose carries C_Nα = 2, fin sets the rest of OpenRocket's C_Nα; body lift ignored".to_string(),
        format!(
            "factor of safety {} on stresses, flutter speed at least {}× flight speed",
            sopts.factor_of_safety, sopts.flutter_ratio
        ),
        format!(
            "parachute opening force = {}× steady drag at the deployment speed (design assumption; canopy- and packing-dependent), carried in tension by the tube it is packed in, by every shock cord and bulkhead beside it, and shared by the shroud lines",
            o.opening_shock
        ),
        format!(
            "bulkheads are simply supported plates loaded over a {:.1} mm radius at the centre (eye-bolt washer); Poisson's ratio 0.5 when the library has none (conservative); eye bolts, U-bolts, quick links and swivels (found by name) checked against their rated load; bulkhead glue joints checked in shear only when --adhesive is given; knots not checked",
            rec_defaults.anchor_radius * 1000.0
        ),
        format!(
            "rail side loads: rail angle's share of the weight at the CG plus the normal force at the CP in a {:.0} m/s crosswind (or the simulation's wind if larger), split between the outermost rail guides; each rail button's screw (#8-32 under 14.5 mm button diameter, else 1/4-20) is a cantilever loaded at half the button's height in low-carbon steel at SAE J429 Grade 1 minimums; the plastic button and the tube wall around the screw are not checked",
            o.gust
        ),
    ]);
    if o.fea {
        assumptions.push("--fea: body tubes and transitions are CalculiX shells clamped at the aft end with the worst axial load and bending moment at the front, and thin-walled noses carry them as surface pressure (stress away from the clamp, linear buckling × SP-8007 knockdown; solid or thick noses, tail cones and couplers not modelled; material properties at the part's peak temperature; with --conduction also thermal stress at the moment of the largest temperature spread, from each node's mid-wall temperature and through-wall gradient, with tubes and noses free to expand and fin roots held rigidly); fins are plates clamped at the root (modes, modal flutter at every flight point, root stress with the worst normal force spread evenly)".to_string());
    }
    let rec_opts = RecoveryOptions {
        opening_shock_factor: o.opening_shock,
        factor_of_safety: o.fs,
        adhesive: o.adhesive.clone(),
        ..Default::default()
    };
    let rec = recovery::analyse(design, sim, lib, &aliases, &rec_opts);
    let rail_result = rail::analyse(
        design,
        sim,
        &RailOptions {
            gust_speed: o.gust,
            ..Default::default()
        },
    );
    if let Some(r) = &rail_result {
        warnings.extend(r.warnings.iter().cloned());
    }
    warnings.extend(rec.warnings.iter().cloned());
    let mut rep = report::build(
        design,
        sim,
        &heating,
        lib,
        &aliases,
        &ropts,
        strength_result.as_ref(),
        assumptions,
        warnings,
    );
    if let Some(r) = &rail_result {
        for (ci, check) in rail::screw_checks(design, r, lib, o.fs) {
            rep.add_checks(
                design,
                ci,
                Some(rail::DEFAULT_SCREW),
                std::slice::from_ref(&check),
            );
        }
    }
    if let Some(pull) = load_result
        .as_ref()
        .and_then(|l| separation::nose_pull(design, l))
    {
        let c = &design.components[pull.component];
        let id = aliases.resolve_part(&c.name, c.material.as_ref().map(|m| m.name.as_str()));
        rep.add_checks(
            design,
            pull.component,
            id,
            &[separation::check(design, &pull, o.fs)],
        );
    }
    for d in &rec.deployments {
        for pc in &d.checks {
            let c = &design.components[pc.component];
            let id = aliases.resolve_part(&c.name, c.material.as_ref().map(|m| m.name.as_str()));
            rep.add_checks(design, pc.component, id, std::slice::from_ref(&pc.check));
        }
    }
    let fields = crate::fields::fields(
        design,
        sim,
        &heating,
        load_result.as_ref().zip(strength_result.as_ref()),
        lib,
        &aliases,
        &sopts,
    );
    Ok(CheckOutput {
        sim,
        report: rep,
        heating,
        loads: load_result,
        strength: strength_result,
        recovery: rec,
        rail: rail_result,
        sim_notes,
        fields,
    })
}
