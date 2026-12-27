//! `nr` command-line tool.
//!
//! ```text
//! nr inspect <design.ork>     list parts, materials and stored flights
//! nr check <design.ork> [--sim N | --flight FLIGHT.csv | --log ALTIMETER.csv | --simulate] [--fea] [--conduction] [--motors PATH]... [--plugin PY|DIR]... [--materials DIR] [--adhesive ID] [--resin ID]
//!          [--transition-re RE] [--tip-radius M] [--gust M/S] [--around N] [--fs F]
//!          [--opening-shock X] [--assign "PART=ID"]... [--json OUT] [--html OUT]
//!                             heat and load every part along a stored flight
//!                             (flown by our simulator when the file has none,
//!                             or always with --simulate) and report verdicts
//! nr log <design.ork> <altimeter.csv> [--sim N] [--motors PATH]...
//!                             compare a flight log with the simulation and fit
//!                             drag and parachute factors (nr check --log uses them)
//! nr convert <design.ork> <design.nr.toml>
//!                             write the design as RocketCooker's own text file
//!                             (diff-friendly; every command reads either)
//! nr disperse <design.ork> [--sim N] [--runs N] [--seed S] [--vary PARAM=DIST:SPREAD]... [--csv OUT]
//!                             Monte Carlo flights: spread of apogee, speed and
//!                             landing points under wind, launcher and model
//!                             uncertainties
//! ```

use nr_core::check::CheckOptions;
use nr_core::design::{Design, Geometry};
use nr_core::loads::LoadOptions;
use nr_core::materials::{Aliases, Library};
use nr_core::rail;
use nr_core::recovery::{self, RecoveryOptions};
use nr_core::report;
use nr_core::strength::StrengthOptions;
use nr_core::viewer;
use std::path::{Path, PathBuf};

mod disperse;
mod log;
use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!("usage: nr inspect <design.ork>");
    eprintln!("       nr check <design.ork> [--sim N | --flight FLIGHT.csv | --log ALTIMETER.csv | --simulate] [--fea] [--conduction] [--motors PATH]... [--plugin PY|DIR]... [--materials DIR] [--adhesive ID] [--resin ID] [--transition-re RE] [--tip-radius M] [--gust M/S] [--around N] [--fs F] [--opening-shock X] [--assign PART=ID]... [--json OUT] [--html OUT] [--datasheet OUT.md]");
    eprintln!("       {}", log::USAGE);
    eprintln!("       {}", disperse::USAGE);
    eprintln!("       nr convert <design.ork> <design.nr.toml>");
    eprintln!("       nr step <design.ork> <rocket.step>");
    eprintln!("       nr templates <design.ork> <templates.html>");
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
    plugins: Vec<PathBuf>,
    materials: PathBuf,
    adhesive: Option<String>,
    resin: Option<String>,
    transition_re: Option<f64>,
    tip_radius: Option<f64>,
    gust: f64,
    around: usize,
    fs: f64,
    opening_shock: f64,
    assign: Vec<(String, String)>,
    json: Option<PathBuf>,
    html: Option<PathBuf>,
    datasheet: Option<PathBuf>,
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
        plugins: Vec::new(),
        materials: default_materials,
        adhesive: None,
        resin: None,
        transition_re: None,
        tip_radius: None,
        gust: LoadOptions::default().gust_speed,
        around: 0,
        fs: StrengthOptions::default().factor_of_safety,
        opening_shock: RecoveryOptions::default().opening_shock_factor,
        assign: Vec::new(),
        json: None,
        html: None,
        datasheet: None,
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
            "--plugin" | "--plugins" => a
                .plugins
                .extend(nr_core::plugin::discover(Path::new(&val()?))),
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
            "--around" => {
                a.around = val()?
                    .parse()
                    .map_err(|_| "--around takes a count, e.g. 9")?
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
            "--datasheet" => a.datasheet = Some(PathBuf::from(val()?)),
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(a)
}

fn check(mut a: CheckArgs) -> Result<report::Status, String> {
    let mut design = nr_core::designfile::read_path(Path::new(&a.file))?;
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
    let lib = Library::load_dir(&a.materials.join("library")).map_err(|e| e.to_string())?;
    let aliases = Aliases::load(&a.materials.join("aliases.toml")).map_err(|e| e.to_string())?;
    let mut notes: Vec<String> = motor_notes
        .iter()
        .filter(|n| n.contains("thrust curve from"))
        .cloned()
        .collect();
    notes.extend(log_notes);
    let opts = CheckOptions {
        sim: a.sim,
        simulate: a.simulate,
        fly_missing: a.flight.is_none() && a.log.is_none(),
        fea: a.fea,
        conduction: a.conduction,
        adhesive: a.adhesive.clone(),
        resin: a.resin.clone(),
        transition_re: a.transition_re,
        tip_radius: a.tip_radius,
        gust: a.gust,
        around: a.around,
        fs: a.fs,
        opening_shock: a.opening_shock,
        assign: a.assign.clone(),
        notes,
    };
    let mut out = nr_core::check::run(&mut design, &lib, &aliases, &opts)?;
    for r in nr_core::plugin::run_all(&a.plugins, &design, &mut out) {
        if r.error.is_none() {
            eprintln!("plugin {}: {} check(s)", r.name, r.checks);
        }
    }
    for n in &out.sim_notes {
        eprintln!("note: {n}");
    }
    print_report(&out.report, &out.recovery, out.rail.as_ref());
    if let Some(path) = &a.datasheet {
        let site = nr_core::orkedit::LaunchSite::of(design.simulations.get(a.sim.unwrap_or(0)));
        std::fs::write(
            path,
            nr_core::datasheet::markdown(&design, Some(&out), &site),
        )
        .map_err(|e| e.to_string())?;
        println!("\ndata sheet written to {}", path.display());
    }
    if let Some(path) = &a.json {
        std::fs::write(
            path,
            serde_json::to_string_pretty(&out.to_json()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        println!("\nfull results written to {}", path.display());
    }
    if let Some(path) = &a.html {
        let page = viewer::render(
            &design,
            &out.report,
            &out.heating,
            out.strength.as_ref(),
            a.fs,
        );
        std::fs::write(path, page).map_err(|e| e.to_string())?;
        println!("3D viewer written to {}", path.display());
    }
    Ok(out.report.status)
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

/// Write a design (a `.ork` or a design file) as a RocketCooker design file.
fn convert(from: &Path, to: &Path) -> Result<(), String> {
    if !nr_core::designfile::is_design_file(to) {
        return Err(format!(
            "{}: write to a .nr.toml file; RocketCooker can't write .ork files from scratch yet",
            to.display()
        ));
    }
    let mut d = nr_core::designfile::read_path(from)?;
    for s in &mut d.simulations {
        s.branches.clear();
    }
    let text = nr_core::designfile::to_toml(&d)?;
    std::fs::write(to, text).map_err(|e| format!("{}: {e}", to.display()))?;
    eprintln!(
        "wrote {} ({} parts; flight data is not stored, nr check flies it)",
        to.display(),
        d.components.len()
    );
    Ok(())
}

fn export_step(from: &Path, to: &Path) -> Result<(), String> {
    let d = nr_core::designfile::read_path(from)?;
    let s = nr_core::stepexport::export(&d);
    std::fs::write(to, &s.text).map_err(|e| format!("{}: {e}", to.display()))?;
    eprintln!("wrote {} ({} solids)", to.display(), s.solids.len());
    if !s.skipped.is_empty() {
        eprintln!("not written (no solid shape): {}", s.skipped.join(", "));
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, file] if cmd == "inspect" => match nr_core::designfile::read_path(Path::new(file)) {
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
        [cmd, from, to] if cmd == "templates" => {
            match nr_core::designfile::read_path(Path::new(from))
                .and_then(|d| {
                    nr_core::templates::html(&d)
                        .ok_or_else(|| "nothing to cut in this design".to_string())
                })
                .and_then(|svg| std::fs::write(to, svg).map_err(|e| format!("{to}: {e}")))
            {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        [cmd, from, to] if cmd == "step" => match export_step(Path::new(from), Path::new(to)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        },
        [cmd, from, to] if cmd == "convert" => match convert(Path::new(from), Path::new(to)) {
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
