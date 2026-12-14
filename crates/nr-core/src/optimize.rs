//! Design optimizer: changes chosen sizes and masses within limits to reach
//! a flight goal, while the rocket stays stable and (optionally) every part
//! still passes the heat and stress check.
//!
//! OpenRocket's optimizer (multidirectional search over a flight goal with
//! stability limits) is the model; the check constraint is ours. The search
//! is a compass (pattern) search in the unit box of the variables: it tries
//! a step each way along each variable, keeps any improvement and halves the
//! step when none is found. It needs no gradients, never leaves the limits
//! and makes the same choices every run.

use crate::design::Design;
use crate::orkedit::OrkFile;
use crate::sim::{fly_into, SimOptions};
use serde::{Deserialize, Serialize};

/// One size or mass the optimizer may change.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Variable {
    /// Part id in the `.ork`.
    pub part: String,
    /// An editable property ([`crate::orkedit::EDITABLE`]), in SI units.
    pub property: String,
    pub min: f64,
    pub max: f64,
}

/// What the optimizer aims for along the chosen flight.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Goal {
    MaxApogee,
    MinApogee,
    /// Apogee above the pad, m.
    TargetApogee(f64),
    MaxVelocity,
    /// Lowest peak Mach number (less heating and less load).
    MinMach,
    /// Stability margin at launch, calibres.
    TargetStability(f64),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Options {
    pub variables: Vec<Variable>,
    pub goal: Goal,
    /// Simulation (flight) to fly.
    pub sim: usize,
    /// Stability margin limits at launch, calibres.
    pub min_stability: Option<f64>,
    pub max_stability: Option<f64>,
    /// Every part must pass the heat and stress check.
    pub must_pass: bool,
    /// Flights to fly at most.
    pub max_evaluations: usize,
}

/// One design the optimizer flew.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Trial {
    pub values: Vec<f64>,
    pub apogee: f64,
    pub max_velocity: f64,
    pub max_mach: f64,
    pub stability: f64,
    pub mass: f64,
    /// The check's verdict ("pass", "marginal", "fail", "no_data"), when it
    /// was run for this design.
    pub verdict: Option<String>,
    /// Kept as the best so far when it was flown.
    pub accepted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Outcome {
    pub start: Trial,
    pub best: Trial,
    pub trials: usize,
    pub checks: usize,
    /// Why the search stopped.
    pub stopped: String,
    pub notes: Vec<String>,
}

/// How a trial's goal is scored (lower is better).
fn score(goal: Goal, t: &Trial) -> f64 {
    match goal {
        Goal::MaxApogee => -t.apogee,
        Goal::MinApogee => t.apogee,
        Goal::TargetApogee(a) => (t.apogee - a).abs(),
        Goal::MaxVelocity => -t.max_velocity,
        Goal::MinMach => t.max_mach,
        Goal::TargetStability(s) => (t.stability - s).abs(),
    }
}

/// How far a trial is outside the stability limits, calibres.
fn violation(o: &Options, t: &Trial) -> f64 {
    let lo = o.min_stability.map_or(0.0, |m| (m - t.stability).max(0.0));
    let hi = o.max_stability.map_or(0.0, |m| (t.stability - m).max(0.0));
    lo + hi
}

/// Whether trial `a` is better than `b`: in the stability limits first,
/// then the goal.
fn better(o: &Options, a: &Trial, b: &Trial) -> bool {
    let (va, vb) = (violation(o, a), violation(o, b));
    if va > 1e-9 || vb > 1e-9 {
        return va < vb - 1e-9;
    }
    score(o.goal, a) < score(o.goal, b) - 1e-9
}

/// Values are written to the file at 0.1 mm (or 0.1 g).
fn round(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

/// The file with each variable set to `values`.
pub fn apply(file: &OrkFile, vars: &[Variable], values: &[f64]) -> Result<OrkFile, String> {
    let mut f = file.clone();
    for (v, x) in vars.iter().zip(values) {
        f.set(&v.part, &v.property, &format!("{}", round(*x)))?;
    }
    Ok(f)
}

/// The value a variable has in the file now.
pub fn current(file: &OrkFile, v: &Variable) -> Result<f64, String> {
    let props = file.properties(&v.part)?;
    let text = props
        .iter()
        .find(|(k, _)| k == &v.property)
        .map(|(_, t)| t.as_str())
        .ok_or_else(|| format!("the part has no '{}' to change", v.property))?;
    // Radii may read "auto 0.025".
    text.split_whitespace()
        .filter_map(|w| w.parse::<f64>().ok())
        .next()
        .ok_or_else(|| {
            format!(
                "'{}' is set automatically; give it a size first",
                v.property
            )
        })
}

/// Search for the best design. `load` reads a file into a design with its
/// thrust curves; `check` runs the heat and stress check on a design whose
/// chosen flight has been flown and returns its overall verdict; `progress`
/// sees every trial and the best so far, and stops the search by returning
/// false.
pub fn run(
    file: &OrkFile,
    o: &Options,
    load: &dyn Fn(&OrkFile) -> Result<Design, String>,
    check: &dyn Fn(&mut Design) -> Result<String, String>,
    progress: &mut dyn FnMut(&Trial, &Trial, usize) -> bool,
) -> Result<(Outcome, OrkFile), String> {
    if o.variables.is_empty() {
        return Err("Pick at least one size or mass to change.".into());
    }
    for v in &o.variables {
        if !(v.min.is_finite() && v.max.is_finite() && v.max > v.min && v.min >= 0.0) {
            return Err(format!(
                "'{}': the limits must run from low to high",
                v.property
            ));
        }
    }
    let n = o.variables.len();
    let span: Vec<f64> = o.variables.iter().map(|v| v.max - v.min).collect();
    let to_x = |u: &[f64]| -> Vec<f64> {
        u.iter()
            .zip(&o.variables)
            .zip(&span)
            .map(|((u, v), s)| round(v.min + u * s))
            .collect()
    };
    let start_x: Vec<f64> = o
        .variables
        .iter()
        .map(|v| current(file, v))
        .collect::<Result<_, _>>()?;
    let mut notes = Vec::new();
    let mut u: Vec<f64> = start_x
        .iter()
        .zip(&o.variables)
        .zip(&span)
        .map(|((x, v), s)| ((x - v.min) / s).clamp(0.0, 1.0))
        .collect();
    let mut flights = 0usize;
    let mut checks = 0usize;

    // Fly one design; the check runs separately, only when needed.
    let fly = |x: &[f64]| -> Result<(Trial, Design, OrkFile), String> {
        let f = apply(file, &o.variables, x)?;
        let mut d = load(&f)?;
        let sim = d
            .simulations
            .get(o.sim)
            .ok_or("the chosen flight is not in the design")?;
        let opts = SimOptions::from_simulation(sim);
        let length = d.length();
        let config = sim.motor_config.clone();
        let msgs = fly_into(&mut d, o.sim, &opts, length);
        let s = &d.simulations[o.sim];
        if s.branches.first().is_none_or(|b| b.is_empty()) {
            return Err(msgs
                .into_iter()
                .find(|m| m.contains("could not"))
                .unwrap_or_else(|| "the flight could not be flown".into()));
        }
        let st = crate::stability::at_launch(&d, config.as_deref(), 0.3);
        let t = Trial {
            values: x.to_vec(),
            apogee: s.summary.get("maxaltitude").copied().unwrap_or(0.0),
            max_velocity: s.summary.get("maxvelocity").copied().unwrap_or(0.0),
            max_mach: s.summary.get("maxmach").copied().unwrap_or(0.0),
            stability: st.margin_calibers,
            mass: st.mass,
            verdict: None,
            accepted: false,
        };
        Ok((t, d, f))
    };

    // The design as it is: flown at its own values (which may be outside
    // the limits), then the search starts from the nearest point inside.
    let (mut start, mut d0, _) = fly(&start_x)?;
    flights += 1;
    if o.must_pass {
        start.verdict = Some(check(&mut d0)?);
        checks += 1;
    }
    start.accepted = true;
    let x0 = to_x(&u);
    let (mut best, mut best_file) = if x0 == start_x {
        (start.clone(), apply(file, &o.variables, &x0)?)
    } else {
        let (mut t, mut d, f) = fly(&x0)?;
        flights += 1;
        if o.must_pass {
            t.verdict = Some(check(&mut d)?);
            checks += 1;
        }
        t.accepted = true;
        notes.push("The design started outside the limits; the search began at the nearest point inside them.".into());
        (t, f)
    };
    // Verdict rank: 0 every part passes (or has no data), 1 marginal, 2 fails.
    let rank = |t: &Trial| -> u8 {
        match t.verdict.as_deref() {
            _ if !o.must_pass => 0,
            Some("marginal") => 1,
            Some("fail") => 2,
            _ => 0,
        }
    };
    if rank(&best) > 0 {
        notes.push(format!(
            "The starting design {} the check, so the search first looks for versions that pass.",
            if rank(&best) == 1 {
                "only marginally passes"
            } else {
                "fails"
            }
        ));
    }
    if !progress(&start, &best, flights) {
        return Ok((
            Outcome {
                start,
                best,
                trials: flights,
                checks,
                stopped: "Stopped.".into(),
                notes,
            },
            best_file,
        ));
    }

    let mut step = 0.25;
    let mut seen: Vec<Vec<f64>> = vec![to_x(&u)];
    let stopped;
    'search: loop {
        let mut improved = false;
        for i in 0..n {
            for dir in [1.0, -1.0] {
                let mut cand = u.clone();
                cand[i] = (cand[i] + dir * step).clamp(0.0, 1.0);
                let x = to_x(&cand);
                if seen.contains(&x) {
                    continue;
                }
                seen.push(x.clone());
                if flights >= o.max_evaluations {
                    stopped = format!("Stopped after {flights} flights (the limit).");
                    break 'search;
                }
                let r = fly(&x);
                flights += 1;
                let (mut t, mut d, f) = match r {
                    Ok(r) => r,
                    Err(e) => {
                        if !notes.iter().any(|n| n == &e) {
                            notes.push(format!("A trial could not be flown: {e}"));
                        }
                        continue;
                    }
                };
                // A worse verdict never replaces a better one; the check runs
                // only for designs that fly better, or while the best so far
                // does not pass.
                let mut keep = better(o, &t, &best) || rank(&best) > 0;
                if keep && o.must_pass {
                    t.verdict = Some(check(&mut d)?);
                    checks += 1;
                    keep =
                        rank(&t) < rank(&best) || (rank(&t) == rank(&best) && better(o, &t, &best));
                }
                if keep {
                    t.accepted = true;
                    best = t.clone();
                    best_file = f;
                    u = cand;
                    improved = true;
                }
                if !progress(&t, &best, flights) {
                    stopped = "Stopped.".into();
                    break 'search;
                }
                if improved {
                    break;
                }
            }
        }
        if !improved {
            step /= 2.0;
            if step * span.iter().cloned().fold(0.0, f64::max) < 1e-4 || step < 1.0 / 256.0 {
                stopped = "Finished: no step in any direction does better.".into();
                break;
            }
        }
    }
    if violation(o, &best) > 1e-9 {
        notes.push("No design inside the limits keeps the stability margin asked for.".into());
    }
    match rank(&best) {
        1 => notes.push("No version found where every part passes with the full factor of safety; the best is marginal.".into()),
        2 => notes.push("No version found where every part passes; the best one still fails a check.".into()),
        _ => {}
    }
    Ok((
        Outcome {
            start,
            best,
            trials: flights,
            checks,
            stopped,
            notes,
        },
        best_file,
    ))
}
