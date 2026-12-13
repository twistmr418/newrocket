//! Finite-element benchmarks against closed-form solutions (Phase 3 gate:
//! within 5 %). Skipped with a message when CalculiX is not installed.

use nr_core::fea::ccx::{self, Analysis, Elastic, Load, Material, Model, Ply};
use nr_core::fea::mesh::Mesh;
use std::f64::consts::PI;

const E: f64 = 70e9;
const NU: f64 = 0.33;
const RHO: f64 = 2700.0;

fn aluminium() -> Material {
    Material {
        name: "al".into(),
        elastic: Elastic::Isotropic { e: E, nu: NU },
        density: RHO,
        expansion: Some(23e-6),
        conductivity: None,
        specific_heat: None,
    }
}

fn model(mesh: Mesh, t: f64, loads: Vec<Load>, analysis: Analysis) -> Model {
    Model {
        mesh,
        materials: vec![aluminium()],
        plies: vec![Ply {
            thickness: t,
            material: "al".into(),
            angle: 0.0,
        }],
        orientation: None,
        loads,
        analysis,
        initial_temperature: None,
    }
}

fn skip() -> bool {
    if !ccx::available() {
        // CI installs CalculiX and must not skip silently.
        assert!(
            std::env::var_os("NR_REQUIRE_CCX").is_none(),
            "NR_REQUIRE_CCX is set but CalculiX was not found"
        );
        eprintln!("CalculiX not installed: FE benchmark skipped");
        return true;
    }
    false
}

fn fix(set: &str, first: u8, last: u8) -> Load {
    Load::Fix {
        set: set.into(),
        first,
        last,
    }
}

/// Cantilever strip: tip deflection P L³ / (3 E I).
#[test]
fn cantilever_tip_deflection() {
    if skip() {
        return;
    }
    let (l, b, t, p) = (0.3, 0.03, 0.003, 20.0);
    let mesh = Mesh::grid(20, 2, false, |u, v| [l * u, b * v, 0.0]);
    let tip = mesh.set("u1").to_vec();
    let per = p / tip.len() as f64;
    let mut loads = vec![fix("u0", 1, 6)];
    loads.extend(tip.iter().map(|&n| Load::Force {
        node: n,
        dof: 3,
        value: per,
    }));
    let r = model(mesh, t, loads, Analysis::Static).solve().unwrap();
    let w = tip.iter().map(|&n| r.displacement[n][2]).sum::<f64>() / tip.len() as f64;
    let i = b * t.powi(3) / 12.0;
    // A strip, not a beam: plate stiffness carries 1/(1-ν²) partly; with b ≪ L
    // the beam value holds to within the gate.
    let want = p * l.powi(3) / (3.0 * E * i);
    assert!((w / want - 1.0).abs() < 0.05, "tip {w} vs {want}");
}

/// Thin tube under internal pressure: hoop stress p r / t.
#[test]
fn pressurised_tube_hoop_stress() {
    if skip() {
        return;
    }
    let (r, l, t, p) = (0.05, 0.4, 0.001, 1.0e5);
    let mesh = Mesh::tube(r, l, 32, 16);
    // Open-ended: one end fixed axially only, rigid-body motion removed.
    let loads = vec![fix("v0", 1, 1), Load::Pressure(-p)];
    let mut m = model(mesh, t, loads, Analysis::Static);
    // Stop the tube spinning and sliding sideways: pin two seam nodes.
    let n0 = m.mesh.set("v0")[0];
    m.mesh.node_sets.insert("pin".into(), vec![n0]);
    m.loads.push(fix("pin", 2, 3));
    let r_ = m.solve().unwrap();
    // Mid-length elements, mid-surface hoop stress: radial outward growth
    // gives hoop strain u_r / r.
    let mid: Vec<f64> = m
        .mesh
        .nodes
        .iter()
        .zip(&r_.displacement)
        .filter(|(x, _)| (x[0] - l / 2.0).abs() < 1e-9)
        .map(|(x, u)| (x[1] * u[1] + x[2] * u[2]) / r)
        .collect();
    let ur = mid.iter().sum::<f64>() / mid.len() as f64;
    let hoop = E * ur / r;
    let want = p * r / t;
    assert!((hoop / want - 1.0).abs() < 0.02, "hoop {hoop} vs {want}");
    let vm = r_.max_von_mises();
    assert!(
        (vm / want - 1.0).abs() < 0.1,
        "max von Mises {vm} vs {want}"
    );
}

/// Restrained plate heated uniformly: σ = −E α ΔT / (1 − ν).
#[test]
fn restrained_plate_thermal_stress() {
    if skip() {
        return;
    }
    let (a, t, dt) = (0.1, 0.002, 50.0);
    let mesh = Mesh::grid(4, 4, false, |u, v| [a * u, a * v, 0.0]);
    let mut m = model(
        mesh,
        t,
        vec![
            fix("u0", 1, 1),
            fix("u1", 1, 1),
            fix("v0", 2, 2),
            fix("v1", 2, 2),
            fix("u0", 3, 3),
            Load::Temperature(293.15 + dt),
        ],
        Analysis::Static,
    );
    m.initial_temperature = Some(293.15);
    let r = m.solve().unwrap();
    let want = -E * 23e-6 * dt / (1.0 - NU);
    let sxx = r.stress.iter().map(|s| s.2[0]).sum::<f64>() / r.stress.len() as f64;
    let syy = r.stress.iter().map(|s| s.2[1]).sum::<f64>() / r.stress.len() as f64;
    assert!((sxx / want - 1.0).abs() < 0.01, "{sxx} vs {want}");
    assert!((syy / want - 1.0).abs() < 0.01, "{syy} vs {want}");
}

/// Cantilever strip, first bending frequency (1.875² / 2π) √(EI / ρA L⁴).
#[test]
fn cantilever_first_frequency() {
    if skip() {
        return;
    }
    let (l, b, t) = (0.3, 0.03, 0.003);
    let mesh = Mesh::grid(20, 2, false, |u, v| [l * u, b * v, 0.0]);
    let r = model(mesh, t, vec![fix("u0", 1, 6)], Analysis::Frequency(3))
        .solve()
        .unwrap();
    let i = b * t.powi(3) / 12.0;
    let want = 1.875_104f64.powi(2) / (2.0 * PI) * (E * i / (RHO * b * t * l.powi(4))).sqrt();
    let f = r.eigenvalues[0];
    assert!((f / want - 1.0).abs() < 0.05, "{f} Hz vs {want}");
}

/// Square fin clamped along its root (cantilever plate): first frequency
/// ω a² √(ρ t / D) = 3.4917 (Leissa, Vibration of Plates, NASA SP-160,
/// table 4.53, ν = 0.3; the ν dependence is below 1 %).
#[test]
fn square_fin_first_frequency() {
    if skip() {
        return;
    }
    let (a, t): (f64, f64) = (0.08, 0.002);
    let mesh = Mesh::trapezoid(a, a, 0.0, a, 10, 10);
    let r = model(mesh, t, vec![fix("v0", 1, 6)], Analysis::Frequency(2))
        .solve()
        .unwrap();
    let d = E * t.powi(3) / (12.0 * (1.0 - NU * NU));
    let want = 3.4917 / (2.0 * PI * a * a) * (d / (RHO * t)).sqrt();
    let f = r.eigenvalues[0];
    assert!((f / want - 1.0).abs() < 0.02, "{f} Hz vs {want}");
}

/// Axially compressed cylinder: classical buckling stress
/// E t / (r √(3 (1 − ν²))).
#[test]
fn cylinder_axial_buckling() {
    if skip() {
        return;
    }
    let (r, l, t) = (0.05, 0.1, 0.0005);
    let mesh = Mesh::tube(r, l, 64, 24);
    let ring = mesh.set("v1").to_vec();
    let total = 2.0 * PI * r * t * 1.0e6; // 1 MPa reference
                                          // Consistent nodal loads for quadratic edges: corners 1/6, mid-sides 2/3.
    let n_el = 64.0;
    let per_el = total / n_el;
    let mut loads = vec![fix("v0", 1, 3), fix("v1", 2, 3)];
    // Ring nodes in the set are sorted by number: corners and mid-sides
    // alternate round the circumference.
    for (k, &n) in ring.iter().enumerate() {
        let w = if k % 2 == 0 {
            per_el / 3.0
        } else {
            2.0 * per_el / 3.0
        };
        loads.push(Load::Force {
            node: n,
            dof: 1,
            value: -w,
        });
    }
    let res = model(mesh, t, loads, Analysis::Buckle(2)).solve().unwrap();
    let sigma = res.eigenvalues[0] * 1.0e6;
    let want = E * t / (r * (3.0 * (1.0 - NU * NU)).sqrt());
    assert!((sigma / want - 1.0).abs() < 0.05, "{sigma} vs {want}");
}
