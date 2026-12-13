//! Finite-element part checks for `nr check --fea`: each body tube as a
//! shell under its worst axial load and bending moment (stress and linear
//! buckling), and each fin set as a clamped plate (modes, modal flutter
//! along the flight, and root stress under its worst normal force).

use crate::fea::ccx::{self, Analysis, Elastic, Load, Material, Model, Ply};
use crate::fea::mesh::Mesh;
use crate::flutter::{Fin, Regime};
use crate::report::{Check, Status};
use crate::safety;
use crate::structures::{sp8007_knockdown, Tube};
use std::f64::consts::PI;

use super::{no_data, verdict_check};

fn mpa(p: f64) -> String {
    format!("{:.1} MPa", p / 1e6)
}

fn missing_solver(name: &str) -> Option<Check> {
    (!ccx::available()).then(|| {
        no_data(
            name,
            "CalculiX (ccx) not found: install it or set NR_CCX to run FE checks".into(),
            None,
        )
    })
}

fn shell(
    mesh: Mesh,
    e: f64,
    nu: f64,
    density: f64,
    t: f64,
    loads: Vec<Load>,
    analysis: Analysis,
) -> Model {
    Model {
        mesh,
        materials: vec![Material {
            name: "PART".into(),
            elastic: Elastic::Isotropic { e, nu },
            density,
            expansion: None,
            conductivity: None,
            specific_heat: None,
        }],
        plies: vec![Ply {
            thickness: t,
            material: "PART".into(),
            angle: 0.0,
        }],
        orientation: None,
        loads,
        analysis,
        initial_temperature: None,
    }
}

/// Body tube clamped at its aft end, with the worst axial compression `n`
/// and bending moment `m` applied as end stresses at the front.
#[allow(clippy::too_many_arguments)]
pub(super) fn tube(
    tube: &Tube,
    length: f64,
    n: f64,
    m: f64,
    time: f64,
    e: f64,
    nu: f64,
    allow: Option<f64>,
    fs: f64,
) -> (Vec<Check>, Vec<[f64; 3]>) {
    if let Some(c) = missing_solver("FE tube") {
        return (vec![c], Vec::new());
    }
    let r = 0.5 * (tube.outer_diameter - tube.wall);
    let t = tube.wall;
    if r <= 0.0 || t <= 0.0 || length <= 0.0 {
        return (Vec::new(), Vec::new());
    }
    let n_circ = 32;
    let ds = 2.0 * PI * r / n_circ as f64;
    let n_ax = ((length / ds).ceil() as usize).clamp(4, 60);
    let mesh = Mesh::tube(r, length, n_circ, n_ax);
    let (area, second) = (2.0 * PI * r * t, PI * r.powi(3) * t);
    let mut loads = vec![Load::Fix {
        set: "v1".into(),
        first: 1,
        last: 3,
    }];
    // Front ring (x = 0): corners and mid-sides alternate, carrying 1/3
    // and 2/3 of an element's edge (consistent loads for quadratic edges).
    for (k, &node) in mesh.set("v0").iter().enumerate() {
        let z = mesh.nodes[node][2];
        let sigma = n / area + m.abs() * z / second;
        let w = if k % 2 == 0 { ds / 3.0 } else { 2.0 * ds / 3.0 };
        loads.push(Load::Force {
            node,
            dof: 1,
            value: sigma * t * w,
        });
    }
    let mut out = Vec::new();
    let mut map = Vec::new();
    let static_model = shell(
        mesh.clone(),
        e,
        nu,
        1000.0,
        t,
        loads.clone(),
        Analysis::Static,
    );
    match static_model.solve() {
        Ok(res) => {
            map = element_map(&mesh, &res, |p| [p[0], p[1].atan2(p[2]), 0.0]);
            // Skip the clamped ring's local stresses (within one radius, or
            // half the length of a short tube).
            let keep = length - r.min(0.5 * length);
            let peak = res
                .stress
                .iter()
                .filter(|(el, _, _)| mesh.nodes[mesh.elements[*el][0]][0] < keep)
                .map(|(_, _, s)| ccx::von_mises(s))
                .fold(0.0, f64::max);
            let what = format!(
                "FE von Mises stress {} ({n:.0} N, {:.1} N·m; {n_circ}×{n_ax} shell elements, clamped end excluded)",
                mpa(peak),
                m.abs()
            );
            out.push(match allow {
                Some(a) => verdict_check(
                    "FE tube stress",
                    a,
                    peak,
                    fs,
                    format!("{what} vs {}", mpa(a)),
                    time,
                ),
                None => no_data(
                    "FE tube stress",
                    format!("{what}; no allowable stress"),
                    Some(time),
                ),
            });
        }
        Err(err) => out.push(no_data("FE tube stress", err, Some(time))),
    }
    let buckle = shell(mesh, e, nu, 1000.0, t, loads, Analysis::Buckle(1));
    match buckle.solve() {
        Ok(res) => {
            let lambda = res.eigenvalues.first().copied().unwrap_or(0.0).abs();
            let gamma = sp8007_knockdown(r, t);
            let status: Status = safety::load_verdict(lambda * gamma, 1.0, fs).into();
            out.push(Check {
                name: "FE tube buckling".into(),
                status,
                detail: format!(
                    "linear buckling factor {lambda:.1} on the worst load, × SP-8007 knockdown {gamma:.2} = {:.1} (needs {fs}); covers shell and whole-tube (Euler) buckling",
                    lambda * gamma
                ),
                time: Some(time),
            });
        }
        Err(err) => out.push(no_data("FE tube buckling", err, Some(time))),
    }
    (out, map)
}

/// Mean von Mises stress of each element at its centre, placed by `at`
/// (which maps the centre to the first two map coordinates).
fn element_map(
    mesh: &Mesh,
    res: &ccx::Results,
    at: impl Fn([f64; 3]) -> [f64; 3],
) -> Vec<[f64; 3]> {
    let mut sum = vec![(0.0, 0usize); mesh.elements.len()];
    for (e, _, s) in &res.stress {
        if let Some(x) = sum.get_mut(*e) {
            x.0 += ccx::von_mises(s);
            x.1 += 1;
        }
    }
    mesh.elements
        .iter()
        .zip(sum)
        .filter(|(_, (_, n))| *n > 0)
        .map(|(el, (s, n))| {
            let mut c = [0.0; 3];
            for k in &el[..4] {
                for (ci, n) in c.iter_mut().zip(mesh.nodes[*k]) {
                    *ci += n / 4.0;
                }
            }
            let mut p = at(c);
            p[2] = s / n as f64;
            p
        })
        .collect()
}

/// One flight point for a fin set: time, speed, static pressure, air
/// temperature, normal force per fin.
pub(super) type FinSample = (f64, f64, f64, f64, f64);

/// Fin modes, modal flutter at every flight point, and root stress under
/// the worst normal force spread evenly over the fin.
pub(super) fn fin(
    fin: &Fin,
    samples: &[FinSample],
    allow: Option<(f64, String)>,
    fs: f64,
    flutter_ratio: f64,
) -> (Vec<Check>, Vec<[f64; 3]>) {
    if let Some(c) = missing_solver("FE fin") {
        return (vec![c], Vec::new());
    }
    let mut out = Vec::new();
    let mut map = Vec::new();
    match fin.modes() {
        Ok(modes) => {
            let mut worst: Option<(f64, f64, f64, f64, Option<Regime>)> = None;
            for &(time, v, p, temp, _) in samples.iter().filter(|s| s.1 > 1.0) {
                let rho = p / (crate::constants::R_AIR * temp);
                let a = (crate::constants::GAMMA_AIR * crate::constants::R_AIR * temp).sqrt();
                let (vf, regime) = match modes.speed(rho, a, 8.0) {
                    Some((vf, r)) => (vf, Some(r)),
                    None => (f64::INFINITY, None),
                };
                let ratio = vf / v;
                if worst.is_none_or(|w| ratio < w.0) {
                    worst = Some((ratio, vf, v, time, regime));
                }
            }
            let shape = format!(
                "fin modes {:.0} Hz bending, {:.0} Hz torsion",
                modes.bending_hz, modes.torsion_hz
            );
            if let Some((ratio, vf, v, time, regime)) = worst {
                let status: Status = safety::flutter_verdict(vf, v, flutter_ratio).into();
                let how = match regime {
                    Some(Regime::Subsonic) => "Theodorsen typical section at 75 % span",
                    Some(Regime::Supersonic) => "piston theory typical section at 75 % span",
                    None => "no flutter found below Mach 0.9 or from Mach 1.2 to 8 (transonic range not modelled)",
                };
                out.push(Check {
                    name: "FE fin flutter".into(),
                    status,
                    detail: if vf.is_finite() {
                        format!("modal flutter speed {vf:.0} m/s vs flight speed {v:.0} m/s (ratio {ratio:.2}, needs {flutter_ratio}); {shape}; {how}")
                    } else {
                        format!("{shape}; {how}")
                    },
                    time: Some(time),
                });
            }
        }
        Err(err) => out.push(no_data("FE fin flutter", err, None)),
    }
    // Root stress under the worst normal force.
    if let Some(&(time, _, _, _, force)) = samples
        .iter()
        .max_by(|a, b| a.4.abs().total_cmp(&b.4.abs()))
    {
        let mesh = Mesh::trapezoid(fin.root_chord, fin.tip_chord, fin.sweep, fin.span, 12, 12);
        let area = 0.5 * (fin.root_chord + fin.tip_chord) * fin.span;
        let mut model = shell(
            mesh.clone(),
            fin.youngs_modulus,
            fin.poisson,
            fin.density,
            fin.thickness,
            vec![
                Load::Fix {
                    set: "v0".into(),
                    first: 1,
                    last: 6,
                },
                Load::Pressure(force.abs() / area),
            ],
            Analysis::Static,
        );
        fin.apply_shear_modulus(&mut model);
        match model.solve() {
            Ok(res) => {
                let (root, span) = (fin.root_chord, fin.span);
                map = element_map(&mesh, &res, |p| [p[0] / root, p[1] / span, 0.0]);
                let peak = res.max_von_mises();
                let what = format!(
                    "FE root stress {} ({:.1} N per fin spread evenly, root clamped)",
                    mpa(peak),
                    force.abs()
                );
                out.push(match allow {
                    Some((a, label)) => verdict_check(
                        "FE fin stress",
                        a,
                        peak,
                        fs,
                        format!("{what} vs {label} {}", mpa(a)),
                        time,
                    ),
                    None => no_data(
                        "FE fin stress",
                        format!("{what}; no allowable stress"),
                        Some(time),
                    ),
                });
            }
            Err(err) => out.push(no_data("FE fin stress", err, Some(time))),
        }
    }
    (out, map)
}
