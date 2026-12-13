//! `nr` command-line tool.
//!
//! ```text
//! nr inspect <design.ork>     list parts, materials and stored flights
//! nr check <design.ork> [--sim N | --flight FLIGHT.csv | --log ALTIMETER.csv | --simulate] [--fea] [--conduction] [--motors PATH]... [--materials DIR] [--adhesive ID] [--resin ID]
//!          [--transition-re RE] [--tip-radius M] [--gust M/S] [--fs F]
//!          [--opening-shock X] [--assign "PART=ID"]... [--json OUT] [--html OUT]
//!                             heat and load every part along a stored flight
//!                             (flown by our simulator when the file has none,
//!                             or always with --simulate) and report verdicts
//! nr log <design.ork> <altimeter.csv> [--sim N] [--motors PATH]...
//!                             compare a flight log with the simulation and fit
//!                             drag and parachute factors (nr check --log uses them)
//! nr disperse <design.ork> [--sim N] [--runs N] [--seed S] [--vary PARAM=DIST:SPREAD]... [--csv OUT]
//!                             Monte Carlo flights: spread of apogee, speed and
//!                             landing points under wind, launcher and model
//!                             uncertainties
//! ```

use nr_core::design::{Design, Geometry};
use nr_core::heating::{self, HeatingOptions};
use nr_core::loads::{self, LoadOptions};
use nr_core::materials::{Aliases, Library};
use nr_core::rail::{self, RailOptions};
use nr_core::recovery::{self, RecoveryOptions};
use nr_core::report::{self, ReportOptions};
use nr_core::strength::{self, StrengthOptions};
use std::path::{Path, PathBuf};

mod disperse;
mod log;
mod viewer;
use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!("usage: nr inspect <design.ork>");
    eprintln!("       nr check <design.ork> [--sim N | --flight FLIGHT.csv | --log ALTIMETER.csv | --simulate] [--fea] [--conduction] [--motors PATH]... [--materials DIR] [--adhesive ID] [--resin ID] [--transition-re RE] [--tip-radius M] [--gust M/S] [--fs F] [--opening-shock X] [--assign PART=ID]... [--json OUT] [--html OUT]");
    eprintln!("       {}", log::USAGE);
    eprintln!("       {}", disperse::USAGE);
    ExitCode::from(2)
}

struct CheckArgs {
    file: String,
    sim: Option<usize>,
    flight: Option<PathBuf>,
    log: Option<PathBuf>,
    simulate: bool,
    fea: bool,
    conduction: bool,
    motors: Vec<PathBuf>,
    materials: PathBuf,
    adhesive: Option<String>,
    resin: Option<String>,
    transition_re: Option<f64>,
    tip_radius: Option<f64>,
    gust: f64,
    fs: f64,
    opening_shock: f64,
    assign: Vec<(String, String)>,
    json: Option<PathBuf>,
    html: Option<PathBuf>,
}

fn parse_check(args: &[String]) -> Result<CheckArgs, String> {
    let mut it = args.iter();
    let file = it.next().ok_or("missing design file")?.clone();
    let default_materials = std::env::var("NR_MATERIALS")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("materials"));
    let mut a = CheckArgs {
        file,
        sim: None,
        flight: None,
        log: None,
        simulate: false,
        fea: false,
        conduction: false,
        motors: Vec::new(),
        materials: default_materials,
        adhesive: None,
        resin: None,
        transition_re: None,
        tip_radius: None,
        gust: LoadOptions::default().gust_speed,
        fs: StrengthOptions::default().factor_of_safety,
        opening_shock: RecoveryOptions::default().opening_shock_factor,
        assign: Vec::new(),
        json: None,
        html: None,
    };
    while let Some(flag) = it.next() {
        let mut val = || it.next().cloned().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--sim" => a.sim = Some(val()?.parse().map_err(|_| "--sim takes a number")?),
            "--materials" => a.materials = PathBuf::from(val()?),
            "--flight" => a.flight = Some(PathBuf::from(val()?)),
            "--log" => a.log = Some(PathBuf::from(val()?)),
            "--simulate" => a.simulate = true,
            "--fea" => a.fea = true,
            "--conduction" | "--fin-conduction" => a.conduction = true,
            "--motors" => a.motors.push(PathBuf::from(val()?)),
            "--adhesive" => a.adhesive = Some(val()?),
            "--resin" => a.resin = Some(val()?),
            "--transition-re" => {
                a.transition_re = Some(
                    val()?
                        .parse()
                        .map_err(|_| "--transition-re takes a number")?,
                )
            }
            "--tip-radius" => {
                a.tip_radius = Some(val()?.parse().map_err(|_| "--tip-radius takes metres")?)
            }
            "--assign" => {
                let v = val()?;
                let (part, id) = v
                    .rsplit_once('=')
                    .ok_or("--assign takes \"PART NAME=library-id\"")?;
                a.assign
                    .push((part.trim().to_string(), id.trim().to_string()));
            }
            "--gust" => a.gust = val()?.parse().map_err(|_| "--gust takes m/s")?,
            "--fs" => a.fs = val()?.parse().map_err(|_| "--fs takes a number")?,
            "--opening-shock" => {
                a.opening_shock = val()?
                    .parse()
                    .map_err(|_| "--opening-shock takes a number")?
            }
            "--json" => a.json = Some(PathBuf::from(val()?)),
            "--html" => a.html = Some(PathBuf::from(val()?)),
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(a)
}

fn check(mut a: CheckArgs) -> Result<report::Status, String> {
    let mut design = nr_core::ork::read_file(Path::new(&a.file)).map_err(|e| e.to_string())?;
    let motor_notes = if a.flight.is_none() {
        nr_core::motordb::fill_missing(&mut design, &a.motors)
    } else {
        Vec::new()
    };
    for n in &motor_notes {
        eprintln!("note: {n}");
    }
    if a.flight.is_some() && a.log.is_some() {
        return Err("--flight and --log both give the flight: use one".into());
    }
    // An altimeter log: fly the design with drag and parachute drag fitted
    // to it, and check along that flight.
    let mut log_notes = Vec::new();
    if let Some(path) = &a.log {
        let i = a.sim.unwrap_or(0);
        let c = log::calibrate(&mut design, i, path)?;
        log_notes = c;
        a.sim = Some(i);
    }
    // A flight exported from OpenRocket as CSV replaces the stored ones.
    if let Some(path) = &a.flight {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut branch =
            nr_core::flightcsv::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        if branch.name.is_empty() {
            branch.name = "Sustainer".into();
        }
        design.simulations = vec![nr_core::design::Simulation {
            name: format!("{}", path.file_name().unwrap_or_default().to_string_lossy()),
            branches: vec![branch],
            ..Default::default()
        }];
    }
    // Our own simulator flies what OpenRocket left without data, or every
    // flight with --simulate.
    let mut sim_notes = Vec::new();
    if a.flight.is_none() && a.log.is_none() {
        sim_notes = nr_core::sim::fill_flights(&mut design, a.simulate);
        for n in &sim_notes {
            eprintln!("note: {n}");
        }
    }
    let lib = Library::load_dir(&a.materials.join("library")).map_err(|e| e.to_string())?;
    let mut aliases =
        Aliases::load(&a.materials.join("aliases.toml")).map_err(|e| e.to_string())?;
    for (part, id) in &a.assign {
        lib.get(id)
            .ok_or(format!("'{id}' is not in the materials library"))?;
        if !design
            .components
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(part))
        {
            return Err(format!("--assign: no part named '{part}'"));
        }
        aliases.parts.push((part.clone(), id.clone()));
    }
    for id in a.adhesive.iter().chain(a.resin.iter()) {
        lib.get(id)
            .ok_or(format!("'{id}' is not in the materials library"))?;
    }
    // Default: the stored simulation with the highest Mach number.
    let sim = match a.sim {
        Some(s) => s,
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
            .ok_or("the design has no flight: no stored data, and no motor to simulate with")?,
    };
    let mut hopts = HeatingOptions {
        transition_reynolds: a.transition_re,
        fin_conduction: a.conduction,
        nose_conduction: a.conduction,
        ..Default::default()
    };
    if let Some(r) = a.tip_radius {
        hopts.nose_tip_radius = r;
    }
    let heating = heating::analyse(&design, sim, &lib, &aliases, &hopts)?;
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
    if a.conduction {
        assumptions.push("--conduction: each fin is one 3D body (24 × 10 × 12 cells), so leading-edge heat spreads along the chord and towards the root; fins that are not trapezoids are modelled as their equivalent trapezoid; the root is insulated from the body tube (conservative for the bond line). Each nose cone is one axisymmetric body (40 rings along the profile × 12 through the wall; solid noses down to the axis), so tip heat spreads aft; its inner face and shoulder are insulated".to_string());
    }
    assumptions.extend(
        sim_notes
            .iter()
            .filter(|n| n.starts_with(&format!("'{}'", design.simulations[sim].name)))
            .cloned(),
    );
    assumptions.extend(
        motor_notes
            .iter()
            .filter(|n| n.contains("thrust curve from"))
            .cloned(),
    );
    assumptions.extend(log_notes);
    let ropts = ReportOptions {
        adhesive: a.adhesive.clone(),
        resin: a.resin.clone(),
        ..Default::default()
    };
    let lopts = LoadOptions {
        gust_speed: a.gust,
        ..Default::default()
    };
    let sopts = StrengthOptions {
        factor_of_safety: a.fs,
        resin_tg: a.resin.as_deref().and_then(|id| lib.get(id)).and_then(|r| {
            r.limit("glass_transition_wet")
                .or_else(|| r.limit("glass_transition"))
                .map(|tg| (tg, format!("{} Tg {:.0} °C", r.name, tg - 273.15)))
        }),
        fea: a.fea,
        ..Default::default()
    };
    let mut warnings = Vec::new();
    let (load_result, strength_result) = match loads::analyse(&design, sim, &lopts) {
        Ok(l) => {
            let st = strength::analyse(&design, &l, Some(&heating), &lib, &aliases, &sopts);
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
            a.opening_shock
        ),
        format!(
            "bulkheads are simply supported plates loaded over a {:.1} mm radius at the centre (eye-bolt washer); Poisson's ratio 0.5 when the library has none (conservative); eye bolts, glue joints and knots not checked",
            rec_defaults.anchor_radius * 1000.0
        ),
        format!(
            "rail side loads: rail angle's share of the weight at the CG plus the normal force at the CP in a {:.0} m/s crosswind (or the simulation's wind if larger), split between the outermost rail guides; rail-button and screw strength not checked",
            a.gust
        ),
    ]);
    if a.fea {
        assumptions.push("--fea: body tubes and transitions are CalculiX shells clamped at the aft end with the worst axial load and bending moment at the front, and thin-walled noses carry them as surface pressure (stress away from the clamp, linear buckling × SP-8007 knockdown; solid or thick noses, tail cones and couplers not modelled; material properties at the part's peak temperature; with --conduction also thermal stress at the moment of the largest temperature spread, from each node's mid-wall temperature and through-wall gradient, with tubes and noses free to expand and fin roots held rigidly); fins are plates clamped at the root (modes, modal flutter at every flight point, root stress with the worst normal force spread evenly)".to_string());
    }
    let rec_opts = RecoveryOptions {
        opening_shock_factor: a.opening_shock,
        factor_of_safety: a.fs,
        ..Default::default()
    };
    let rec = recovery::analyse(&design, sim, &lib, &aliases, &rec_opts);
    let rail_result = rail::analyse(
        &design,
        sim,
        &RailOptions {
            gust_speed: a.gust,
            ..Default::default()
        },
    );
    if let Some(r) = &rail_result {
        warnings.extend(r.warnings.iter().cloned());
    }
    warnings.extend(rec.warnings.iter().cloned());
    let mut rep = report::build(
        &design,
        sim,
        &heating,
        &lib,
        &aliases,
        &ropts,
        strength_result.as_ref(),
        assumptions,
        warnings,
    );
    for d in &rec.deployments {
        for pc in &d.checks {
            let c = &design.components[pc.component];
            let id = aliases.resolve_part(&c.name, c.material.as_ref().map(|m| m.name.as_str()));
            rep.add_checks(&design, pc.component, id, std::slice::from_ref(&pc.check));
        }
    }
    print_report(&rep, &rec, rail_result.as_ref());
    if let Some(path) = &a.json {
        let json = serde_json::json!({
            "report": rep,
            "recovery": rec,
            "rail": rail_result,
            "heating": heating,
            "load_envelope": strength_result.as_ref().map(|s| &s.envelope),
            "loads_at_max_q": load_result.as_ref().and_then(|l| l.samples.iter().max_by(|a, b| a.q.total_cmp(&b.q))),
        });
        std::fs::write(
            path,
            serde_json::to_string_pretty(&json).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        println!("\nfull results written to {}", path.display());
    }
    if let Some(path) = &a.html {
        let page = viewer::render(
            &design,
            &rep,
            &heating,
            strength_result.as_ref(),
            sopts.factor_of_safety,
        );
        std::fs::write(path, page).map_err(|e| e.to_string())?;
        println!("3D viewer written to {}", path.display());
    }
    Ok(rep.status)
}

fn print_report(
    r: &report::Report,
    rec: &recovery::RecoveryResult,
    rail: Option<&rail::RailResult>,
) {
    let rail_lines = |out: &mut Vec<String>| {
        let Some(rl) = rail else { return };
        out.push(format!(
            "  leaves the {}rail at {:.2} s and {:.1} m/s; a {:.0} m/s crosswind gives {:.1}° angle of attack there",
            rl.rail_length
                .map(|l| format!("{l:.2} m "))
                .unwrap_or_default(),
            rl.exit_time,
            rl.exit_speed,
            rl.crosswind,
            rl.exit_aoa
        ));
        for s in &rl.supports {
            out.push(format!(
                "  {:<24} side load up to {:.0} N (at {:.2} s)",
                s.name.chars().take(24).collect::<String>(),
                s.peak_force,
                s.time
            ));
        }
    };
    println!(
        "{} — {} (max Mach {:.2})\n",
        r.design, r.simulation, r.max_mach
    );
    println!(
        "{:<9} {:<26} {:<24} {:>10} {:>8} {:>10} {:>10} {:>6}",
        "verdict", "part", "material", "peak skin", "at s", "inner", "stress", "util"
    );
    for p in &r.parts {
        let name: String = p.name.chars().take(26).collect();
        let mat: String = p
            .library_id
            .clone()
            .or(p.material.clone())
            .unwrap_or_default()
            .chars()
            .take(24)
            .collect();
        let t = |v: Option<f64>| {
            v.map(|k| format!("{:.0} °C", k - 273.15))
                .unwrap_or_else(|| "-".into())
        };
        println!(
            "{:<9} {:<26} {:<24} {:>10} {:>8} {:>10} {:>10} {:>6}",
            p.status.label(),
            name,
            mat,
            t(p.peak_surface_temperature),
            p.peak_surface_time
                .map(|v| format!("{v:.1}"))
                .unwrap_or_else(|| "-".into()),
            t(p.peak_inner_temperature),
            p.peak_stress
                .map(|v| format!("{:.2} MPa", v / 1e6))
                .unwrap_or_else(|| "-".into()),
            p.utilisation
                .map(|v| if v >= 99.0 {
                    ">999%".to_string()
                } else {
                    format!("{:.0}%", 100.0 * v)
                })
                .unwrap_or_else(|| "-".into())
        );
        for c in &p.checks {
            if c.status != report::Status::Pass {
                println!("          {}: {} — {}", c.name, c.status.label(), c.detail);
            }
        }
    }
    let mut lines = Vec::new();
    rail_lines(&mut lines);
    if !lines.is_empty() {
        println!("\nlaunch rail:");
        for l in lines {
            println!("{l}");
        }
    }
    if !rec.deployments.is_empty() || !rec.landings.is_empty() {
        println!("\nrecovery:");
        for d in &rec.deployments {
            println!(
                "  {:<24} opens at {:>6.1} s, {:>6.1} m/s: steady drag {:>7.0} N, opening load {:>7.0} N ({:.0} g)",
                d.name.chars().take(24).collect::<String>(),
                d.time,
                d.velocity,
                d.steady_force,
                d.peak_force,
                d.peak_g
            );
        }
        for l in &rec.landings {
            println!(
                "  {:<24} lands  at {:>6.1} s, {:>6.1} m/s: {:.2} kg, {:.0} J",
                l.branch.chars().take(24).collect::<String>(),
                l.time,
                l.velocity,
                l.mass,
                l.energy
            );
        }
    }
    println!("\nassumptions:");
    for a in &r.assumptions {
        println!("  - {a}");
    }
    for w in &r.warnings {
        println!("warning: {w}");
    }
    println!(
        "\noverall: {}  (engineering estimate, not a certification)",
        r.status.label()
    );
}

fn mm(v: f64) -> String {
    format!("{:.1}", v * 1000.0)
}

fn print_design(d: &Design) {
    println!(
        "{}{}",
        d.name,
        d.designer
            .as_ref()
            .map(|n| format!("  (by {n})"))
            .unwrap_or_default()
    );
    println!(
        "length {} mm, max diameter {} mm, {} stage(s), {} parts\n",
        mm(d.length()),
        mm(2.0 * d.max_radius()),
        d.stages.len(),
        d.components.len()
    );
    println!(
        "{:<6} {:<28} {:<17} {:>8} {:>8}  {:<12} material",
        "stage", "part", "kind", "x mm", "len mm", "size"
    );
    for c in &d.components {
        let size = match &c.geometry {
            Geometry::NoseCone {
                aft_radius,
                thickness,
                ..
            } => format!("Ø{} t{}", mm(2.0 * aft_radius), mm(*thickness)),
            Geometry::Transition {
                fore_radius,
                aft_radius,
                ..
            } => format!("Ø{}→{}", mm(2.0 * fore_radius), mm(2.0 * aft_radius)),
            Geometry::Tube {
                outer_radius,
                thickness,
            } => format!("Ø{} t{}", mm(2.0 * outer_radius), mm(*thickness)),
            Geometry::FinSet {
                count,
                shape,
                thickness,
                ..
            } => format!("{}× span{} t{}", count, mm(shape.height()), mm(*thickness)),
            Geometry::TubeFinSet {
                count,
                outer_radius,
                ..
            } => format!("{}× Ø{}", count, mm(2.0 * outer_radius)),
            Geometry::Recovery { cd, area, .. } => format!(
                "Cd {} A {:.3} m²",
                cd.map_or("auto".to_string(), |v| format!("{v:.2}")),
                area
            ),
            Geometry::Ring {
                outer_radius,
                inner_radius,
            } => format!("Ø{}/{}", mm(2.0 * outer_radius), mm(2.0 * inner_radius)),
            Geometry::ShockCord { length } => format!("{length:.2} m"),
            Geometry::RailButton {
                outer_diameter,
                height,
                ..
            } => format!("Ø{} h{}", mm(*outer_diameter), mm(*height)),
            Geometry::Other => String::new(),
        };
        let indent = {
            let mut depth = 0;
            let mut p = c.parent;
            while let Some(i) = p {
                depth += 1;
                p = d.components[i].parent;
            }
            "  ".repeat(depth)
        };
        let name: String = format!("{indent}{}", c.name).chars().take(28).collect();
        let mat = c.material.as_ref().map(|m| m.name.as_str()).unwrap_or("");
        println!(
            "{:<6} {:<28} {:<17} {:>8} {:>8}  {:<12} {}",
            c.stage,
            name,
            c.kind,
            mm(c.x),
            mm(c.length),
            size,
            mat
        );
    }
    if !d.simulations.is_empty() {
        println!("\nstored flights:");
        for s in &d.simulations {
            let g = |k: &str| s.summary.get(k).copied().unwrap_or(f64::NAN);
            let points: usize = s.branches.iter().map(|b| b.len()).sum();
            println!(
                "  {:<40} apogee {:>7.0} m  max {:>6.1} m/s  Mach {:.2}  {} data points",
                s.name,
                g("maxaltitude"),
                g("maxvelocity"),
                g("maxmach"),
                points
            );
        }
    }
    for w in &d.warnings {
        println!("warning: {w}");
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, file] if cmd == "inspect" => match nr_core::ork::read_file(Path::new(file)) {
            Ok(d) => {
                print_design(&d);
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        },
        [cmd, rest @ ..] if cmd == "check" => match parse_check(rest).and_then(check) {
            Ok(report::Status::Fail) => ExitCode::from(3),
            Ok(_) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        },
        [cmd, rest @ ..] if cmd == "log" => match log::run(rest) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        },
        [cmd, rest @ ..] if cmd == "disperse" => {
            match disperse::parse(rest).and_then(disperse::run) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => usage(),
    }
}
