//! `nr` command-line tool.
//!
//! ```text
//! nr inspect <design.ork>     list parts, materials and stored flights
//! nr check <design.ork> [--sim N] [--materials DIR] [--adhesive ID] [--resin ID]
//!          [--transition-re RE] [--tip-radius M] [--json OUT]
//!                             heat every part along a stored flight and
//!                             report per-part verdicts
//! ```

use nr_core::design::{Design, Geometry};
use nr_core::heating::{self, HeatingOptions};
use nr_core::materials::{Aliases, Library};
use nr_core::report::{self, ReportOptions};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!("usage: nr inspect <design.ork>");
    eprintln!("       nr check <design.ork> [--sim N] [--materials DIR] [--adhesive ID] [--resin ID] [--transition-re RE] [--tip-radius M] [--json OUT]");
    ExitCode::from(2)
}

struct CheckArgs {
    file: String,
    sim: Option<usize>,
    materials: PathBuf,
    adhesive: Option<String>,
    resin: Option<String>,
    transition_re: Option<f64>,
    tip_radius: Option<f64>,
    json: Option<PathBuf>,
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
        materials: default_materials,
        adhesive: None,
        resin: None,
        transition_re: None,
        tip_radius: None,
        json: None,
    };
    while let Some(flag) = it.next() {
        let mut val = || it.next().cloned().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--sim" => a.sim = Some(val()?.parse().map_err(|_| "--sim takes a number")?),
            "--materials" => a.materials = PathBuf::from(val()?),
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
            "--json" => a.json = Some(PathBuf::from(val()?)),
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(a)
}

fn check(a: CheckArgs) -> Result<report::Status, String> {
    let design = nr_core::ork::read_file(Path::new(&a.file)).map_err(|e| e.to_string())?;
    let lib = Library::load_dir(&a.materials.join("library")).map_err(|e| e.to_string())?;
    let aliases = Aliases::load(&a.materials.join("aliases.toml")).map_err(|e| e.to_string())?;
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
            .ok_or("the design has no stored flights; simulate it in OpenRocket and save")?,
    };
    let mut hopts = HeatingOptions {
        transition_reynolds: a.transition_re,
        ..Default::default()
    };
    if let Some(r) = a.tip_radius {
        hopts.nose_tip_radius = r;
    }
    let heating = heating::analyse(&design, sim, &lib, &aliases, &hopts)?;
    let assumptions = vec![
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
    let ropts = ReportOptions {
        adhesive: a.adhesive.clone(),
        resin: a.resin.clone(),
        ..Default::default()
    };
    let rep = report::build(&design, sim, &heating, &lib, &aliases, &ropts, assumptions);
    print_report(&rep);
    if let Some(path) = &a.json {
        let json = serde_json::json!({ "report": rep, "heating": heating });
        std::fs::write(
            path,
            serde_json::to_string_pretty(&json).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        println!("\nfull results written to {}", path.display());
    }
    Ok(rep.status)
}

fn print_report(r: &report::Report) {
    println!(
        "{} — {} (max Mach {:.2})\n",
        r.design, r.simulation, r.max_mach
    );
    println!(
        "{:<9} {:<26} {:<24} {:>10} {:>8} {:>10}",
        "verdict", "part", "material", "peak skin", "at s", "inner"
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
            "{:<9} {:<26} {:<24} {:>10} {:>8} {:>10}",
            p.status.label(),
            name,
            mat,
            t(p.peak_surface_temperature),
            p.peak_surface_time
                .map(|v| format!("{v:.1}"))
                .unwrap_or_else(|| "-".into()),
            t(p.peak_inner_temperature)
        );
        for c in &p.checks {
            if c.status != report::Status::Pass {
                println!("          {}: {} — {}", c.name, c.status.label(), c.detail);
            }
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
            Geometry::Ring {
                outer_radius,
                inner_radius,
            } => format!("Ø{}/{}", mm(2.0 * outer_radius), mm(2.0 * inner_radius)),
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
        _ => usage(),
    }
}
