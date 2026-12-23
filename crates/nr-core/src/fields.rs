//! What the check worked out at every moment of the flight, for the app's
//! thermal and structural views: temperature through each wall and heat flux
//! at every heated station, axial and bending stress along the airframe, fin
//! root stress, and how far the airframe and fins bend. The numbers are the
//! ones the checks use, sampled in time; nothing here feeds back into a
//! verdict.

use crate::design::{Component, Design, FinShape, Geometry};
use crate::heating::{HeatingResult, PartHeating, StationKind, StationResult};
use crate::loads::LoadResult;
use crate::materials::{Aliases, Library};
use crate::strength::{self, StrengthOptions, StrengthResult};
use crate::structures::Tube;
use serde_json::{json, Value};

/// Most moments kept of each history.
const MOMENTS: usize = 160;
/// Points along each body tube, and along the airframe for its bending.
const ALONG: usize = 24;
const BENT: usize = 80;
/// Points out along a fin.
const OUT: usize = 11;
const ROOM: f64 = 293.15;

/// To the nearest 1/`per`.
fn round(v: f64, per: f64) -> Value {
    if v.is_finite() {
        json!((v * per).round() / per)
    } else {
        Value::Null
    }
}

/// To `digits` significant figures.
fn sig(v: f64, digits: i32) -> f64 {
    if v == 0.0 || !v.is_finite() {
        return 0.0;
    }
    let k = 10f64.powi(digits - 1 - v.abs().log10().floor() as i32);
    (v * k).round() / k
}

/// Up to `most` indices of `times`, most of them before `end` (the climb,
/// where things change fast), always with the first, the last and `keep`.
fn pick(times: &[f64], end: f64, most: usize, keep: &[usize]) -> Vec<usize> {
    let n = times.len();
    if n <= most {
        return (0..n).collect();
    }
    let climb = times.partition_point(|t| *t <= end);
    let mut out: Vec<usize> = Vec::new();
    let mut spread = |from: usize, to: usize, count: usize| {
        if to <= from || count == 0 {
            return;
        }
        let count = count.min(to - from);
        for i in 0..count {
            out.push(from + i * (to - from) / count);
        }
    };
    let late = most / 4;
    spread(0, climb, most - late);
    spread(climb, n, late);
    out.extend(keep.iter().copied().filter(|i| *i < n));
    out.push(n - 1);
    out.sort_unstable();
    out.dedup();
    out
}

/// Every field the app can show. `strength` is `None` when the flight had no
/// data to work out loads from.
pub fn fields(
    design: &Design,
    sim: usize,
    heating: &HeatingResult,
    strength: Option<(&LoadResult, &StrengthResult)>,
    lib: &Library,
    aliases: &Aliases,
    opts: &StrengthOptions,
) -> Value {
    let apogee = design
        .simulations
        .get(sim)
        .and_then(|s| s.branches.first())
        .and_then(|b| b.events.iter().find(|e| e.kind == "apogee"))
        .map_or(f64::INFINITY, |e| e.time);
    json!({
        "thermal": heating.parts.iter().filter_map(|p| thermal(&design.components[p.component], p, apogee)).collect::<Vec<_>>(),
        "structural": strength.map(|(l, s)| structural(design, heating, l, s, lib, aliases, opts)),
    })
}

fn thermal(c: &Component, p: &PartHeating, apogee: f64) -> Option<Value> {
    let times: Vec<f64> = p.stations.first()?.history.iter().map(|h| h[0]).collect();
    // Keep the moments of the highest stored temperature and flux at each
    // station, so the peaks on screen are the peaks of the solution.
    let mut keep = Vec::new();
    for s in &p.stations {
        let top = |v: &mut dyn Iterator<Item = f64>| {
            v.enumerate()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|m| m.0)
        };
        keep.extend(top(&mut s.history.iter().map(|h| h[1])));
        keep.extend(top(&mut s.flux.iter().copied()));
    }
    let at = pick(&times, apogee * 1.05, MOMENTS, &keep);
    let of = |v: &[f64], per: f64| -> Vec<Value> {
        at.iter()
            .map(|&i| v.get(i).map_or(Value::Null, |v| round(*v, per)))
            .collect()
    };
    let station = |s: &StationResult| {
        let face = |k: usize| s.history.iter().map(|h| h[k]).collect::<Vec<f64>>();
        json!({
            "x": s.x,
            // Along the part from its front end, as a share of its length.
            "chord": if c.length > 0.0 { (s.x - c.x) / c.length } else { 0.0 },
            "span": s.span_fraction,
            "edge": matches!(s.kind, StationKind::Stagnation { .. }),
            "label": s.label,
            "wall": s.wall_thickness,
            "outer": of(&face(1), 100.0),
            "mid": of(&s.mid, 100.0),
            "inner": of(&face(2), 100.0),
            "flux": of(&s.flux, 1.0),
            "around": s.around.iter().map(|a| json!({
                "azimuth": a.azimuth,
                "outer": of(&a.surface, 100.0),
                "mid": of(&a.mid, 100.0),
                "inner": of(&a.inner, 100.0),
                "flux": of(&a.flux, 1.0),
            })).collect::<Vec<_>>(),
        })
    };
    Some(json!({
        "component": p.component,
        "time": at.iter().map(|&i| round(times[i], 1e4)).collect::<Vec<_>>(),
        "stations": p.stations.iter().filter(|s| s.history.len() == times.len()).map(station).collect::<Vec<_>>(),
    }))
}

/// Mean temperature through the wall at time `t` and position `x`, never
/// below room temperature (as the checks take strength), K.
fn wall_temperature(p: Option<&PartHeating>, x: f64, t: f64) -> f64 {
    let Some(p) = p else { return ROOM };
    let of = |s: &StationResult| -> Option<f64> {
        let i = s.history.partition_point(|h| h[0] <= t);
        let mean = |i: usize| {
            let h = s.history.get(i)?;
            Some((h[1] + s.mid.get(i)? + h[2]) / 3.0)
        };
        match (i.checked_sub(1).and_then(mean), mean(i)) {
            (Some(a), Some(b)) => {
                let (t0, t1) = (s.history[i - 1][0], s.history[i][0]);
                Some(a + (b - a) * ((t - t0) / (t1 - t0)).clamp(0.0, 1.0))
            }
            (a, b) => a.or(b),
        }
    };
    let mut pts: Vec<(f64, f64)> = p
        .stations
        .iter()
        .filter(|s| matches!(s.kind, StationKind::Surface { .. }))
        .filter_map(|s| Some((s.x, of(s)?)))
        .collect();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let v = match pts.iter().position(|p| p.0 >= x) {
        Some(0) => pts[0].1,
        Some(i) => {
            let (a, b) = (pts[i - 1], pts[i]);
            a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0).max(1e-12)
        }
        None => pts.last().map_or(ROOM, |p| p.1),
    };
    v.max(ROOM)
}

#[allow(clippy::too_many_arguments)]
fn structural(
    design: &Design,
    heating: &HeatingResult,
    loads: &LoadResult,
    result: &StrengthResult,
    lib: &Library,
    aliases: &Aliases,
    opts: &StrengthOptions,
) -> Value {
    let all: Vec<f64> = loads.samples.iter().map(|s| s.time).collect();
    // Every part's worst moment is kept, so the highest stress on screen is
    // the one in the report.
    let worst = |f: &dyn Fn(&crate::loads::LoadSample) -> f64| {
        loads
            .samples
            .iter()
            .enumerate()
            .map(|(i, s)| (i, f(s)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|m| m.0)
    };
    let mut keep: Vec<usize> = worst(&|s| s.q).into_iter().collect();
    let bodies = bodies(design, loads);
    for b in &bodies {
        for k in &b.at {
            let i = loads.station(b.x[*k]);
            let tube = b.tube[*k];
            keep.extend(worst(&|s| {
                tube.peak_compressive_stress(s.axial[i].max(0.0), s.moment[i])
            }));
        }
    }
    for ci in 0..design.components.len() {
        keep.extend(worst(&|s| {
            s.fins
                .iter()
                .find(|f| f.component == ci)
                .map_or(0.0, |f| f.force_per_fin)
        }));
    }
    let at = pick(&all, f64::INFINITY, MOMENTS, &keep);
    let allowable = |ci: usize| {
        result
            .parts
            .iter()
            .find(|p| p.component == ci)
            .and_then(|p| p.allowable.clone())
    };
    let tubes: Vec<Value> = bodies
        .iter()
        .map(|b| {
            let row = |f: &dyn Fn(&Tube, f64, f64) -> f64| -> Vec<Vec<f64>> {
                at.iter()
                    .map(|&i| {
                        let s = &loads.samples[i];
                        b.at.iter()
                            .map(|&k| {
                                let j = loads.station(b.x[k]);
                                let v = f(&b.tube[k], s.axial[j], s.moment[j]);
                                // Under a thousandth of a pascal is only rounding.
                                if v.abs() < 1e-3 {
                                    0.0
                                } else {
                                    sig(v, 5)
                                }
                            })
                            .collect()
                    })
                    .collect()
            };
            json!({
                "component": b.component,
                "x": b.at.iter().map(|&k| b.x[k]).collect::<Vec<_>>(),
                "radius": b.at.iter().map(|&k| b.tube[k].outer_diameter / 2.0).collect::<Vec<_>>(),
                "wall": b.at.iter().map(|&k| b.tube[k].wall).collect::<Vec<_>>(),
                // Positive in compression.
                "axial": row(&|t, n, _| n / t.area()),
                // At the outer face on the leeward side; the windward side
                // has the opposite sign.
                "bending": row(&|t, _, m| m * 0.5 * t.outer_diameter / t.second_moment()),
                "allowable": allowable(b.component).map(|a| a.0),
                "allowable_label": allowable(b.component).map(|a| a.1),
            })
        })
        .collect();
    let modulus = |ci: usize| {
        let mat = strength::library_material(design, ci, Some(heating), lib, aliases);
        move |t: f64| -> Result<f64, String> {
            let m = mat.ok_or("no stiffness recorded for its material")?;
            strength::property(
                m,
                &["youngs_modulus", "flexural_modulus"],
                t,
                strength::composite_tg(m, opts).as_ref(),
            )
            .map(|p| p.0)
        }
    };
    let part_heat = |ci: usize| heating.parts.iter().find(|p| p.component == ci);
    let fins: Vec<Value> = design
        .components
        .iter()
        .enumerate()
        .filter_map(|(ci, c)| {
            let Geometry::FinSet {
                shape, thickness, ..
            } = &c.geometry
            else {
                return None;
            };
            let (root, span) = (shape.root_chord(), shape.height());
            if root <= 0.0 || span <= 0.0 || *thickness <= 0.0 {
                return None;
            }
            let (_, y_c) = shape.centroid();
            let force = |i: usize| {
                loads.samples[i]
                    .fins
                    .iter()
                    .find(|f| f.component == ci)
                    .map(|f| f.force_per_fin)
            };
            at.iter().find_map(|&i| force(i))?;
            let (share, flex) = fin_bending(shape, *thickness);
            let e = modulus(ci);
            let mut missing: Option<String> = None;
            let bent: Vec<Value> = at
                .iter()
                .map(|&i| {
                    let t = loads.samples[i].time;
                    match (
                        force(i),
                        e(wall_temperature(part_heat(ci), c.x + 0.5 * root, t)),
                    ) {
                        (Some(f), Ok(e)) if e > 0.0 => {
                            json!(flex.iter().map(|w| sig(w * f / e, 4)).collect::<Vec<_>>())
                        }
                        (Some(_), Err(why)) => {
                            missing.get_or_insert(why);
                            Value::Null
                        }
                        _ => Value::Null,
                    }
                })
                .collect();
            Some(json!({
                "component": ci,
                "root": at.iter().map(|&i| {
                    force(i).map(|f| sig(6.0 * f * y_c / (root * thickness * thickness), 5))
                }).collect::<Vec<_>>(),
                "force": at.iter().map(|&i| force(i).map(|f| sig(f, 5))).collect::<Vec<_>>(),
                "span": (0..OUT).map(|k| k as f64 / (OUT - 1) as f64).collect::<Vec<_>>(),
                "share": share.iter().map(|s| sig(*s, 5)).collect::<Vec<_>>(),
                "deflection": bent,
                "deflection_note": missing,
                "allowable": allowable(ci).map(|a| a.0),
                "allowable_label": allowable(ci).map(|a| a.1),
            }))
        })
        .collect();

    // The airframe as one beam: each section's own wall, no credit for
    // couplers or the motor case.
    let n = loads.stations.len();
    let mut owner: Vec<Option<(usize, Tube)>> = vec![None; n];
    for (ci, c) in design.components.iter().enumerate() {
        if !matches!(c.kind.as_str(), "bodytube" | "nosecone" | "transition") {
            continue;
        }
        let wall = match &c.geometry {
            Geometry::NoseCone { thickness, .. }
            | Geometry::Transition { thickness, .. }
            | Geometry::Tube { thickness, .. } => *thickness,
            _ => continue,
        };
        for (k, x) in loads.stations.iter().enumerate() {
            if *x < c.x - 1e-9 || *x > c.x + c.length + 1e-9 {
                continue;
            }
            let r = match &c.geometry {
                Geometry::Tube { outer_radius, .. } => *outer_radius,
                g => g.radius_at(x - c.x, c.length).unwrap_or(0.0),
            };
            if r > 0.0 && wall > 0.0 {
                owner[k] = Some((
                    ci,
                    Tube {
                        outer_diameter: 2.0 * r,
                        wall: wall.min(r),
                    },
                ));
            }
        }
    }
    let used: std::collections::BTreeSet<usize> = owner.iter().flatten().map(|o| o.0).collect();
    let moduli: std::collections::BTreeMap<usize, _> =
        used.iter().map(|&ci| (ci, modulus(ci))).collect();
    let mut missing: Option<String> = None;
    let every = ((n - 1) / BENT).max(1);
    let shown: Vec<usize> = (0..n).filter(|k| k % every == 0 || *k == n - 1).collect();
    let body_deflection: Vec<Value> = at
        .iter()
        .map(|&i| {
            let s = &loads.samples[i];
            // Stiffness at each part's temperature, at five places along it.
            let mut memo: std::collections::HashMap<(usize, i64), Result<f64, String>> =
                Default::default();
            let mut curvature = vec![0.0; n];
            for (k, o) in owner.iter().enumerate() {
                let Some((ci, tube)) = o else { continue };
                if s.moment[k] == 0.0 {
                    continue;
                }
                let c = &design.components[*ci];
                let place = ((loads.stations[k] - c.x) / c.length.max(1e-9) * 4.0).round();
                let e = memo.entry((*ci, place as i64)).or_insert_with(|| {
                    let x = c.x + place / 4.0 * c.length;
                    moduli[ci](wall_temperature(part_heat(*ci), x, s.time))
                });
                match e {
                    Ok(e) if *e > 0.0 => curvature[k] = s.moment[k] / (*e * tube.second_moment()),
                    Ok(_) => return Value::Null,
                    Err(why) => {
                        missing.get_or_insert(format!("{}: {why}", c.name));
                        return Value::Null;
                    }
                }
            }
            let y = bend(&loads.stations, &curvature);
            json!(shown.iter().map(|&k| sig(y[k], 4)).collect::<Vec<_>>())
        })
        .collect();
    json!({
        "time": at.iter().map(|&i| all[i]).collect::<Vec<_>>(),
        "q": at.iter().map(|&i| sig(loads.samples[i].q, 5)).collect::<Vec<_>>(),
        "aoa": at.iter().map(|&i| sig(loads.samples[i].aoa, 5)).collect::<Vec<_>>(),
        "tubes": tubes,
        "fins": fins,
        "x": shown.iter().map(|&k| loads.stations[k]).collect::<Vec<_>>(),
        "axial_force": at.iter().map(|&i| shown.iter().map(|&k| sig(loads.samples[i].axial[k], 4)).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "moment": at.iter().map(|&i| shown.iter().map(|&k| sig(loads.samples[i].moment[k], 4)).collect::<Vec<_>>()).collect::<Vec<_>>(),
        // Towards the leeward side, m, from the straight line between the
        // rocket's two ends.
        "deflection": body_deflection,
        "deflection_note": missing,
    })
}

/// One body part's checked sections.
struct Body {
    component: usize,
    x: Vec<f64>,
    tube: Vec<Tube>,
    /// The ones to export.
    at: Vec<usize>,
}

/// The sections the airframe stress check looks at, part by part.
fn bodies(design: &Design, loads: &LoadResult) -> Vec<Body> {
    let tube = |r: f64, t: f64| Tube {
        outer_diameter: 2.0 * r,
        wall: t.min(r),
    };
    let mut out = Vec::new();
    for (ci, c) in design.components.iter().enumerate() {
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
            _ => continue,
        };
        let sections: Vec<_> = sections
            .into_iter()
            .filter(|s| s.1 > 0.0 && s.2 > 0.0)
            .collect();
        if sections.is_empty() {
            continue;
        }
        // The most stressed section, wherever it falls, and an even spread.
        let peak = |s: &(f64, f64, f64)| {
            let (k, t) = (loads.station(s.0), tube(s.1, s.2));
            loads
                .samples
                .iter()
                .map(|l| t.peak_compressive_stress(l.axial[k].max(0.0), l.moment[k]))
                .fold(0.0, f64::max)
        };
        let top = (0..sections.len())
            .max_by(|&a, &b| peak(&sections[a]).total_cmp(&peak(&sections[b])))
            .unwrap_or(0);
        let last = sections.len() - 1;
        let mut at: Vec<usize> = (0..ALONG.min(sections.len()))
            .map(|i| i * last / (ALONG.min(sections.len()) - 1).max(1))
            .collect();
        at.push(top);
        at.sort_unstable();
        at.dedup();
        out.push(Body {
            component: ci,
            x: sections.iter().map(|s| s.0).collect(),
            tube: sections.iter().map(|s| tube(s.1, s.2)).collect(),
            at,
        });
    }
    out
}

/// Shape of a bent beam from its curvature, measured from the straight line
/// between its ends.
fn bend(x: &[f64], curvature: &[f64]) -> Vec<f64> {
    let (mut slope, mut y) = (0.0, vec![0.0; x.len()]);
    for k in 1..x.len() {
        let h = x[k] - x[k - 1];
        let (a, b) = (curvature[k - 1], curvature[k]);
        y[k] = y[k - 1] + slope * h + h * h * (2.0 * a + b) / 6.0;
        slope += 0.5 * h * (a + b);
    }
    let (first, last) = (x[0], x[x.len() - 1]);
    let end = y[x.len() - 1];
    y.iter()
        .zip(x)
        .map(|(y, x)| y - end * (x - first) / (last - first).max(1e-12))
        .collect()
}

/// A fin's chord `y` out from its root.
fn chord_at(shape: &FinShape, y: f64) -> f64 {
    let (root, h) = (shape.root_chord(), shape.height());
    match shape {
        FinShape::Trapezoid { tip_chord, .. } => root + (tip_chord - root) * y / h,
        FinShape::Elliptical { .. } => root * (1.0 - (y / h).powi(2)).max(0.0).sqrt(),
        FinShape::Freeform { points } => {
            // Total width of the outline at this height.
            let mut cuts: Vec<f64> = Vec::new();
            for i in 0..points.len() {
                let (a, b) = (points[i], points[(i + 1) % points.len()]);
                if (a[1] <= y) != (b[1] <= y) {
                    cuts.push(a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]));
                }
            }
            cuts.sort_by(f64::total_cmp);
            (0..cuts.len() / 2)
                .map(|i| cuts[2 * i + 1] - cuts[2 * i])
                .sum()
        }
    }
}

/// A fin as a plate held at its root under an even pressure, as the root
/// check loads it: bending stress at `OUT` places from root to tip as a share
/// of the root's, and deflection there per newton on the fin and per pascal
/// of stiffness (m·Pa/N).
fn fin_bending(shape: &FinShape, thickness: f64) -> (Vec<f64>, Vec<f64>) {
    let h = shape.height();
    let n = 400;
    let dy = h / n as f64;
    let mid = |k: usize| (k as f64 + 0.5) * dy;
    let chord: Vec<f64> = (0..n).map(|k| chord_at(shape, mid(k))).collect();
    let area: f64 = chord.iter().sum::<f64>() * dy;
    if area <= 0.0 {
        return (vec![0.0; OUT], vec![0.0; OUT]);
    }
    // Moment about y of the pressure further out, per newton.
    let moment = |y: f64| -> f64 {
        (0..n)
            .filter(|&k| mid(k) > y)
            .map(|k| chord[k] * dy * (mid(k) - y))
            .sum::<f64>()
            / area
    };
    // The root's own chord, as the root check uses.
    let root = moment(0.0) / shape.root_chord();
    let (mut share, mut flex) = (Vec::new(), Vec::new());
    let (mut slope, mut w) = (0.0, 0.0);
    let steps = n / (OUT - 1);
    #[allow(clippy::needless_range_loop)] // `k` counts faces, one more than strips
    for k in 0..=n {
        let y = k as f64 * dy;
        if k % steps == 0 {
            // Right at the tip there is nothing further out to carry.
            let c = if k == 0 {
                shape.root_chord()
            } else {
                chord_at(shape, y)
            };
            let s = if k == n || c <= 1e-6 * shape.root_chord() {
                0.0
            } else {
                moment(y) / c / root
            };
            share.push(s);
            flex.push(w);
        }
        if k < n {
            let i = chord[k] * thickness.powi(3) / 12.0;
            let curvature = if i > 0.0 { moment(mid(k)) / i } else { 0.0 };
            w += slope * dy + 0.5 * curvature * dy * dy;
            slope += curvature * dy;
        }
    }
    (share, flex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_beam_bends_as_the_textbook_says() {
        // Constant moment M: a circular arc, M·L²/8EI from its chord.
        let x: Vec<f64> = (0..=200).map(|k| k as f64 * 0.01).collect();
        let y = bend(&x, &vec![0.03; x.len()]);
        assert!((y[100] + 0.03 * 4.0 / 8.0).abs() < 1e-9, "{}", y[100]);
        assert!(y[0].abs() < 1e-12 && y[200].abs() < 1e-12);
    }

    #[test]
    fn a_plate_fin_bends_as_a_cantilever() {
        // Rectangle c × h × t under an even load: stress falls with
        // (1 − y/h)², tip deflection is F·h³/8EI.
        let (c, h, t) = (0.1, 0.05, 0.003);
        let s = FinShape::Trapezoid {
            root_chord: c,
            tip_chord: c,
            sweep: 0.0,
            height: h,
        };
        let (share, flex) = fin_bending(&s, t);
        assert_eq!(share.len(), OUT);
        assert!((share[0] - 1.0).abs() < 1e-3);
        assert!((share[5] - 0.25).abs() < 2e-3, "{}", share[5]);
        assert!(share[10].abs() < 1e-9);
        let i = c * t.powi(3) / 12.0;
        let tip = h.powi(3) / (8.0 * i);
        assert!((flex[10] / tip - 1.0).abs() < 5e-3, "{}", flex[10] / tip);
    }

    #[test]
    fn a_freeform_outline_has_its_own_chord() {
        let s = FinShape::Freeform {
            points: vec![[0.0, 0.0], [0.05, 0.1], [0.1, 0.0]],
        };
        assert!((chord_at(&s, 0.05) - 0.05).abs() < 1e-9);
        let (share, _) = fin_bending(&s, 0.002);
        assert!(share.windows(2).all(|w| w[0] >= w[1] - 1e-9));
    }

    #[test]
    fn picks_keep_what_matters() {
        let t: Vec<f64> = (0..1000).map(|i| i as f64 * 0.1).collect();
        let at = pick(&t, 20.0, 100, &[777]);
        assert!(at.contains(&0) && at.contains(&999) && at.contains(&777));
        assert!(at.len() <= 103);
        assert!(at.iter().filter(|i| t[**i] <= 20.0).count() >= 74);
        assert_eq!(pick(&t[..5], 0.2, 100, &[]), vec![0, 1, 2, 3, 4]);
    }
}
