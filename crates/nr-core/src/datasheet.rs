//! A plain-text data sheet of a design and its check, in Markdown: every
//! part with its size, material, mass and position, the motor, stability,
//! launch site, flight and every check with its numbers. Written to be
//! pasted into an AI assistant (or a design review) as complete context.

use crate::check::CheckOutput;
use crate::design::{Design, FinShape, Geometry};
use crate::orkedit::LaunchSite;
use std::fmt::Write;

fn mm(v: f64) -> String {
    format!("{:.1}", v * 1000.0)
}

fn dims(g: &Geometry, length: f64) -> String {
    match g {
        Geometry::NoseCone {
            shape,
            shape_parameter,
            aft_radius,
            thickness,
            flipped,
        } => format!(
            "{}{shape} (parameter {shape_parameter:.2}), length {} mm, base diameter {} mm, wall {} mm",
            if *flipped { "tail cone, " } else { "" },
            mm(length),
            mm(2.0 * aft_radius),
            mm(*thickness)
        ),
        Geometry::Transition {
            shape,
            fore_radius,
            aft_radius,
            thickness,
        } => format!(
            "{shape}, length {} mm, diameter {} to {} mm, wall {} mm",
            mm(length),
            mm(2.0 * fore_radius),
            mm(2.0 * aft_radius),
            mm(*thickness)
        ),
        Geometry::Tube {
            outer_radius,
            thickness,
        } => format!(
            "length {} mm, outer diameter {} mm, wall {} mm",
            mm(length),
            mm(2.0 * outer_radius),
            mm(*thickness)
        ),
        Geometry::FinSet {
            count,
            shape,
            thickness,
            cant,
            cross_section,
            tab,
            ..
        } => {
            let plan = match shape {
                FinShape::Trapezoid {
                    root_chord,
                    tip_chord,
                    sweep,
                    height,
                } => format!(
                    "trapezoidal, root chord {} mm, tip chord {} mm, sweep {} mm, span {} mm",
                    mm(*root_chord),
                    mm(*tip_chord),
                    mm(*sweep),
                    mm(*height)
                ),
                FinShape::Elliptical { root_chord, height } => format!(
                    "elliptical, root chord {} mm, span {} mm",
                    mm(*root_chord),
                    mm(*height)
                ),
                FinShape::Freeform { points } => format!(
                    "freeform outline (x, y mm): {}",
                    points
                        .iter()
                        .map(|p| format!("({}, {})", mm(p[0]), mm(p[1])))
                        .collect::<Vec<_>>()
                        .join(" ")
                ),
            };
            let tab = tab.map_or(String::new(), |[h, l, f]| {
                format!(
                    ", through-the-wall tab {} mm deep × {} mm long from {} mm behind the root leading edge",
                    mm(h),
                    mm(l),
                    mm(f)
                )
            });
            format!(
                "{count} fins, {plan}, thickness {} mm, {cross_section} edges, cant {:.1}°{tab}",
                mm(*thickness),
                cant.to_degrees()
            )
        }
        Geometry::TubeFinSet {
            count,
            outer_radius,
            thickness, ..
        } => format!(
            "{count} tube fins, length {} mm, outer diameter {} mm, wall {} mm",
            mm(length),
            mm(2.0 * outer_radius),
            mm(*thickness)
        ),
        Geometry::Ring {
            outer_radius,
            inner_radius,
        } => format!(
            "thickness {} mm, outer diameter {} mm, inner diameter {} mm",
            mm(length),
            mm(2.0 * outer_radius),
            mm(2.0 * inner_radius)
        ),
        Geometry::Recovery { cd, area, lines } => {
            let d = (4.0 * area / std::f64::consts::PI).sqrt();
            let lines = lines.as_ref().map_or(String::new(), |l| {
                format!(", {} shroud lines {} mm", l.count, mm(l.length))
            });
            format!(
                "drag area {:.4} m² (diameter {} mm), Cd {}{lines}",
                area,
                mm(d),
                cd.map_or("auto".into(), |c| format!("{c:.2}"))
            )
        }
        Geometry::ShockCord { length } => format!("cord length {:.2} m", length),
        Geometry::RailButton {
            outer_diameter,
            height,
            ..
        } => format!(
            "outer diameter {} mm, height {} mm",
            mm(*outer_diameter),
            mm(*height)
        ),
        Geometry::Other => format!("packed length {} mm", mm(length)),
    }
}

/// The data sheet. `check` is the last check of this design (if it is
/// still current); `site` the launch site.
pub fn markdown(design: &Design, check: Option<&CheckOutput>, site: &LaunchSite) -> String {
    let mut s = String::new();
    let stab = crate::stability::at_launch(design, None, 0.3);
    let _ = writeln!(s, "# Data sheet: {}\n", design.name);
    let _ = writeln!(
        s,
        "Made by RocketCooker {} for review or for an AI assistant. SI units; lengths in mm; positions measured from the nose tip, aft positive. Values come from the design file and RocketCooker's own models; see the assumptions at the end.\n",
        env!("CARGO_PKG_VERSION")
    );
    if let Some(d) = &design.designer {
        let _ = writeln!(s, "Designer: {d}\n");
    }
    let _ = writeln!(s, "## Summary\n");
    let _ = writeln!(s, "- Length: {} mm", mm(design.length()));
    let _ = writeln!(
        s,
        "- Largest diameter: {} mm",
        mm(2.0 * design.max_radius())
    );
    let _ = writeln!(s, "- Lift-off mass: {:.1} g", stab.mass * 1000.0);
    let _ = writeln!(
        s,
        "- Mass without motors: {:.1} g",
        stab.structure_mass * 1000.0
    );
    let _ = writeln!(
        s,
        "- CG {} mm and CP {} mm from the tip (Mach 0.3): stability margin {:.2} calibers",
        mm(stab.cg),
        mm(stab.cp),
        stab.margin_calibers
    );
    let _ = writeln!(
        s,
        "- Motors in the checked flight: {}",
        if stab.motors.is_empty() {
            "none".into()
        } else {
            stab.motors.join(", ")
        }
    );
    if !design.motor_mounts.is_empty() {
        let _ = writeln!(s, "- Motors this design is set up for:");
    }
    for mount in &design.motor_mounts {
        for mm_ in mount.motors.values() {
            if let Some(m) = design.motor_for(mm_) {
                let _ = writeln!(
                    s,
                    "  - {} {}: total impulse {:.1} N·s, burn {:.2} s, average thrust {:.1} N, propellant {:.1} g, delay {}",
                    mm_.manufacturer,
                    mm_.designation,
                    m.total_impulse(),
                    m.burn_time(),
                    m.total_impulse() / m.burn_time().max(1e-9),
                    (m.mass_at(0.0) - m.burnout_mass()) * 1000.0,
                    mm_.delay.map_or("plugged".into(), |d| format!("{d:.0} s"))
                );
            }
        }
    }
    let _ = writeln!(s, "\n## Launch site\n");
    let _ = writeln!(s, "- Altitude: {:.0} m", site.altitude);
    let _ = writeln!(
        s,
        "- Air: {}",
        match (site.temperature, site.pressure) {
            (Some(t), Some(p)) => format!("{:.1} °C, {:.1} hPa", t - 273.15, p / 100.0),
            _ => "standard atmosphere".into(),
        }
    );
    if site.wind_levels.is_empty() {
        let _ = writeln!(s, "- Average wind: {:.1} m/s", site.wind_speed);
    } else {
        let levels: Vec<String> = site
            .wind_levels
            .iter()
            .map(|l| format!("{:.0} m: {:.1} m/s from {:.0}°", l[0], l[1], l[2]))
            .collect();
        let _ = writeln!(s, "- Wind by height above the site: {}", levels.join("; "));
    }
    let _ = writeln!(
        s,
        "- Rail: {:.2} m at {:.0}° from vertical",
        site.rod_length, site.rod_angle
    );
    let _ = writeln!(s, "\n## Parts\n");
    let _ = writeln!(
        s,
        "| Part | Type | Inside | Front at (mm) | Size | Material | Mass (g) |"
    );
    let _ = writeln!(s, "|---|---|---|---|---|---|---|");
    for c in &design.components {
        let parent = c
            .parent
            .map(|p| design.components[p].name.clone())
            .unwrap_or_else(|| {
                design
                    .stages
                    .get(c.stage)
                    .map_or("".into(), |st| st.name.clone())
            });
        let mat = c
            .material
            .as_ref()
            .map_or("none".into(), |m| match m.kind.as_str() {
                "surface" => format!("{} ({:.3} kg/m²)", m.name, m.density),
                "line" => format!("{} ({:.4} kg/m)", m.name, m.density),
                _ => format!("{} ({:.0} kg/m³)", m.name, m.density),
            });
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} | {} | {} | {:.1} |",
            c.name.replace('|', "/"),
            c.kind,
            parent.replace('|', "/"),
            mm(c.x),
            dims(&c.geometry, c.length).replace('|', "/"),
            mat.replace('|', "/"),
            c.mass * 1000.0
        );
    }
    if let Some(out) = check {
        let sim = &design.simulations[out.sim];
        let _ = writeln!(s, "\n## Flight: {}\n", sim.name);
        for (k, label, unit, scale) in [
            ("maxaltitude", "Apogee", "m", 1.0),
            ("maxvelocity", "Top speed", "m/s", 1.0),
            ("maxmach", "Top Mach", "", 1.0),
            ("maxacceleration", "Peak acceleration", "m/s²", 1.0),
            ("timetoapogee", "Time to apogee", "s", 1.0),
            ("flighttime", "Flight time", "s", 1.0),
            ("groundhitvelocity", "Landing speed", "m/s", 1.0),
            ("launchrodvelocity", "Speed off the rail", "m/s", 1.0),
        ] {
            if let Some(v) = sim.summary.get(k) {
                let _ = writeln!(s, "- {label}: {:.2} {unit}", v * scale);
            }
        }
        let r = &out.report;
        let _ = writeln!(s, "\n## Check: {}\n", r.status.label());
        for p in &r.parts {
            let mut head = format!("### {} ({}): {}", p.name, p.kind, p.status.label());
            if let Some(t) = p.peak_surface_temperature {
                let _ = write!(head, ", peak skin {:.0} °C", t - 273.15);
            }
            if let Some(u) = p.utilisation {
                let _ = write!(
                    head,
                    ", uses {:.0} % of its strength with the factor of safety",
                    u * 100.0
                );
            }
            let _ = writeln!(s, "{head}\n");
            if let Some(m) = &p.material {
                let _ = writeln!(
                    s,
                    "Material: {m}{}\n",
                    p.library_id
                        .as_ref()
                        .map_or(String::new(), |id| format!(" (library: {id})"))
                );
            }
            for c in &p.checks {
                let _ = writeln!(s, "- {}: {}. {}", c.name, c.status.label(), c.detail);
            }
            let _ = writeln!(s);
        }
        if !r.warnings.is_empty() {
            let _ = writeln!(s, "## Warnings\n");
            for w in &r.warnings {
                let _ = writeln!(s, "- {w}");
            }
            let _ = writeln!(s);
        }
        let _ = writeln!(s, "## Assumptions\n");
        for a in &r.assumptions {
            let _ = writeln!(s, "- {a}");
        }
    } else {
        let _ = writeln!(
            s,
            "\nNo check results: run the check for heating, loads, stress, flutter and recovery verdicts."
        );
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_lists_every_part_and_the_site() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../validation/openrocket/examples/A simple model rocket.ork"
        );
        let design = crate::ork::read_file(std::path::Path::new(path)).unwrap();
        let site = LaunchSite::of(design.simulations.first());
        let md = markdown(&design, None, &site);
        assert!(md.starts_with("# Data sheet"));
        for c in &design.components {
            assert!(md.contains(&c.name), "missing {}", c.name);
        }
        assert!(md.contains("Launch site"));
    }
}
