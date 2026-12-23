//! Structural checks along the flight: airframe compression and bending,
//! shell buckling, fin root bending and fin flutter.

use crate::body_freedom;
use crate::constants::{GAMMA_AIR, R_AIR};
use crate::design::{Design, Geometry};
use crate::heating::HeatingResult;
use crate::loads::LoadResult;
use crate::materials::{Aliases, Library, Material};
use crate::report::{Check, Status};
use crate::safety;
use crate::structures::{flutter_speed, FinPlanform, FinSection, Tube};
use serde::Serialize;

mod fea;
mod mount;
pub use mount::ring_moment;

#[derive(Debug, Clone)]
pub struct StrengthOptions {
    /// Factor of safety on stresses.
    pub factor_of_safety: f64,
    /// Required ratio of flutter speed to flight speed.
    pub flutter_ratio: f64,
    /// Poisson's ratio when the material has none recorded.
    pub default_poisson: f64,
    /// Glass transition of the laminating resin, K, with a label naming it,
    /// for composites that record no Tg of their own.
    pub resin_tg: Option<(f64, String)>,
    /// Also model tubes and fins with CalculiX (`nr check --fea`).
    pub fea: bool,
    /// Library id of the glue in fin roots and fillets, if known: the root
    /// joint is then checked too.
    pub adhesive: Option<String>,
    /// Flight configuration being checked, for the motor's thrust.
    pub motor_config: Option<String>,
}

impl Default for StrengthOptions {
    fn default() -> Self {
        Self {
            factor_of_safety: 1.5,
            flutter_ratio: 1.5,
            default_poisson: 0.3,
            resin_tg: None,
            fea: false,
            adhesive: None,
            motor_config: None,
        }
    }
}

/// Worst load along the airframe at one station, for plots and the viewer.
#[derive(Debug, Clone, Serialize)]
pub struct Envelope {
    pub x: f64,
    pub max_axial: f64,
    pub max_moment: f64,
}

/// Structural results of one part.
#[derive(Debug, Clone, Serialize)]
pub struct PartStrength {
    pub component: usize,
    pub checks: Vec<Check>,
    /// Peak stress, Pa, for tubes and fins.
    pub peak_stress: Option<f64>,
    /// Highest utilisation (applied · FS / allowable) over all checks.
    pub utilisation: Option<f64>,
    /// Peak stress at each checked station along the part: [x, Pa].
    pub stress_profile: Vec<[f64; 2]>,
    /// Utilisation at each checked station against the lowest allowable: [x, −].
    pub utilisation_profile: Vec<[f64; 2]>,
    /// FE von Mises stress per element (`--fea`), Pa: tubes [x from the
    /// nose tip, angle round the axis (rad), stress]; fins [chord fraction
    /// from the root leading edge, span fraction, stress].
    pub fe_map: Vec<[f64; 3]>,
    /// Allowable stress the FE map is judged against, Pa.
    pub fe_allowable: Option<f64>,
    /// Stress the flight stress is judged against, Pa (tubes and noses: the
    /// lower of strength and buckling; fins: root bending), at the part's
    /// hottest moment, and what sets it.
    pub allowable: Option<(f64, String)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StrengthResult {
    pub envelope: Vec<Envelope>,
    pub parts: Vec<PartStrength>,
}

const ROOM: f64 = 293.15;

fn mpa(p: f64) -> String {
    format!("{:.2} MPa", p / 1e6)
}

/// Temperature at which to take strength: the part's peak surface
/// temperature, or room temperature when it was not heated.
fn part_temperature(heating: Option<&HeatingResult>, component: usize) -> f64 {
    heating
        .and_then(|h| h.parts.iter().find(|p| p.component == component))
        .and_then(|p| p.peak_surface())
        .map_or(293.15, |p| p.0.max(293.15))
}

/// Hottest fin face near the root (surface stations within 11 % of the
/// span, not the leading edge itself), where the fillets and the root glue
/// line sit. Falls back to the whole
/// part's peak.
fn root_temperature(heating: Option<&HeatingResult>, component: usize) -> f64 {
    heating
        .and_then(|h| h.parts.iter().find(|p| p.component == component))
        .and_then(|p| {
            p.stations
                .iter()
                .filter(|s| {
                    s.span_fraction <= 0.11
                        && matches!(s.kind, crate::heating::StationKind::Surface { .. })
                })
                .map(|s| s.peak_surface_temperature)
                .reduce(f64::max)
        })
        .map_or_else(|| part_temperature(heating, component), |t| t.max(293.15))
}

pub(crate) fn library_material<'a>(
    design: &Design,
    component: usize,
    heating: Option<&HeatingResult>,
    lib: &'a Library,
    aliases: &Aliases,
) -> Option<&'a Material> {
    heating
        .and_then(|h| h.parts.iter().find(|p| p.component == component))
        .and_then(|p| p.material.as_ref())
        .and_then(|m| m.library_id.as_deref())
        .or_else(|| {
            let c = &design.components[component];
            aliases.resolve_part(&c.name, c.material.as_ref().map(|m| m.name.as_str()))
        })
        .and_then(|id| lib.get(id))
}

/// First of several properties the material has at temperature `t`.
/// Glass transition of the resin that governs a composite's hot strength:
/// the material's own (wet first), else the resin named for the run.
pub(crate) fn composite_tg(m: &Material, opts: &StrengthOptions) -> Option<(f64, String)> {
    if m.category != "composite" {
        return None;
    }
    m.limit("glass_transition_wet")
        .or_else(|| m.limit("glass_transition"))
        .map(|tg| (tg, format!("its own Tg {:.0} °C", tg - 273.15)))
        .or_else(|| opts.resin_tg.clone())
}

/// First of several properties the material has at temperature `t`.
///
/// Values are never extrapolated. The one exception is a composite above its
/// recorded range with a known resin Tg: its room-temperature value is
/// scaled by Chamis's published hygrothermal fit, which is conservative for
/// fibre-dominated properties and reaches zero at Tg.
/// Strengths a part in bending is checked against, best first. Paper and
/// cardboard fail first on the compressed face, so their compressive
/// strength (the weakest direction in the library) is a lower bound when
/// nothing better is known.
fn bending_properties(m: &Material) -> &'static [&'static str] {
    if m.category == "paper" {
        &[
            "flexural_strength",
            "tensile_strength",
            "yield_strength",
            "compressive_strength",
        ]
    } else {
        &["flexural_strength", "tensile_strength", "yield_strength"]
    }
}

pub(crate) fn property(
    m: &Material,
    names: &[&str],
    t: f64,
    tg: Option<&(f64, String)>,
) -> Result<(f64, String), String> {
    let mut last = format!("no {} recorded for {}", names.join(" or "), m.name);
    for n in names {
        let label = n.replace('_', " ");
        match m.property_at(n, t) {
            Ok(v) => return Ok((v, label)),
            Err(e) if m.properties.contains_key(*n) => {
                let room = m.property_at(n, ROOM);
                if let (Ok(v0), Some((tg, src))) = (&room, tg) {
                    if t > ROOM {
                        let f = safety::chamis_retention(*tg, t, *tg, ROOM);
                        return Ok((
                            v0 * f,
                            format!(
                                "{label} {:.0} % of its room value at {:.0} °C (Chamis resin-softening fit, NASA TM-83320, using {src})",
                                100.0 * f,
                                t - 273.15
                            ),
                        ));
                    }
                }
                // Say what the room-temperature value is, so the user knows
                // what data would settle it.
                last = match room {
                    Ok(v) => format!(
                        "{e}; the room-temperature {label} is {v:.3e}, with no value recorded at {:.0} °C{}",
                        t - 273.15,
                        if m.category == "composite" {
                            " (give the resin with --resin to estimate it)"
                        } else {
                            ""
                        }
                    ),
                    Err(_) => e.to_string(),
                };
            }
            Err(_) => {}
        }
    }
    Err(last)
}

fn verdict_check(
    name: &str,
    allow: f64,
    applied: f64,
    fs: f64,
    detail: String,
    time: f64,
) -> Check {
    let status: Status = safety::load_verdict(allow, applied, fs).into();
    let ms = safety::margin_of_safety(allow, applied, fs);
    Check {
        name: name.into(),
        status,
        detail: format!("{detail}; margin of safety {ms:+.2} at FS {fs}"),
        time: Some(time),
    }
}

fn no_data(name: &str, detail: String, time: Option<f64>) -> Check {
    Check {
        name: name.into(),
        status: Status::NoData,
        detail,
        time,
    }
}

/// Run every structural check.
pub fn analyse(
    design: &Design,
    loads: &LoadResult,
    heating: Option<&HeatingResult>,
    lib: &Library,
    aliases: &Aliases,
    opts: &StrengthOptions,
) -> StrengthResult {
    let fs = opts.factor_of_safety;
    let envelope = loads
        .stations
        .iter()
        .enumerate()
        .map(|(k, &x)| Envelope {
            x,
            max_axial: loads.samples.iter().map(|s| s.axial[k]).fold(0.0, f64::max),
            max_moment: loads
                .samples
                .iter()
                .map(|s| s.moment[k].abs())
                .fold(0.0, f64::max),
        })
        .collect();

    let mut parts = Vec::new();
    for (ci, c) in design.components.iter().enumerate() {
        // Sections to check: (x, outer radius, wall).
        let sections: Vec<(f64, f64, f64)> = match &c.geometry {
            Geometry::Tube {
                outer_radius,
                thickness,
            } if c.kind == "bodytube" => {
                let (a, b) = (loads.station(c.x), loads.station(c.x + c.length));
                (a..=b)
                    .map(|k| (loads.stations[k], *outer_radius, *thickness))
                    .collect()
            }
            Geometry::NoseCone {
                aft_radius,
                thickness,
                ..
            } => vec![(c.x + c.length, *aft_radius, *thickness)],
            Geometry::Transition {
                fore_radius,
                aft_radius,
                thickness,
                ..
            } => vec![
                (c.x, *fore_radius, *thickness),
                (c.x + c.length, *aft_radius, *thickness),
            ],
            _ => Vec::new(),
        };
        let is_fin = matches!(
            c.geometry,
            Geometry::FinSet { .. } | Geometry::TubeFinSet { .. }
        );
        if sections.is_empty() && !is_fin {
            continue;
        }
        let temp = part_temperature(heating, ci);
        let mat = library_material(design, ci, heating, lib, aliases);
        let mut checks = Vec::new();
        let mut peak_stress = None;
        let mut stress_profile: Vec<[f64; 2]> = Vec::new();
        let mut fe_map: Vec<[f64; 3]> = Vec::new();
        let mut fe_allowable: Option<f64> = None;
        let mut allowable: Option<(f64, String)> = None;
        let mut utilisation_profile: Vec<[f64; 2]> = Vec::new();
        let mut utilisation: Option<f64> = None;
        let mut note_util = |u: f64| {
            // Capped so a zero allowable (resin above Tg) stays a finite number.
            let u = if u.is_finite() { u.min(99.99) } else { 99.99 };
            utilisation = Some(utilisation.map_or(u, |x: f64| x.max(u)));
        };

        if !sections.is_empty() {
            // Worst combined compressive stress over stations and time.
            let mut worst = (0.0, 0.0, 0.0, 0.0, 0.0); // stress, time, N, M, buckling-equivalent
            let mut worst_tube = None;
            let mut allow_min: Option<f64> = None;
            for &(x, r, t) in &sections {
                if r <= 0.0 || t <= 0.0 {
                    continue;
                }
                let tube = Tube {
                    outer_diameter: 2.0 * r,
                    wall: t.min(r),
                };
                let k = loads.station(x);
                let mut here: f64 = 0.0;
                for s in &loads.samples {
                    let (n, m) = (s.axial[k].max(0.0), s.moment[k]);
                    let sigma = tube.peak_compressive_stress(n, m);
                    here = here.max(sigma);
                    if sigma > worst.0 {
                        worst = (sigma, s.time, n, m, 0.0);
                        worst_tube = Some(tube);
                    }
                }
                stress_profile.push([x, here]);
            }
            if let Some(tube) = worst_tube {
                peak_stress = Some(worst.0);
                let what = format!(
                    "peak compressive stress {} (axial {:.0} N, bending {:.1} N·m) at {:.0} °C",
                    mpa(worst.0),
                    worst.2,
                    worst.3.abs(),
                    temp - 273.15
                );
                match mat {
                    Some(m) => {
                        match property(
                            m,
                            &["compressive_strength", "yield_strength", "tensile_strength"],
                            temp,
                            composite_tg(m, opts).as_ref(),
                        ) {
                            Ok((allow, label)) => {
                                note_util(worst.0 * fs / allow);
                                allow_min = Some(allow_min.map_or(allow, |a| a.min(allow)));
                                allowable = Some((allow, label.clone()));
                                checks.push(verdict_check(
                                    "airframe stress",
                                    allow,
                                    worst.0,
                                    fs,
                                    format!("{what} vs {label} {}", mpa(allow)),
                                    worst.1,
                                ));
                            }
                            Err(e) => checks.push(no_data(
                                "airframe stress",
                                format!("{what}; {e}"),
                                Some(worst.1),
                            )),
                        }
                        match property(
                            m,
                            &["youngs_modulus", "flexural_modulus"],
                            temp,
                            composite_tg(m, opts).as_ref(),
                        ) {
                            Ok((e_mod, label)) => {
                                let nu = property(m, &["poisson_ratio"], temp, None)
                                    .map_or(opts.default_poisson, |p| p.0);
                                // Thermal stress needs the part's temperatures
                                // and a recorded expansion coefficient.
                                let part_heat = heating
                                    .and_then(|h| h.parts.iter().find(|p| p.component == ci));
                                let alpha = opts
                                    .fea
                                    .then(|| property(m, &["thermal_expansion"], temp, None))
                                    .filter(|_| part_heat.is_some_and(|p| !p.stations.is_empty()));
                                if let Some(Err(e)) = &alpha {
                                    checks.push(no_data("FE thermal stress", e.clone(), None));
                                }
                                let picked = part_heat.and_then(|p| hottest_sample(&p.stations));
                                let at_node = |p: [f64; 3]| -> (f64, f64) {
                                    let (Some(ph), Some((k, _))) = (part_heat, picked) else {
                                        return (ROOM, 0.0);
                                    };
                                    along_x(&ph.stations, k, c.x + p[0])
                                };
                                let field = match (&alpha, picked) {
                                    (Some(Ok((a, _))), Some((_, (time, reference)))) => {
                                        Some(fea::ThermalField {
                                            time,
                                            reference,
                                            at: &at_node,
                                            alpha: *a,
                                        })
                                    }
                                    _ => None,
                                };
                                let fe = if !opts.fea {
                                    None
                                } else if c.kind == "bodytube" {
                                    Some(fea::tube(
                                        &tube,
                                        c.length,
                                        worst.2,
                                        worst.3,
                                        worst.1,
                                        e_mod,
                                        nu,
                                        allow_min,
                                        fs,
                                        field.as_ref(),
                                    ))
                                } else {
                                    fea_revolved(
                                        c,
                                        &tube,
                                        worst,
                                        e_mod,
                                        nu,
                                        allow_min,
                                        fs,
                                        field.as_ref(),
                                    )
                                };
                                if let Some((fe_checks, map)) = fe {
                                    fe_allowable = allow_min;
                                    checks.extend(fe_checks);
                                    fe_map =
                                        map.into_iter().map(|[x, a, s]| [c.x + x, a, s]).collect();
                                }
                                let cr = tube.buckling_stress(e_mod, nu);
                                note_util(worst.0 * fs / cr);
                                allow_min = Some(allow_min.map_or(cr, |a| a.min(cr)));
                                if allowable.as_ref().is_none_or(|a| cr < a.0) {
                                    allowable = Some((cr, "shell buckling stress".into()));
                                }
                                checks.push(verdict_check(
                                    "shell buckling",
                                    cr,
                                    worst.0,
                                    fs,
                                    format!(
                                        "{} vs buckling stress {} (SP-8007 knockdown, {label}, ν {nu})",
                                        mpa(worst.0),
                                        mpa(cr)
                                    ),
                                    worst.1,
                                ));
                            }
                            Err(e) => checks.push(no_data("shell buckling", e, Some(worst.1))),
                        }
                    }
                    None => checks.push(no_data(
                        "airframe stress",
                        format!("{what}; material has no strength data in the library"),
                        Some(worst.1),
                    )),
                }
            }
            if let Some(a) = allow_min {
                utilisation_profile = stress_profile
                    .iter()
                    .map(|p| {
                        [
                            p[0],
                            if a > 0.0 {
                                (p[1] * fs / a).min(99.99)
                            } else {
                                99.99
                            },
                        ]
                    })
                    .collect();
            }
        }

        if let Geometry::FinSet {
            count,
            shape,
            thickness,
            cross_section,
            fillet_radius,
            ..
        } = &c.geometry
        {
            let (_, y_c) = shape.centroid();
            let root = shape.root_chord();
            // Root bending.
            let worst = loads
                .samples
                .iter()
                .filter_map(|s| {
                    s.fins.iter().find(|f| f.component == ci).map(|f| {
                        (
                            6.0 * f.force_per_fin * y_c / (root * thickness * thickness),
                            s.time,
                            f.force_per_fin,
                        )
                    })
                })
                .max_by(|a, b| a.0.total_cmp(&b.0));
            // The glued root joint: the fin's root plus a fillet leg each
            // side, as one rectangle bending under the same moment.
            if let (Some((_, time, force)), Some(glue)) = (
                worst.filter(|_| root > 0.0 && *thickness > 0.0),
                opts.adhesive.as_deref().and_then(|id| lib.get(id)),
            ) {
                let w = thickness + 2.0 * fillet_radius.max(0.0);
                let sigma_j = 6.0 * force * y_c / (root * w * w);
                let tau_j = force / (root * w);
                let what = format!(
                    "root joint {:.1} mm wide ({:.1} mm fin{}): {} bending, {} shear ({force:.1} N per fin)",
                    w * 1000.0,
                    thickness * 1000.0,
                    if *fillet_radius > 0.0 {
                        format!(" + {:.1} mm fillets", fillet_radius * 1000.0)
                    } else {
                        String::new()
                    },
                    mpa(sigma_j),
                    mpa(tau_j)
                );
                // Chamis's fit describes how an epoxy matrix itself softens,
                // so it applies to the glue with its own Tg.
                let glue_tg = glue
                    .limit("glass_transition_wet")
                    .or_else(|| glue.limit("glass_transition"))
                    .map(|tg| (tg, format!("{} Tg {:.0} °C", glue.name, tg - 273.15)));
                let t_root = root_temperature(heating, ci);
                match property(
                    glue,
                    &["tensile_strength", "shear_strength"],
                    t_root,
                    glue_tg.as_ref(),
                ) {
                    Ok((allow, label)) => {
                        note_util(sigma_j * fs / allow);
                        checks.push(verdict_check(
                            "fin root joint",
                            allow,
                            sigma_j,
                            fs,
                            format!(
                                "{what} at the root's peak {:.0} °C vs {} {label} {}",
                                t_root - 273.15,
                                glue.name,
                                mpa(allow)
                            ),
                            time,
                        ));
                    }
                    Err(e) => checks.push(no_data(
                        "fin root joint",
                        format!("{what}; {e}"),
                        Some(time),
                    )),
                }
            }
            if let Some((sigma, time, force)) = worst.filter(|_| root > 0.0 && *thickness > 0.0) {
                peak_stress = Some(sigma);
                let what = format!(
                    "fin root bending stress {} ({force:.1} N per fin)",
                    mpa(sigma)
                );
                match mat.map(|m| {
                    property(
                        m,
                        bending_properties(m),
                        temp,
                        composite_tg(m, opts).as_ref(),
                    )
                }) {
                    Some(Ok((allow, label))) => {
                        note_util(sigma * fs / allow);
                        allowable = Some((allow, label.clone()));
                        checks.push(verdict_check(
                            "fin root bending",
                            allow,
                            sigma,
                            fs,
                            format!("{what} vs {label} {}", mpa(allow)),
                            time,
                        ));
                    }
                    Some(Err(e)) => checks.push(no_data(
                        "fin root bending",
                        format!("{what}; {e}"),
                        Some(time),
                    )),
                    None => checks.push(no_data(
                        "fin root bending",
                        format!("{what}; material has no strength data in the library"),
                        Some(time),
                    )),
                }
            }
            // Flutter.
            let in_library = mat.and_then(|m| m.property_at("shear_modulus", temp).ok());
            let mut g = in_library.map(|g| (g, "library".to_string())).or_else(|| {
                c.material
                    .as_ref()
                    .map(|m| m.shear_modulus)
                    .filter(|g| *g > 0.0)
                    .map(|g| (g, "design file".to_string()))
            });
            // A room-temperature shear modulus of a composite softens with its
            // resin; shear is the most matrix-dominated stiffness of all.
            if let (None, Some(m), Some((gv, src))) = (in_library, mat, g.as_mut()) {
                if let Some((tg, tg_src)) = composite_tg(m, opts).filter(|_| temp > ROOM) {
                    let f = safety::chamis_retention(tg, temp, tg, ROOM);
                    *gv *= f;
                    *src = format!(
                        "{src}, × {f:.2} for resin softening at {:.0} °C (Chamis fit, {tg_src})",
                        temp - 273.15
                    );
                }
            }
            let section = FinSection::from_name(cross_section);
            let planform = FinPlanform {
                root_chord: root,
                tip_chord: shape.equivalent_tip_chord(),
                semi_span: shape.height(),
                thickness: *thickness,
            };
            let attached: Vec<_> = loads
                .samples
                .iter()
                .filter(|s| s.fins.iter().any(|f| f.component == ci) && s.velocity > 1.0)
                .collect();
            match g {
                Some((g, ref source))
                    if root > 0.0 && *thickness > 0.0 && planform.semi_span > 0.0 =>
                {
                    let worst = attached
                        .iter()
                        .map(|s| {
                            let a = (GAMMA_AIR * R_AIR * s.air_temperature).sqrt();
                            let vf = flutter_speed(&planform, section, g, s.pressure, a);
                            (vf / s.velocity, vf, s.velocity, s.time)
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0));
                    if let Some((_, vf, v, time)) = worst {
                        note_util(if vf > 0.0 {
                            v * opts.flutter_ratio / vf
                        } else {
                            f64::MAX
                        });
                        let status: Status =
                            safety::flutter_verdict(vf, v, opts.flutter_ratio).into();
                        checks.push(Check {
                            name: "fin flutter".into(),
                            status,
                            detail: format!(
                                "flutter speed {vf:.0} m/s vs flight speed {v:.0} m/s (ratio {:.2}, needs {}); shear modulus {:.2} GPa from {source}, {} section; real wings have fluttered up to 31 % below this formula",
                                vf / v,
                                opts.flutter_ratio,
                                g / 1e9,
                                match section {
                                    FinSection::Plate => "flat plate",
                                    FinSection::Airfoil => "streamlined",
                                }
                            ),
                            time: Some(time),
                        });
                    }
                }
                _ => checks.push(no_data(
                    "fin flutter",
                    "no shear modulus for the fin material".into(),
                    None,
                )),
            }
            // Fins bending while the rocket pitches.
            let stiffness = mat
                .ok_or_else(|| "material has no stiffness data in the library".to_string())
                .and_then(|m| {
                    property(
                        m,
                        &["youngs_modulus", "flexural_modulus"],
                        temp,
                        composite_tg(m, opts).as_ref(),
                    )
                });
            let density = mat
                .and_then(|m| m.property_at("density", temp).ok())
                .or_else(|| {
                    c.material
                        .as_ref()
                        .filter(|d| d.kind == "bulk")
                        .map(|d| d.density)
                });
            // For an isotropic material G follows from E; it hardly matters
            // here, because the fin bends rather than twists.
            let shear = |e: f64| {
                g.as_ref()
                    .map_or(e / (2.0 * (1.0 + opts.default_poisson)), |g| g.0)
            };
            match (stiffness, density) {
                (Ok((e, _)), Some(rho))
                    if root > 0.0 && *thickness > 0.0 && planform.semi_span > 0.0 =>
                {
                    let sweep = match shape {
                        crate::design::FinShape::Trapezoid { sweep, .. } => *sweep,
                        _ => (root - planform.tip_chord) / 2.0,
                    };
                    let fin = body_freedom::Fin::solid(
                        root,
                        planform.tip_chord,
                        sweep,
                        planform.semi_span,
                        *thickness,
                        section,
                        e,
                        shear(e),
                        rho,
                    );
                    // The flutter speed goes with 1/√density and little
                    // else, so the worst moment is at the highest dynamic
                    // pressure or the highest speed.
                    let worst = [
                        attached.iter().max_by(|a, b| a.q.total_cmp(&b.q)),
                        attached
                            .iter()
                            .max_by(|a, b| a.velocity.total_cmp(&b.velocity)),
                    ]
                    .into_iter()
                    .flatten()
                    .map(|s| {
                        let body = body_freedom::Body {
                            mass: s.mass,
                            inertia: s.pitch_inertia,
                            fin_aft: c.x + 0.5 * root - s.cg,
                            fins: f64::from(*count),
                        };
                        let a = (GAMMA_AIR * R_AIR * s.air_temperature).sqrt();
                        let rho = s.pressure / (R_AIR * s.air_temperature);
                        // No crossing found: no flutter at any speed.
                        let vf = fin
                            .flutter_in_flight(&body, rho, a)
                            .map_or(f64::INFINITY, |f| f.0);
                        (vf, s)
                    })
                    .min_by(|a, b| (a.0 / a.1.velocity).total_cmp(&(b.0 / b.1.velocity)));
                    if let Some((vf, s)) = worst {
                        let v = s.velocity;
                        note_util(v * opts.flutter_ratio / vf);
                        let found = if vf.is_finite() {
                            format!(
                                "fins would flap with the rocket pitching at {vf:.0} m/s vs flight speed {v:.0} m/s (ratio {:.2}, needs {})",
                                vf / v,
                                opts.flutter_ratio
                            )
                        } else {
                            "no speed found at which the fins would flap with the rocket pitching"
                                .into()
                        };
                        checks.push(Check {
                            name: "fin and body flutter".into(),
                            status: safety::flutter_verdict(vf, v, opts.flutter_ratio).into(),
                            detail: format!(
                                "{found}; fin bending {:.0} Hz; two NACA flights did this 23–29 % above the calculated speed",
                                fin.bending_hz
                            ),
                            time: Some(s.time),
                        });
                    }
                }
                (Err(e), _) => checks.push(no_data("fin and body flutter", e, None)),
                _ => checks.push(no_data(
                    "fin and body flutter",
                    "no density for the fin material".into(),
                    None,
                )),
            }
        }
        if let Geometry::TubeFinSet {
            count,
            outer_radius,
            thickness,
            ..
        } = &c.geometry
        {
            let body = c.parent.and_then(|p| {
                let b = &design.components[p];
                b.geometry.radius_at(c.x - b.x, b.length)
            });
            // A gap thinner than the wall is taken as filled with glue.
            let braced = *count >= 3
                && body.is_some_and(|r| {
                    let touching = crate::design::touching_tube_radius(r, *count);
                    2.0 * (touching - outer_radius) <= *thickness
                });
            let factor = tube_fin_moment_factor(*count, braced);
            let worst = loads
                .samples
                .iter()
                .filter_map(|s| {
                    let f = s.fins.iter().find(|f| f.component == ci)?;
                    Some((
                        tube_fin_stress(
                            f.force_per_fin,
                            *outer_radius,
                            *thickness,
                            c.length,
                            factor,
                        ),
                        s.time,
                        f.force_per_fin,
                    ))
                })
                .filter(|w| w.0.is_finite())
                .max_by(|a, b| a.0.total_cmp(&b.0));
            // The heating model doesn't cover tube fins, so their walls are
            // taken as hot as air brought to rest: the most they can reach.
            let hottest = loads
                .samples
                .iter()
                .filter(|s| s.mach.is_finite())
                .map(|s| s.air_temperature * (1.0 + 0.2 * s.mach * s.mach))
                .fold(ROOM, f64::max);
            if let Some((sigma, time, force)) = worst {
                peak_stress = Some(sigma);
                let what = format!(
                    "tube wall bending stress {} ({force:.1} N per tube, {})",
                    mpa(sigma),
                    if braced {
                        "touching tubes glued to each other"
                    } else {
                        "each held only by its glue line to the body"
                    }
                );
                match mat.map(|m| {
                    property(
                        m,
                        bending_properties(m),
                        hottest,
                        composite_tg(m, opts).as_ref(),
                    )
                }) {
                    Some(Ok((allow, label))) => {
                        note_util(sigma * fs / allow);
                        allowable = Some((allow, label.clone()));
                        checks.push(verdict_check(
                            "tube fin wall bending",
                            allow,
                            sigma,
                            fs,
                            format!(
                                "{what} vs {label} {} at {:.0} °C, the hottest the air can make it",
                                mpa(allow),
                                hottest - 273.15
                            ),
                            time,
                        ));
                    }
                    Some(Err(e)) => checks.push(no_data(
                        "tube fin wall bending",
                        format!("{what}; {e}"),
                        Some(time),
                    )),
                    None => checks.push(no_data(
                        "tube fin wall bending",
                        format!("{what}; material has no strength data in the library"),
                        Some(time),
                    )),
                }
            }
        }
        if opts.fea {
            if let (
                Geometry::FinSet {
                    shape, thickness, ..
                },
                Some(m),
            ) = (&c.geometry, mat)
            {
                let tg = composite_tg(m, opts);
                let e = property(
                    m,
                    &["youngs_modulus", "flexural_modulus"],
                    temp,
                    tg.as_ref(),
                );
                let nu = property(m, &["poisson_ratio"], temp, None)
                    .map_or(opts.default_poisson, |p| p.0);
                // Same shear modulus as the closed-form flutter check: the
                // library's, else the design file's (with resin softening).
                let fin_g = m.property_at("shear_modulus", temp).ok().or_else(|| {
                    let g = c
                        .material
                        .as_ref()
                        .map(|d| d.shear_modulus)
                        .filter(|g| *g > 0.0)?;
                    Some(match tg.as_ref().filter(|_| temp > ROOM) {
                        Some((tg, _)) => g * safety::chamis_retention(*tg, temp, *tg, ROOM),
                        None => g,
                    })
                });
                let rho = m.property_at("density", temp).ok().or_else(|| {
                    c.material
                        .as_ref()
                        .filter(|d| d.kind == "bulk")
                        .map(|d| d.density)
                });
                let allow = property(m, bending_properties(m), temp, tg.as_ref()).ok();
                fe_allowable = allow.as_ref().map(|a| a.0);
                let root = shape.root_chord();
                let tip = shape.equivalent_tip_chord();
                let sweep = match shape {
                    crate::design::FinShape::Trapezoid { sweep, .. } => *sweep,
                    _ => (root - tip) / 2.0,
                };
                let samples: Vec<(f64, f64, f64, f64, f64)> = loads
                    .samples
                    .iter()
                    .filter_map(|s| {
                        s.fins.iter().find(|f| f.component == ci).map(|f| {
                            (
                                s.time,
                                s.velocity,
                                s.pressure,
                                s.air_temperature,
                                f.force_per_fin,
                            )
                        })
                    })
                    .collect();
                match (e, rho) {
                    (Ok((e, _)), Some(rho)) if root > 0.0 && *thickness > 0.0 => {
                        let fin = crate::flutter::Fin {
                            root_chord: root,
                            tip_chord: tip,
                            sweep,
                            span: shape.height(),
                            thickness: *thickness,
                            youngs_modulus: e,
                            poisson: nu,
                            density: rho,
                            shear_modulus: fin_g,
                        };
                        let part_heat = heating
                            .and_then(|h| h.parts.iter().find(|p| p.component == ci))
                            .filter(|p| !p.stations.is_empty());
                        let alpha =
                            part_heat.map(|_| property(m, &["thermal_expansion"], temp, None));
                        if let Some(Err(e)) = &alpha {
                            checks.push(no_data("FE thermal stress", e.clone(), None));
                        }
                        let picked = part_heat.and_then(|p| hottest_sample(&p.stations));
                        let (span, cx, cl) = (fin.span, c.x, c.length);
                        let at_node = |p: [f64; 3]| -> (f64, f64) {
                            let (Some(ph), Some((k, _))) = (part_heat, picked) else {
                                return (ROOM, 0.0);
                            };
                            // Stations are placed by (x − part x) / length and
                            // span fraction, as in the viewer.
                            on_fin(
                                &ph.stations,
                                k,
                                cx,
                                cl,
                                p[0] / cl.max(1e-9),
                                p[1] / span.max(1e-9),
                            )
                        };
                        let field = match (&alpha, picked) {
                            (Some(Ok((a, _))), Some((_, (time, reference)))) => {
                                Some(fea::ThermalField {
                                    time,
                                    reference,
                                    at: &at_node,
                                    alpha: *a,
                                })
                            }
                            _ => None,
                        };
                        let (fe_checks, map) = fea::fin(
                            &fin,
                            &samples,
                            allow,
                            fs,
                            opts.flutter_ratio,
                            field.as_ref(),
                        );
                        checks.extend(fe_checks);
                        fe_map = map;
                    }
                    (Err(err), _) => checks.push(no_data("FE fin", err, None)),
                    _ => checks.push(no_data(
                        "FE fin",
                        "no density for the fin material".into(),
                        None,
                    )),
                }
            }
        }
        if !checks.is_empty() {
            parts.push(PartStrength {
                component: ci,
                checks,
                peak_stress,
                utilisation,
                stress_profile,
                utilisation_profile,
                fe_map,
                fe_allowable,
                allowable,
            });
        }
    }
    parts.extend(coupler_checks(design, loads, heating, lib, aliases, opts));
    parts.extend(mount::mount_checks(
        design,
        loads,
        heating,
        lib,
        aliases,
        opts,
        opts.motor_config.as_deref(),
    ));
    StrengthResult { envelope, parts }
}

/// Largest wall bending moment in a tube fin over (force × mean radius), for
/// a force spread evenly round the tube and acting in the worst direction.
///
/// A tube held only along its glue line to the body is a ring held at one
/// point. A force along the radius through that point bends the wall there by
/// 1.5·F·R/2π (Roark's ring under its own weight on a point support), one
/// across it by F·R/2, half the moment about the joint in each side; a force
/// in any direction gives at most the root sum of squares. Tubes that touch
/// are glued to their neighbours too and brace each other: those factors come
/// from a frame model of the whole set, `validation/hand_calcs/tube_fins.py`.
pub fn tube_fin_moment_factor(count: u32, braced: bool) -> f64 {
    match (braced, count) {
        (true, 3) => 0.338,
        (true, 4) => 0.242,
        (true, 5) => 0.190,
        (true, 6) => 0.180,
        (true, 7..) => 0.178,
        _ => (1.5 / (2.0 * std::f64::consts::PI)).hypot(0.5),
    }
}

/// Bending stress in a tube fin's wall, Pa, for a side force `force`.
pub fn tube_fin_stress(
    force: f64,
    outer_radius: f64,
    thickness: f64,
    length: f64,
    factor: f64,
) -> f64 {
    let r = outer_radius - thickness / 2.0;
    6.0 * factor * force * r / (length * thickness * thickness)
}

/// The history sample with the strongest temperature differences over a
/// part's stations (largest through-wall difference plus largest spread of
/// station temperatures): its index, time and the first sample's surface
/// temperature as the stress-free reference. Histories of one part share
/// their sample times.
fn hottest_sample(stations: &[crate::heating::StationResult]) -> Option<(usize, (f64, f64))> {
    let n = stations.iter().map(|s| s.history.len()).min()?;
    if n == 0 {
        return None;
    }
    let reference = stations[0].history[0][1];
    (0..n)
        .map(|k| {
            let (mut lo, mut hi, mut dw) = (f64::MAX, f64::MIN, 0.0f64);
            for s in stations {
                let [_, ts, ti] = s.history[k];
                lo = lo.min(ti);
                hi = hi.max(ts);
                dw = dw.max((ts - ti).abs());
            }
            (k, hi - lo + dw)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(k, _)| (k, (stations[0].history[k][0], reference)))
}

/// Mid-surface temperature and outward gradient at absolute `x` for a part
/// heated from outside with an insulated inner face (profile roughly
/// parabolic from the inner face: mean = inner + (surface − inner) / 3,
/// best-fit gradient (surface − inner) / wall), linear between stations.
fn along_x(stations: &[crate::heating::StationResult], k: usize, x: f64) -> (f64, f64) {
    let at = |s: &crate::heating::StationResult| {
        let [_, ts, ti] = s.history[k];
        (ti + (ts - ti) / 3.0, (ts - ti) / s.wall_thickness.max(1e-6))
    };
    let mut v: Vec<&crate::heating::StationResult> = stations.iter().collect();
    v.sort_by(|a, b| a.x.total_cmp(&b.x));
    if x <= v[0].x {
        return at(v[0]);
    }
    for w in v.windows(2) {
        if x <= w[1].x {
            let f = (x - w[0].x) / (w[1].x - w[0].x).max(1e-12);
            let (a, b) = (at(w[0]), at(w[1]));
            return (a.0 + f * (b.0 - a.0), a.1 + f * (b.1 - a.1));
        }
    }
    at(v[v.len() - 1])
}

/// Mid-surface temperature on a fin heated equally on both faces (no net
/// gradient; profile roughly parabolic from the mid-plane: mean = mid +
/// 2/3 (surface − mid)), by inverse-distance weighting of its stations in
/// (chord, span) fractions.
fn on_fin(
    stations: &[crate::heating::StationResult],
    k: usize,
    part_x: f64,
    part_len: f64,
    chord: f64,
    span: f64,
) -> (f64, f64) {
    let (mut w, mut v) = (0.0, 0.0);
    for s in stations {
        let [_, ts, ti] = s.history[k];
        let t = ti + 2.0 / 3.0 * (ts - ti);
        let sc = (s.x - part_x) / part_len.max(1e-9);
        let d2 = (sc - chord).powi(2) + (s.span_fraction - span).powi(2);
        if d2 < 1e-9 {
            return (t, 0.0);
        }
        let q = 1.0 / (d2 * d2);
        w += q;
        v += q * t;
    }
    (v / w, 0.0)
}

/// FE model of a nose cone or transition (`--fea`), under the worst load
/// found for it by the closed-form check. Tail cones are not modelled.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn fea_revolved(
    c: &crate::design::Component,
    tube: &Tube,
    worst: (f64, f64, f64, f64, f64),
    e: f64,
    nu: f64,
    allow: Option<f64>,
    fs: f64,
    thermal: Option<&fea::ThermalField>,
) -> Option<(Vec<Check>, Vec<[f64; 3]>)> {
    let (_, time, n, m, _) = worst;
    let t = tube.wall;
    let l = c.length;
    // Solid or thick-walled parts (balsa noses) are not shells.
    if t > 0.2 * tube.outer_diameter / 2.0 {
        return None;
    }
    match &c.geometry {
        Geometry::NoseCone {
            shape,
            shape_parameter,
            aft_radius,
            flipped: false,
            ..
        } => {
            // Mid-surface radius; the tip (first 5 %) is left out.
            let r = |x: f64| {
                (crate::shapes::radius(shape, x, *aft_radius, l, *shape_parameter) - t / 2.0)
                    .max(t / 2.0)
            };
            Some(fea::revolved(
                "nose",
                &r,
                0.05 * l,
                l,
                fea::Loading::Surface,
                t,
                n,
                m,
                time,
                e,
                nu,
                allow,
                fs,
                thermal,
            ))
        }
        Geometry::Transition {
            shape,
            fore_radius,
            aft_radius,
            ..
        } => {
            let r = |x: f64| {
                (crate::shapes::transition_radius(shape, x, *fore_radius, *aft_radius, l, 1.0)
                    - t / 2.0)
                    .max(t / 2.0)
            };
            Some(fea::revolved(
                "transition",
                &r,
                0.0,
                l,
                fea::Loading::FrontEnd,
                t,
                n,
                m,
                time,
                e,
                nu,
                allow,
                fs,
                thermal,
            ))
        }
        _ => None,
    }
}

/// Couplers that bridge a joint between two body tubes. At the joint the
/// tube ends butt together and carry the compression, but nothing but the
/// coupler carries the bending: its tension side is checked against the
/// worst bending moment at the joint plane over the flight.
fn coupler_checks(
    design: &Design,
    loads: &LoadResult,
    heating: Option<&HeatingResult>,
    lib: &Library,
    aliases: &Aliases,
    opts: &StrengthOptions,
) -> Vec<PartStrength> {
    let fs = opts.factor_of_safety;
    let mut out = Vec::new();
    for (ci, c) in design.components.iter().enumerate() {
        let Geometry::Tube {
            outer_radius,
            thickness,
        } = c.geometry
        else {
            continue;
        };
        if c.kind != "tubecoupler" || outer_radius <= 0.0 || thickness <= 0.0 {
            continue;
        }
        let Some(parent) = c.parent.map(|p| &design.components[p]) else {
            continue;
        };
        let eps = 1e-4;
        let joints: Vec<f64> = [parent.x, parent.x + parent.length]
            .into_iter()
            .filter(|x| *x > c.x + eps && *x < c.x + c.length - eps)
            .collect();
        let tube = Tube {
            outer_diameter: 2.0 * outer_radius,
            wall: thickness.min(outer_radius),
        };
        let mut worst: Option<(f64, f64, f64, f64)> = None; // stress, time, M, x
        for &x in &joints {
            let k = loads.station(x);
            for smp in &loads.samples {
                let m = smp.moment[k].abs();
                let sigma = m * outer_radius / tube.second_moment();
                if worst.is_none_or(|w| sigma > w.0) {
                    worst = Some((sigma, smp.time, m, x));
                }
            }
        }
        let Some((sigma, time, m, x)) = worst else {
            continue;
        };
        let temp = part_temperature(heating, ci);
        let what = format!(
            "{} N·m bending at the joint {:.0} mm from the nose tip: {} on the coupler's tension side",
            format_args!("{m:.1}"),
            x * 1000.0,
            mpa(sigma)
        );
        let mut utilisation = None;
        let check = match library_material(design, ci, heating, lib, aliases) {
            Some(mat) => match property(
                mat,
                bending_properties(mat),
                temp,
                composite_tg(mat, opts).as_ref(),
            ) {
                Ok((allow, label)) => {
                    utilisation = Some((sigma * fs / allow).min(99.99));
                    verdict_check(
                        "coupler at joint",
                        allow,
                        sigma,
                        fs,
                        format!("{what} vs {label} {}", mpa(allow)),
                        time,
                    )
                }
                Err(e) => no_data("coupler at joint", format!("{what}; {e}"), Some(time)),
            },
            None => no_data(
                "coupler at joint",
                format!("{what}; material has no strength data in the library"),
                Some(time),
            ),
        };
        out.push(PartStrength {
            component: ci,
            checks: vec![check],
            peak_stress: Some(sigma),
            utilisation,
            stress_profile: vec![[x, sigma]],
            utilisation_profile: Vec::new(),
            fe_map: Vec::new(),
            fe_allowable: None,
            allowable: None,
        });
    }
    out
}
