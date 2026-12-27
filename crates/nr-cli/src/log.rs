//! `nr log`: an altimeter log next to the simulation, with fitted factors.

use nr_core::design::{Design, Simulation};
use nr_core::flightlog::{self, Comparison, Summary};
use nr_core::sim::SimOptions;
use std::path::{Path, PathBuf};

pub const USAGE: &str = "nr log <design.ork> <altimeter.csv> [--sim N] [--motors PATH]...";

fn read_log(path: &Path) -> Result<flightlog::FlightLog, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    flightlog::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn ensure_sim(design: &mut Design, i: usize) -> Result<(), String> {
    if design.simulations.is_empty() && i == 0 {
        design.simulations.push(Simulation {
            name: "RocketCooker simulation".into(),
            motor_config: design.default_config.clone(),
            ..Default::default()
        });
    }
    if i >= design.simulations.len() {
        return Err(format!("no simulation {i}"));
    }
    Ok(())
}

fn compare(design: &mut Design, i: usize, path: &Path) -> Result<Comparison, String> {
    ensure_sim(design, i)?;
    let log = read_log(path)?;
    let opts = SimOptions::from_simulation(&design.simulations[i]);
    flightlog::compare(design, &opts, &log)
}

/// Flies simulation `i` fitted to the log and stores it; returns notes.
pub fn calibrate(design: &mut Design, i: usize, path: &Path) -> Result<Vec<String>, String> {
    let c = compare(design, i, path)?;
    let mut notes = vec![format!(
        "flight fitted to the altimeter log {}: drag ×{}, parachute drag ×{} (logged apogee {:.0} m, descent {:.1} m/s)",
        path.file_name().unwrap_or_default().to_string_lossy(),
        c.drag_factor.map_or("1 (no fit)".into(), |f| format!("{f:.2}")),
        c.recovery_factor.map_or("1 (no fit)".into(), |f| format!("{f:.2}")),
        c.measured.apogee,
        c.measured.descent
    )];
    notes.extend(c.notes.iter().cloned());
    let length = design.length();
    let fly = nr_core::sim::fly_into(design, i, &c.calibrated_options, length);
    if let Some(e) = fly.iter().find(|n| n.contains("could not be simulated")) {
        return Err(e.clone());
    }
    for n in &notes {
        eprintln!("note: {n}");
    }
    Ok(notes)
}

fn line(label: &str, unit: &str, f: impl Fn(&Summary) -> f64, c: &Comparison) {
    let (m, s, k) = (f(&c.measured), f(&c.simulated), f(&c.calibrated));
    let pct = |x: f64| {
        if m.abs() > 1e-9 && x.is_finite() {
            format!("{:+.0} %", 100.0 * (x / m - 1.0))
        } else {
            String::new()
        }
    };
    let m_text = if m.is_finite() {
        format!("{m:.1}")
    } else {
        "–".into()
    };
    println!(
        "  {label:<18} {m_text:>9} {s:>11.1} {:>7} {k:>11.1} {:>7}  {unit}",
        pct(s),
        pct(k)
    );
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut it = args.iter();
    let file = it.next().ok_or("missing design file")?;
    let log = PathBuf::from(it.next().ok_or("missing altimeter log")?);
    let mut sim = 0;
    let mut motors = Vec::new();
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--motors" => motors.push(PathBuf::from(it.next().ok_or("--motors needs a path")?)),
            "--sim" => {
                sim = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or("--sim takes a number")?
            }
            other => return Err(format!("unknown option {other}")),
        }
    }
    let mut design = nr_core::designfile::read_path(Path::new(file))?;
    for n in nr_core::motordb::fill_missing(&mut design, &motors) {
        eprintln!("note: {n}");
    }
    let c = compare(&mut design, sim, &log)?;
    println!(
        "{} — {} against {}",
        design.name,
        design.simulations[sim].name,
        log.display()
    );
    println!(
        "\n  {:<18} {:>9} {:>11} {:>7} {:>11} {:>7}",
        "", "logged", "simulated", "", "fitted", ""
    );
    line("apogee", "m", |s| s.apogee, &c);
    line("time to apogee", "s", |s| s.time_to_apogee, &c);
    line("max climb speed", "m/s", |s| s.max_velocity, &c);
    line("descent (main)", "m/s", |s| s.descent, &c);
    if c.measured.drogue_descent.is_some() {
        line(
            "descent (drogue)",
            "m/s",
            |s| s.drogue_descent.unwrap_or(f64::NAN),
            &c,
        );
    }
    line("flight time", "s", |s| s.flight_time, &c);
    println!();
    match c.drag_factor {
        Some(f) => println!(
            "drag ×{f:.2} matches the logged apogee (this also absorbs any shortfall in motor thrust)"
        ),
        None => println!("no drag factor matches the logged apogee"),
    }
    if let Some(r) = c.recovery_factor {
        println!("parachute drag ×{r:.2} matches the logged descent speed");
    }
    for n in &c.notes {
        println!("note: {n}");
    }
    println!(
        "\n`nr check {file} --log {}` checks the parts along the fitted flight.",
        log.display()
    );
    Ok(())
}
