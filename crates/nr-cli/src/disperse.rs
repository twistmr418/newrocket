//! `nr disperse`: Monte Carlo flights of one stored simulation's settings.

use nr_core::montecarlo::{self, Distribution, Parameter, Settings, Stats};
use nr_core::sim::SimOptions;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

pub const USAGE: &str = "nr disperse <design.ork> [--sim N] [--runs N] [--seed S] [--vary PARAM=normal|uniform|log_normal:SPREAD]... [--motors PATH]... [--csv OUT]";

pub struct Args {
    file: String,
    sim: usize,
    runs: Option<usize>,
    seed: Option<u64>,
    vary: Vec<(Parameter, Distribution, f64)>,
    csv: Option<PathBuf>,
    motors: Vec<PathBuf>,
}

pub fn parse(args: &[String]) -> Result<Args, String> {
    let mut it = args.iter();
    let mut a = Args {
        file: it.next().ok_or("missing design file")?.clone(),
        sim: 0,
        runs: None,
        seed: None,
        vary: Vec::new(),
        csv: None,
        motors: Vec::new(),
    };
    while let Some(flag) = it.next() {
        let mut val = || it.next().cloned().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--sim" => a.sim = val()?.parse().map_err(|_| "--sim takes a number")?,
            "--runs" => a.runs = Some(val()?.parse().map_err(|_| "--runs takes a number")?),
            "--seed" => a.seed = Some(val()?.parse().map_err(|_| "--seed takes a number")?),
            "--csv" => a.csv = Some(PathBuf::from(val()?)),
            "--motors" => a.motors.push(PathBuf::from(val()?)),
            "--vary" => {
                let v = val()?;
                let bad = || format!("--vary takes PARAM=DISTRIBUTION:SPREAD, got {v}");
                let (p, rest) = v.split_once('=').ok_or_else(bad)?;
                let (d, s) = rest.split_once(':').ok_or_else(bad)?;
                let p = Parameter::from_xml_name(p.trim()).ok_or_else(|| {
                    let names: Vec<_> = Parameter::ALL.iter().map(|p| p.xml_name()).collect();
                    format!("unknown parameter {p}; one of {}", names.join(", "))
                })?;
                let d = Distribution::from_xml_name(d.trim()).ok_or_else(bad)?;
                let s: f64 = s.trim().parse().map_err(|_| bad())?;
                if d == Distribution::LogNormal && !p.is_multiplier() {
                    return Err(format!(
                        "log_normal only applies to multipliers, not {}",
                        p.xml_name()
                    ));
                }
                a.vary.push((p, d, s));
            }
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(a)
}

fn row(out: &mut String, label: &str, unit: &str, s: Option<Stats>) {
    if let Some(s) = s {
        let _ = writeln!(
            out,
            "  {label:<20} {:>9.1} ± {:<7.1} 5–95 %: {:>8.1} – {:<8.1} range {:.1} – {:.1} {unit}",
            s.mean,
            s.sd,
            s.quantile(0.05),
            s.quantile(0.95),
            s.min,
            s.max
        );
    }
}

pub fn run(a: Args) -> Result<(), String> {
    let mut design = nr_core::ork::read_file(Path::new(&a.file)).map_err(|e| e.to_string())?;
    for n in nr_core::motordb::fill_missing(&mut design, &a.motors) {
        eprintln!("note: {n}");
    }
    let sim = design.simulations.get(a.sim);
    let base = sim.map(SimOptions::from_simulation).unwrap_or_default();
    let mut settings = sim
        .and_then(|s| s.dispersion.clone())
        .unwrap_or_else(Settings::typical);
    let from_file = sim.is_some_and(|s| s.dispersion.is_some());
    if let Some(n) = a.runs {
        settings.runs = n;
    }
    if let Some(s) = a.seed {
        settings.seed = s;
    }
    for v in &a.vary {
        settings.uncertainties.retain(|u| u.0 != v.0);
        settings.uncertainties.push(*v);
    }
    if settings.runs == 0 {
        return Err("--runs must be at least 1".into());
    }

    let mut out = String::new();
    let _ = writeln!(
        out,
        "{} — {}: {} runs, seed {}",
        design.name,
        sim.map_or("default launch", |s| s.name.as_str()),
        settings.runs,
        settings.seed
    );
    let _ = writeln!(
        out,
        "uncertainties ({}):",
        if from_file {
            "from the file"
        } else {
            "typical club launch, assumed; set your own with --vary"
        }
    );
    for (p, d, s) in &settings.uncertainties {
        let shown = match p {
            Parameter::WindDirection
            | Parameter::LaunchGuideAngle
            | Parameter::LaunchGuideDirection => {
                format!("{:.1}°", s.to_degrees())
            }
            Parameter::WindSpeed => format!("{s} m/s"),
            Parameter::CgAxial => format!("{:.1} mm", s * 1e3),
            Parameter::IgnitionDelay | Parameter::DeploymentDelay => format!("{s} s"),
            _ => format!("{:.1} %", s * 100.0),
        };
        let _ = writeln!(out, "  {:<24} {:?} {shown}", p.xml_name(), d);
    }

    let r = montecarlo::run(&design, &base, &settings);
    let _ = writeln!(out, "\nflight (mean ± sd):");
    row(&mut out, "apogee", "m", r.apogee());
    row(&mut out, "max speed", "m/s", r.max_velocity());
    if let Some(m) = r.max_mach() {
        let _ = writeln!(
            out,
            "  {:<20} {:>9.3} ± {:<7.3} 5–95 %: {:>8.3} – {:<8.3} range {:.3} – {:.3}",
            "max Mach",
            m.mean,
            m.sd,
            m.quantile(0.05),
            m.quantile(0.95),
            m.min,
            m.max
        );
    }
    row(&mut out, "max acceleration", "m/s²", r.max_acceleration());
    row(&mut out, "time to apogee", "s", r.time_to_apogee());
    row(&mut out, "flight time", "s", r.flight_time());
    row(&mut out, "landing speed", "m/s", r.landing_velocity());
    let _ = writeln!(
        out,
        "\nlandings (from the pad; bearing clockwise from north):"
    );
    for d in r.dispersions() {
        let _ = writeln!(
            out,
            "  {:<20} n={:<4} mean {:>6.0} m at {:>3.0}°   1σ ellipse {:.0} × {:.0} m along {:.0}°   50 % within {:.0} m, 95 % within {:.0} m of the mean",
            d.body,
            d.n,
            d.mean_range(),
            d.mean_east.atan2(d.mean_north).to_degrees().rem_euclid(360.0),
            d.sigma_major,
            d.sigma_minor,
            d.major_bearing.to_degrees(),
            d.containment_radius(0.5),
            d.containment_radius(0.95)
        );
    }
    if r.failed() > 0 {
        let _ = writeln!(out, "\n{} runs failed:", r.failed());
        for run in r.runs.iter().filter_map(|x| x.error.as_ref()).take(5) {
            let _ = writeln!(out, "  {run}");
        }
    }
    print!("{out}");

    if let Some(path) = a.csv {
        let mut csv = String::from("run");
        for p in Parameter::ALL {
            let _ = write!(csv, ",{}", p.xml_name());
        }
        csv.push_str(",apogee,max_velocity,max_mach,max_acceleration,time_to_apogee,flight_time,landing_velocity,body,east,north,error\n");
        for (i, run) in r.runs.iter().enumerate() {
            let head = {
                let mut h = format!("{}", i + 1);
                for p in Parameter::ALL {
                    let _ = write!(h, ",{}", run.sample.get(p));
                }
                let _ = write!(
                    h,
                    ",{},{},{},{},{},{},{}",
                    run.apogee,
                    run.max_velocity,
                    run.max_mach,
                    run.max_acceleration,
                    run.time_to_apogee,
                    run.flight_time,
                    run.landing_velocity
                );
                h
            };
            let err = run.error.as_deref().unwrap_or("").replace([',', '\n'], ";");
            if run.landings.is_empty() {
                let _ = writeln!(csv, "{head},,,,{err}");
            }
            for l in &run.landings {
                let _ = writeln!(
                    csv,
                    "{head},{},{},{},{err}",
                    l.body.replace(',', ";"),
                    l.east,
                    l.north
                );
            }
        }
        std::fs::write(&path, csv).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("\nwrote {}", path.display());
    }
    Ok(())
}
