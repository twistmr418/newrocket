//! Per-part safety report: combines analysis results with material limits
//! into Pass / Marginal / Fail / No data verdicts, each with its reason.

use crate::design::{Design, Geometry};
use crate::heating::HeatingResult;
use crate::materials::{Aliases, Library, Material};
use crate::safety::{self, Verdict};
use crate::strength::StrengthResult;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pass,
    /// Passes only without the required margin.
    Marginal,
    Fail,
    /// The check could not be made (missing material data).
    NoData,
}

impl From<Verdict> for Status {
    fn from(v: Verdict) -> Self {
        match v {
            Verdict::Pass => Status::Pass,
            Verdict::Marginal => Status::Marginal,
            Verdict::Fail => Status::Fail,
        }
    }
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Pass => "PASS",
            Status::Marginal => "MARGINAL",
            Status::Fail => "FAIL",
            Status::NoData => "NO DATA",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: String,
    pub status: Status,
    /// Plain-language explanation with the numbers.
    pub detail: String,
    /// Flight time of the governing moment, s.
    pub time: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PartReport {
    pub component: usize,
    pub name: String,
    pub kind: String,
    pub stage: usize,
    pub x: f64,
    pub length: f64,
    pub material: Option<String>,
    pub library_id: Option<String>,
    pub peak_surface_temperature: Option<f64>,
    pub peak_surface_time: Option<f64>,
    pub peak_inner_temperature: Option<f64>,
    /// Peak structural stress, Pa.
    pub peak_stress: Option<f64>,
    /// Highest structural utilisation (applied · FS / allowable); above 1 fails the margin.
    pub utilisation: Option<f64>,
    pub checks: Vec<Check>,
    pub status: Status,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub design: String,
    pub simulation: String,
    pub max_mach: f64,
    pub assumptions: Vec<String>,
    pub warnings: Vec<String>,
    pub parts: Vec<PartReport>,
    pub status: Status,
}

/// The verdict over several checks or parts: the worst that was found, but
/// never PASS while a check is missing. PASS means that every check was made
/// and passed. `Fail`, then `Marginal`, then `NoData`, then `Pass`.
pub fn worst(statuses: impl IntoIterator<Item = Status>) -> Status {
    let rank = |s: &Status| match s {
        Status::Pass => 0,
        Status::NoData => 1,
        Status::Marginal => 2,
        Status::Fail => 3,
    };
    statuses
        .into_iter()
        .max_by_key(rank)
        .unwrap_or(Status::NoData)
}

impl Report {
    /// Add checks made elsewhere (such as recovery loads) to a part, adding
    /// the part when it is not yet listed (internal parts such as bulkheads
    /// and shock cords), and update its verdict and the overall verdict.
    pub fn add_checks(
        &mut self,
        design: &Design,
        component: usize,
        library_id: Option<&str>,
        checks: &[Check],
    ) {
        if !self.parts.iter().any(|p| p.component == component) {
            let c = &design.components[component];
            self.parts.push(PartReport {
                component,
                name: c.name.clone(),
                kind: c.kind.clone(),
                stage: c.stage,
                x: c.x,
                length: c.length,
                material: c.material.as_ref().map(|m| m.name.clone()),
                library_id: library_id.map(str::to_string),
                peak_surface_temperature: None,
                peak_surface_time: None,
                peak_inner_temperature: None,
                peak_stress: None,
                utilisation: None,
                checks: Vec::new(),
                status: Status::NoData,
            });
        }
        if let Some(p) = self.parts.iter_mut().find(|p| p.component == component) {
            p.checks.extend(checks.iter().cloned());
            p.status = worst(p.checks.iter().map(|c| c.status));
        }
        self.status = worst(self.parts.iter().map(|p| p.status));
    }
}

/// Options that affect verdicts.
#[derive(Debug, Clone)]
pub struct ReportOptions {
    /// Margin below Tg for resins, plastics and composites, K.
    pub tg_margin: f64,
    /// Library id of the adhesive used for fin and joint bonds, if known.
    pub adhesive: Option<String>,
    /// Library id of the resin in composite laminates, if known: its Tg
    /// limits composites that have no limit of their own.
    pub resin: Option<String>,
}

impl Default for ReportOptions {
    fn default() -> Self {
        Self {
            tg_margin: safety::TG_MARGIN_K,
            adhesive: None,
            resin: None,
        }
    }
}

const LIMITS: [&str; 5] = [
    "glass_transition",
    "glass_transition_wet",
    "max_service",
    "heat_deflection",
    "melting",
];

fn c(k: f64) -> String {
    format!("{:.0} °C", k - 273.15)
}

/// Temperature check of a material at a peak temperature.
fn temperature_check(what: &str, m: &Material, peak: f64, time: f64, tg_margin: f64) -> Check {
    let tg = m
        .limit("glass_transition_wet")
        .map(|v| (v, "wet Tg"))
        .or_else(|| m.limit("glass_transition").map(|v| (v, "Tg")));
    if let Some((tg, label)) = tg {
        let status: Status = safety::tg_verdict(peak, tg, tg_margin).into();
        return Check {
            name: format!("{what} temperature"),
            status,
            detail: format!(
                "peak {} vs {label} {} of {} (needs {tg_margin:.0} K margin)",
                c(peak),
                c(tg),
                m.name
            ),
            time: Some(time),
        };
    }
    for (key, label) in [
        ("max_service", "max service temperature"),
        ("heat_deflection", "heat deflection temperature"),
        ("melting", "melting point"),
    ] {
        if let Some(limit) = m.limit(key) {
            let status = if peak < limit {
                Status::Pass
            } else {
                Status::Fail
            };
            return Check {
                name: format!("{what} temperature"),
                status,
                detail: format!("peak {} vs {label} {} of {}", c(peak), c(limit), m.name),
                time: Some(time),
            };
        }
    }
    // Wood, paper and bare laminates have no limit of their own. Where their
    // strength was measured at this temperature, the strength checks already
    // allow for the heat.
    let strength = [
        "tensile_strength",
        "flexural_strength",
        "yield_strength",
        "compressive_strength",
    ];
    if strength.iter().any(|p| m.property_at(p, peak).is_ok()) {
        return Check {
            name: format!("{what} temperature"),
            status: Status::Pass,
            detail: format!(
                "peak {}, within the range where the strength of {} is known",
                c(peak),
                m.name
            ),
            time: Some(time),
        };
    }
    Check {
        name: format!("{what} temperature"),
        status: Status::NoData,
        detail: format!(
            "peak {}; no temperature limit recorded for {}",
            c(peak),
            m.name
        ),
        time: Some(time),
    }
}

/// Build the report from heating results.
#[allow(clippy::too_many_arguments)]
pub fn build(
    design: &Design,
    sim: usize,
    heating: &HeatingResult,
    lib: &Library,
    aliases: &Aliases,
    opts: &ReportOptions,
    strength: Option<&StrengthResult>,
    assumptions: Vec<String>,
    mut warnings: Vec<String>,
) -> Report {
    let mut parts = Vec::new();
    for ph in &heating.parts {
        let comp = &design.components[ph.component];
        let mut checks = Vec::new();
        let lib_mat = ph
            .material
            .as_ref()
            .and_then(|m| m.library_id.as_deref())
            .and_then(|id| lib.get(id));
        let peak = ph.peak_surface();
        if let Some(reason) = &ph.skipped {
            checks.push(Check {
                name: "heating".into(),
                status: Status::NoData,
                detail: reason.clone(),
                time: None,
            });
        } else if let (Some(m), Some((t, at))) = (lib_mat, peak) {
            let resin = opts.resin.as_deref().and_then(|id| lib.get(id));
            let no_limit = LIMITS.iter().all(|k| m.limit(k).is_none());
            match resin {
                Some(r) if m.category == "composite" && no_limit => {
                    let mut chk = temperature_check("laminate resin", r, t, at, opts.tg_margin);
                    chk.detail = format!("{} (resin of {})", chk.detail, m.name);
                    checks.push(chk);
                }
                _ => checks.push(temperature_check("surface", m, t, at, opts.tg_margin)),
            }
        }
        // Fin bonds: the root region heats the fillet and the glue line.
        if let Geometry::FinSet {
            fillet_radius,
            fillet_material,
            ..
        } = &comp.geometry
        {
            let root = ph
                .stations
                .iter()
                .filter(|s| s.span_fraction <= 0.11)
                .map(|s| (s.peak_surface_temperature, s.peak_surface_time))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            // The glue line along the buried root edge runs at about the fin's
            // mid-plane temperature near the root.
            let root_inner = ph
                .stations
                .iter()
                .filter(|s| s.span_fraction <= 0.11)
                .map(|s| (s.peak_inner_temperature, s.peak_inner_time))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((t, at)) = root {
                if *fillet_radius > 0.0 {
                    let fm = fillet_material
                        .as_ref()
                        .and_then(|m| aliases.resolve(&m.name))
                        .and_then(|id| lib.get(id));
                    match fm {
                        Some(m) => {
                            checks.push(temperature_check("fillet", m, t, at, opts.tg_margin))
                        }
                        None => checks.push(Check {
                            name: "fillet temperature".into(),
                            status: Status::NoData,
                            detail: format!(
                                "fin root reaches {}; fillet material not in library",
                                c(t)
                            ),
                            time: Some(at),
                        }),
                    }
                }
                if let (Some(m), Some((ti, ati))) = (
                    opts.adhesive.as_deref().and_then(|id| lib.get(id)),
                    root_inner,
                ) {
                    checks.push(temperature_check(
                        "fin root bond",
                        m,
                        ti,
                        ati,
                        opts.tg_margin,
                    ));
                }
            }
        }
        let ps = strength.and_then(|st| st.parts.iter().find(|p| p.component == ph.component));
        if let Some(ps) = ps {
            checks.extend(ps.checks.iter().cloned());
        }
        let status = worst(checks.iter().map(|c| c.status));
        let inner = ph.peak_inner();
        parts.push(PartReport {
            component: ph.component,
            name: ph.name.clone(),
            kind: ph.kind.clone(),
            stage: comp.stage,
            x: comp.x,
            length: comp.length,
            material: comp.material.as_ref().map(|m| m.name.clone()),
            library_id: ph.material.as_ref().and_then(|m| m.library_id.clone()),
            peak_surface_temperature: peak.map(|p| p.0),
            peak_surface_time: peak.map(|p| p.1),
            peak_inner_temperature: inner.map(|p| p.0),
            peak_stress: ps.and_then(|p| p.peak_stress),
            utilisation: ps.and_then(|p| p.utilisation),
            checks,
            status,
        });
    }
    // Internal parts that are not heated (couplers) but have strength checks.
    if let Some(st) = strength {
        for ps in &st.parts {
            if parts
                .iter()
                .any(|p: &PartReport| p.component == ps.component)
            {
                continue;
            }
            let comp = &design.components[ps.component];
            let status = worst(ps.checks.iter().map(|c| c.status));
            parts.push(PartReport {
                component: ps.component,
                name: comp.name.clone(),
                kind: comp.kind.clone(),
                stage: comp.stage,
                x: comp.x,
                length: comp.length,
                material: comp.material.as_ref().map(|m| m.name.clone()),
                library_id: aliases
                    .resolve_part(&comp.name, comp.material.as_ref().map(|m| m.name.as_str()))
                    .map(|s| s.to_string()),
                peak_surface_temperature: None,
                peak_surface_time: None,
                peak_inner_temperature: None,
                peak_stress: ps.peak_stress,
                utilisation: ps.utilisation,
                checks: ps.checks.clone(),
                status,
            });
        }
        parts.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
    }
    let status = worst(parts.iter().map(|p| p.status));
    Report {
        design: design.name.clone(),
        simulation: design.simulations[sim].name.clone(),
        max_mach: heating.max_mach,
        assumptions,
        warnings: {
            warnings.extend(heating.warnings.iter().cloned());
            warnings
        },
        parts,
        status,
    }
}
