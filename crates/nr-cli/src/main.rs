//! `nr` command-line tool.
//!
//! ```text
//! nr inspect <design.ork>     list parts, materials and stored flights
//! ```

use nr_core::design::{Design, Geometry};
use std::path::Path;
use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!("usage: nr inspect <design.ork>");
    ExitCode::from(2)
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
        _ => usage(),
    }
}
