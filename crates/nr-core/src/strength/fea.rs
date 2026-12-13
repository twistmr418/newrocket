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
    if p.abs() < 1e6 {
        format!("{:.3} MPa", p / 1e6)
    } else {
        format!("{:.1} MPa", p / 1e6)
    }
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

/// A temperature field for thermal stress: at `time`, each node (in the
/// part's own mesh coordinates) gets a mid-surface temperature and a
/// gradient along the shell normal (K/m), relative to `reference`.
pub(super) struct ThermalField<'a> {
    pub time: f64,
    pub reference: f64,
    pub at: &'a dyn Fn([f64; 3]) -> (f64, f64),
    /// Thermal expansion, 1/K, and where it came from.
    pub alpha: f64,
}

/// Thermal stress in `mesh` held by `fixes`, under `field`.
#[allow(clippy::too_many_arguments)]
fn thermal_check(
    name: &str,
    mesh: &Mesh,
    fixes: Vec<Load>,
    support: &str,
    field: &ThermalField,
    e: f64,
    nu: f64,
    t: f64,
    allow: Option<f64>,
    fs: f64,
    elastic: Option<&dyn Fn(&mut Model)>,
) -> Check {
    let temps: Vec<(f64, f64)> = mesh.nodes.iter().map(|p| (field.at)(*p)).collect();
    let (lo, hi) = temps.iter().fold((f64::MAX, f64::MIN), |(a, b), (t, _)| {
        (a.min(*t), b.max(*t))
    });
    let g_max = temps.iter().map(|x| x.1.abs()).fold(0.0, f64::max);
    let mut loads = fixes;
    loads.push(Load::NodeTemperatureGradients(temps));
    let mut model = shell(mesh.clone(), e, nu, 1000.0, t, loads, Analysis::Static);
    model.initial_temperature = Some(field.reference);
    for m in &mut model.materials {
        m.expansion = Some(field.alpha);
    }
    if let Some(f) = elastic {
        f(&mut model);
    }
    match model.solve() {
        Ok(res) => {
            let peak = res.max_von_mises();
            let what = format!(
                "FE thermal stress {} at {:.1} s (mid-surface {:.0}–{:.0} °C, through-wall gradient up to {:.1} K/mm, α {:.1e}/K; linear through the wall; {})",
                mpa(peak),
                field.time,
                lo - 273.15,
                hi - 273.15,
                g_max / 1000.0,
                field.alpha,
                support
            );
            match allow {
                Some(a) => verdict_check(
                    name,
                    a,
                    peak,
                    fs,
                    format!("{what} vs {}", mpa(a)),
                    field.time,
                ),
                None => no_data(
                    name,
                    format!("{what}; no allowable stress"),
                    Some(field.time),
                ),
            }
        }
        Err(err) => no_data(name, err, Some(field.time)),
    }
}

/// Six statically determinate supports on one ring of a shell of
/// revolution about the x axis: three points held axially, and each held
/// tangentially just enough to stop rigid-body motion. The ring is free to
/// grow, so a uniform temperature rise gives no stress and the thermal
/// check reports only what the temperature differences cause.
fn free_ring(mesh: &mut Mesh, ring: &str) -> Vec<Load> {
    let nodes = mesh.set(ring).to_vec();
    let pick = |f: &dyn Fn([f64; 3]) -> f64| {
        *nodes
            .iter()
            .max_by(|a, b| f(mesh.nodes[**a]).total_cmp(&f(mesh.nodes[**b])))
            .expect("ring has nodes")
    };
    let top = pick(&|p| p[1]);
    let bottom = pick(&|p| -p[1]);
    let side = pick(&|p| p[2]);
    let mut loads = Vec::new();
    for (name, node, tangential) in [
        ("TFREE_A", top, 3u8),
        ("TFREE_B", bottom, 3),
        ("TFREE_C", side, 2),
    ] {
        mesh.node_sets.insert(name.into(), vec![node]);
        for dof in [1, tangential] {
            loads.push(Load::Fix {
                set: name.into(),
                first: dof,
                last: dof,
            });
        }
    }
    loads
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
    thermal: Option<&ThermalField>,
) -> (Vec<Check>, Vec<[f64; 3]>) {
    let r = 0.5 * (tube.outer_diameter - tube.wall);
    let t = tube.wall.min(r);
    revolved(
        "tube",
        &|_| r,
        0.0,
        length,
        Loading::FrontEnd,
        t,
        n,
        m,
        time,
        e,
        nu,
        allow,
        fs,
        thermal,
    )
}

/// How a shell of revolution is loaded (its aft end is always clamped).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Loading {
    /// The worst axial load and moment arrive at the front ring as end
    /// stresses (tubes, transitions).
    FrontEnd,
    /// They are the resultants of pressure over the surface (noses): a
    /// uniform pressure gives the axial load and a pressure varying as
    /// cos θ the bending moment at the aft end.
    Surface,
}

/// A shell of revolution, radius `r(x)` for x from `x0` to `length`
/// (part coordinates from its front), clamped at the aft end. Checks are
/// named "FE {kind} stress" and "FE {kind} buckling".
#[allow(clippy::too_many_arguments)]
pub(super) fn revolved(
    kind: &str,
    radius: &dyn Fn(f64) -> f64,
    x0: f64,
    length: f64,
    loading: Loading,
    t: f64,
    n: f64,
    m: f64,
    time: f64,
    e: f64,
    nu: f64,
    allow: Option<f64>,
    fs: f64,
    thermal: Option<&ThermalField>,
) -> (Vec<Check>, Vec<[f64; 3]>) {
    let (stress_name, buckle_name) = (format!("FE {kind} stress"), format!("FE {kind} buckling"));
    if let Some(c) = missing_solver(&stress_name) {
        return (vec![c], Vec::new());
    }
    let r_max = (0..=20)
        .map(|i| radius(x0 + (length - x0) * i as f64 / 20.0))
        .fold(0.0, f64::max);
    if r_max <= 0.0 || t <= 0.0 || length <= x0 {
        return (Vec::new(), Vec::new());
    }
    let n_circ = 32;
    let ds = 2.0 * PI * r_max / n_circ as f64;
    let n_ax = (((length - x0) / ds).ceil() as usize).clamp(4, 60);
    let mesh = Mesh::revolution(radius, x0, length, n_circ, n_ax);
    let mut loads = vec![Load::Fix {
        set: "v1".into(),
        first: 1,
        last: 3,
    }];
    match loading {
        Loading::FrontEnd => {
            let r = radius(x0);
            let ds = 2.0 * PI * r / n_circ as f64;
            let (area, second) = (2.0 * PI * r * t, PI * r.powi(3) * t);
            // Corners and mid-sides alternate round the ring, carrying 1/3
            // and 2/3 of an element's edge (consistent loads for quadratic
            // edges).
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
        }
        Loading::Surface => {
            // Unit-pressure resultants from the elements themselves: axial
            // force of p = 1, and aft-end moment of p = cos θ (θ from +z).
            let (mut fx, mut my) = (0.0, 0.0);
            let mut cos = Vec::with_capacity(mesh.elements.len());
            for e in 0..mesh.elements.len() {
                let (a, nrm) = (mesh.element_area(e), mesh.element_normal(e));
                let mut c = [0.0; 3];
                for k in &mesh.elements[e][..4] {
                    for (ci, v) in c.iter_mut().zip(mesh.nodes[*k]) {
                        *ci += v / 4.0;
                    }
                }
                let ct = c[2] / c[1].hypot(c[2]).max(1e-12);
                cos.push(ct);
                // Pressure pushes against the outward normal.
                fx += -nrm[0] * a;
                my += ct * -nrm[2] * a * (length - c[0]);
            }
            let p_axial = if fx.abs() > 0.0 { n / fx } else { 0.0 };
            let p_bend = if my.abs() > 0.0 { m.abs() / my } else { 0.0 };
            loads.push(Load::ElementPressures(
                cos.iter().map(|c| p_axial + p_bend * c).collect(),
            ));
        }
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
            // half the length of a short part).
            let r_aft = radius(length);
            let keep = length - r_aft.min(0.5 * (length - x0));
            let peak = res
                .face_stress()
                .iter()
                .filter(|(el, _)| mesh.nodes[mesh.elements[*el][0]][0] < keep)
                .map(|(_, s)| ccx::von_mises(s))
                .fold(0.0, f64::max);
            let what = format!(
                "FE von Mises stress {} ({n:.0} N, {:.1} N·m{}; {n_circ}×{n_ax} shell elements, clamped end excluded)",
                mpa(peak),
                m.abs(),
                if loading == Loading::Surface { " as surface pressure" } else { "" }
            );
            out.push(match allow {
                Some(a) => verdict_check(
                    &stress_name,
                    a,
                    peak,
                    fs,
                    format!("{what} vs {}", mpa(a)),
                    time,
                ),
                None => no_data(
                    &stress_name,
                    format!("{what}; no allowable stress"),
                    Some(time),
                ),
            });
        }
        Err(err) => out.push(no_data(&stress_name, err, Some(time))),
    }
    if let Some(field) = thermal {
        let mut free = mesh.clone();
        let fixes = free_ring(&mut free, "v1");
        out.push(thermal_check(
            &format!("FE {kind} thermal stress"),
            &free,
            fixes,
            "free to expand, so only temperature differences load it",
            field,
            e,
            nu,
            t,
            allow,
            fs,
            None,
        ));
    }
    let buckle = shell(mesh, e, nu, 1000.0, t, loads, Analysis::Buckle(1));
    match buckle.solve() {
        Ok(res) => {
            let lambda = res.eigenvalues.first().copied().unwrap_or(0.0).abs();
            let gamma = sp8007_knockdown(r_max, t);
            let status: Status = safety::load_verdict(lambda * gamma, 1.0, fs).into();
            out.push(Check {
                name: buckle_name,
                status,
                detail: format!(
                    "linear buckling factor {lambda:.1} on the worst load, × SP-8007 knockdown {gamma:.2} (at the largest radius) = {:.1} (needs {fs}); covers shell and whole-part buckling",
                    lambda * gamma
                ),
                time: Some(time),
            });
        }
        Err(err) => out.push(no_data(&buckle_name, err, Some(time))),
    }
    (out, map)
}

/// Largest face von Mises stress of each element at its centre, placed by `at`
/// (which maps the centre to the first two map coordinates).
fn element_map(
    mesh: &Mesh,
    res: &ccx::Results,
    at: impl Fn([f64; 3]) -> [f64; 3],
) -> Vec<[f64; 3]> {
    let mut sum = vec![(0.0, 0usize); mesh.elements.len()];
    // Largest face stress of each element: means would hide bending.
    for (e, s) in res.face_stress() {
        if let Some(x) = sum.get_mut(e) {
            x.0 = f64::max(x.0, ccx::von_mises(&s));
            x.1 += 1;
        }
    }
    mesh.elements
        .iter()
        .zip(sum)
        .filter(|(_, (_, n))| *n > 0)
        .map(|(el, (s, _))| {
            let mut c = [0.0; 3];
            for k in &el[..4] {
                for (ci, n) in c.iter_mut().zip(mesh.nodes[*k]) {
                    *ci += n / 4.0;
                }
            }
            let mut p = at(c);
            p[2] = s;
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
    thermal: Option<&ThermalField>,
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
                out.push(match &allow {
                    Some((a, label)) => verdict_check(
                        "FE fin stress",
                        *a,
                        peak,
                        fs,
                        format!("{what} vs {label} {}", mpa(*a)),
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
    if let Some(field) = thermal {
        let mesh = Mesh::trapezoid(fin.root_chord, fin.tip_chord, fin.sweep, fin.span, 12, 12);
        out.push(thermal_check(
            "FE fin thermal stress",
            &mesh,
            vec![Load::Fix {
                set: "v0".into(),
                first: 1,
                last: 6,
            }],
            "root held rigidly at launch temperature, conservative where the body tube heats too",
            field,
            fin.youngs_modulus,
            fin.poisson,
            fin.thickness,
            allow.as_ref().map(|a| a.0),
            fs,
            Some(&|m: &mut Model| fin.apply_shear_modulus(m)),
        ));
    }
    (out, map)
}
