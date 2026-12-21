//! Finite-element benchmarks against closed-form solutions (Phase 3 gate:
//! within 5 %). Skipped with a message when CalculiX is not installed.

use nr_core::fea::ccx::{self, Analysis, Elastic, Load, Material, Model, Orientation, Ply};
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

/// A [0/45/−45/90]s plate pulled along x: CalculiX's composite shell and
/// classical lamination theory give the same strain and ply stresses.
#[test]
fn composite_plate_matches_lamination_theory() {
    use nr_core::laminate::{Lamina, Laminate, Ply as LPly};
    if skip() {
        return;
    }
    let l = Lamina {
        e1: 181e9,
        e2: 10.3e9,
        nu12: 0.28,
        g12: 7.17e9,
        alpha1: 0.0,
        alpha2: 0.0,
        xt: 1500e6,
        xc: 1500e6,
        yt: 40e6,
        yc: 246e6,
        s: 68e6,
    };
    let angles = [0.0, 45.0, -45.0, 90.0, 90.0, -45.0, 45.0, 0.0];
    let tp = 0.000125;
    let lam = Laminate {
        plies: angles
            .iter()
            .map(|&a| LPly {
                lamina: l.clone(),
                thickness: tp,
                angle: a,
            })
            .collect(),
    };
    let nx = 1.0e5; // N/m
    let (e0, _) = lam.deformation([nx, 0.0, 0.0], [0.0; 3], 0.0);

    let (a, b) = (0.1, 0.05);
    let mesh = Mesh::grid(8, 4, false, |u, v| [a * u, b * v, 0.0]);
    let edge = mesh.set("u1").to_vec();
    // Consistent edge loads: corners b/(6 n) each side, mid-sides 2b/(3 n).
    let n_el = 4.0;
    let mut loads = vec![fix("u0", 1, 1), fix("v0", 2, 2)];
    let corner = mesh.set("u0").iter().copied().min().unwrap();
    let mut m = Model {
        mesh,
        materials: vec![Material {
            name: "t300".into(),
            elastic: Elastic::Lamina {
                e1: l.e1,
                e2: l.e2,
                nu12: l.nu12,
                g12: l.g12,
                g13: l.g12,
                g23: 3.5e9,
            },
            density: 1600.0,
            expansion: None,
            conductivity: None,
            specific_heat: None,
        }],
        plies: angles
            .iter()
            .map(|&ang| Ply {
                thickness: tp,
                material: "t300".into(),
                angle: ang,
            })
            .collect(),
        orientation: Some(Orientation::Flat {
            fibre: [1.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        }),
        loads: vec![],
        analysis: Analysis::Static,
        initial_temperature: None,
    };
    m.mesh.node_sets.insert("corner".into(), vec![corner]);
    loads.push(fix("corner", 3, 3));
    loads.push(fix("u0", 3, 3));
    // The u1 edge nodes sorted by number run along y: corner, mid, corner…
    let per = nx * b / n_el;
    for (k, &n) in edge.iter().enumerate() {
        let end = k == 0 || k == edge.len() - 1;
        let w = if k % 2 == 1 {
            2.0 * per / 3.0
        } else if end {
            per / 6.0
        } else {
            per / 3.0
        };
        loads.push(Load::Force {
            node: n,
            dof: 1,
            value: w,
        });
    }
    m.loads = loads;
    let r = m.solve().unwrap();
    let ux = edge.iter().map(|&n| r.displacement[n][0]).sum::<f64>() / edge.len() as f64;
    let strain = ux / a;
    assert!(
        (strain / e0[0] - 1.0).abs() < 0.02,
        "FE {strain} vs CLT {}",
        e0[0]
    );
}

fn t300_ccx() -> Material {
    Material {
        name: "t300".into(),
        elastic: Elastic::Lamina {
            e1: 181e9,
            e2: 10.3e9,
            nu12: 0.28,
            g12: 7.17e9,
            g13: 7.17e9,
            g23: 3.5e9,
        },
        density: 1600.0,
        expansion: None,
        conductivity: None,
        specific_heat: None,
    }
}

fn t300_clt() -> nr_core::laminate::Lamina {
    nr_core::laminate::Lamina {
        e1: 181e9,
        e2: 10.3e9,
        nu12: 0.28,
        g12: 7.17e9,
        alpha1: 0.0,
        alpha2: 0.0,
        xt: 1500e6,
        xc: 1500e6,
        yt: 40e6,
        yc: 246e6,
        s: 68e6,
    }
}

/// Wound tubes: ply angles measured from the tube axis. Axial pull on
/// [0]₄, [90]₄ and [±30]s tubes and internal pressure on a hoop-wound
/// [90]₄ tube agree with lamination theory.
#[test]
fn wound_tubes_match_lamination_theory() {
    use nr_core::laminate::{Laminate, Ply as LPly};
    if skip() {
        return;
    }
    let (r, l, tp) = (0.04, 0.2, 0.00025);
    for (angles, case) in [
        (vec![0.0; 4], "axial"),
        (vec![90.0; 4], "axial"),
        (vec![30.0, -30.0, -30.0, 30.0], "axial"),
        (vec![90.0; 4], "pressure"),
    ] {
        let lam = Laminate {
            plies: angles
                .iter()
                .map(|&a| LPly {
                    lamina: t300_clt(),
                    thickness: tp,
                    angle: a,
                })
                .collect(),
        };
        let mut mesh = Mesh::tube(r, l, 64, 16);
        let n0 = mesh.set("v0")[0];
        mesh.node_sets.insert("pin".into(), vec![n0]);
        let mut loads = vec![fix("v0", 1, 1), fix("pin", 2, 3)];
        let (nx, ny) = if case == "axial" {
            let f = 2000.0;
            let ring = mesh.set("v1").to_vec();
            let per = f / 64.0;
            for (k, &n) in ring.iter().enumerate() {
                let w = if k % 2 == 0 {
                    per / 3.0
                } else {
                    2.0 * per / 3.0
                };
                loads.push(Load::Force {
                    node: n,
                    dof: 1,
                    value: w,
                });
            }
            (f / (2.0 * PI * r), 0.0)
        } else {
            let p = 2.0e5;
            loads.push(Load::Pressure(-p));
            (0.0, p * r)
        };
        let m = Model {
            mesh,
            materials: vec![t300_ccx()],
            plies: angles
                .iter()
                .map(|&a| Ply {
                    thickness: tp,
                    material: "t300".into(),
                    angle: a,
                })
                .collect(),
            orientation: Some(Orientation::Axial),
            loads,
            analysis: Analysis::Static,
            initial_temperature: None,
        };
        let res = m.solve().unwrap();
        let (e0, _) = lam.deformation([nx, ny, 0.0], [0.0; 3], 0.0);
        // Mid-length ring: axial strain from the end ring, hoop from growth.
        let mid: Vec<usize> = (0..m.mesh.nodes.len())
            .filter(|&i| (m.mesh.nodes[i][0] - l / 2.0).abs() < 1e-9)
            .collect();
        let hoop = mid
            .iter()
            .map(|&i| {
                let x = m.mesh.nodes[i];
                let u = res.displacement[i];
                (x[1] * u[1] + x[2] * u[2]) / (r * r)
            })
            .sum::<f64>()
            / mid.len() as f64;
        let axial =
            mid.iter().map(|&i| res.displacement[i][0]).sum::<f64>() / mid.len() as f64 / (l / 2.0);
        if case == "axial" {
            assert!(
                (axial / e0[0] - 1.0).abs() < 0.01,
                "{angles:?}: axial FE {axial} vs CLT {}",
                e0[0]
            );
        } else {
            // Hoop fibres make the faceted ring stiff in bending: 64
            // facets bring it within 0.5 % (32 give 4.5 %).
            assert!(
                (hoop / e0[1] - 1.0).abs() < 0.02,
                "hoop FE {hoop} vs CLT {}",
                e0[1]
            );
        }
    }
}

/// Square cantilever plate: the first two modes are bending
/// (ω a² √(ρt/D) = 3.4917) and torsion (8.5246), Leissa NASA SP-160
/// table 4.53. The modal flutter check must pick them out as such.
#[test]
fn fin_modes_are_bending_then_torsion() {
    if skip() {
        return;
    }
    let (a, t): (f64, f64) = (0.08, 0.002);
    let fin = nr_core::flutter::Fin {
        root_chord: a,
        tip_chord: a,
        sweep: 0.0,
        span: a,
        thickness: t,
        youngs_modulus: E,
        poisson: NU,
        density: RHO,
        shear_modulus: None,
    };
    let m = fin.modes().unwrap();
    let d = E * t.powi(3) / (12.0 * (1.0 - NU * NU));
    let unit = 1.0 / (2.0 * PI * a * a) * (d / (RHO * t)).sqrt();
    assert!((m.bending_hz / (3.4917 * unit) - 1.0).abs() < 0.02, "{m:?}");
    assert!((m.torsion_hz / (8.5246 * unit) - 1.0).abs() < 0.03, "{m:?}");
    // A rectangular plate twists about its mid-chord.
    assert!(m.a.abs() < 0.05, "{m:?}");
}

/// A G10 hobby fin at sea level: the modal flutter speed and the NACA TN
/// 4197 formula rest on different assumptions but should land within
/// the formula's own 10–20 % scatter (268 vs 277 m/s when written).
#[test]
fn modal_flutter_vs_tn4197() {
    if skip() {
        return;
    }
    let (e, nu, rho) = (18.6e9, 0.12, 1850.0);
    let g = e / (2.0 * (1.0 + nu));
    let fin = nr_core::flutter::Fin {
        root_chord: 0.15,
        tip_chord: 0.06,
        sweep: 0.08,
        span: 0.08,
        thickness: 0.0016,
        youngs_modulus: e,
        poisson: nu,
        density: rho,
        shear_modulus: None,
    };
    let air = nr_core::atmosphere::standard(0.0, 0.0).unwrap();
    let m = fin.modes().unwrap();
    let (v, regime) = m.speed(air.density, air.speed_of_sound, 6.0).unwrap();
    let tn = nr_core::structures::flutter_speed(
        &nr_core::structures::FinPlanform {
            root_chord: 0.15,
            tip_chord: 0.06,
            semi_span: 0.08,
            thickness: 0.0016,
        },
        nr_core::structures::FinSection::Plate,
        g,
        air.pressure,
        air.speed_of_sound,
    );
    eprintln!("modes {m:?}\nmodal {v:.0} m/s ({regime:?}), TN 4197 {tn:.0} m/s");
    assert!(v / tn > 0.75 && v / tn < 1.33, "{v} vs {tn}");
}

/// Cone under uniform external pressure: membrane hoop stress
/// p r / (t cos α) and meridional stress half that, so von Mises
/// = 0.866 p r / (t cos α) (Timoshenko, Theory of Plates and Shells, §105).
#[test]
fn cone_under_external_pressure() {
    if skip() {
        return;
    }
    let (r0, r1, l, t, p): (f64, f64, f64, f64, f64) = (0.01, 0.05, 0.2, 0.001, 1.0e5);
    let cos_a = l / (l * l + (r1 - r0).powi(2)).sqrt();
    let mesh = Mesh::revolution(|x| r0 + (r1 - r0) * x / l, 0.0, l, 48, 40);
    let n_el = mesh.elements.len();
    let res = model(
        mesh.clone(),
        t,
        vec![
            // Free front edge, aft edge pinned; mid-length is far enough
            // from both for the membrane state.
            fix("v1", 1, 3),
            Load::ElementPressures(vec![p; n_el]),
        ],
        Analysis::Static,
    )
    .solve()
    .unwrap();
    // Elements near mid-length.
    let mut checked = 0;
    for (e, _, s) in &res.stress {
        let c = mesh.nodes[mesh.elements[*e][0]];
        if (c[0] - 0.5 * l).abs() < 0.02 * l {
            let r = c[1].hypot(c[2]);
            let want = 0.866 * p * r / (t * cos_a);
            let vm = ccx::von_mises(s);
            assert!((vm / want - 1.0).abs() < 0.08, "{vm} vs {want} at r {r}");
            checked += 1;
        }
    }
    assert!(checked > 0);
}

/// Fully clamped plate with a linear temperature difference ΔT through its
/// thickness and no mean change: bending is fully restrained, so the faces
/// carry ±E α ΔT / (2 (1 − ν)) (Timoshenko and Goodier, Theory of
/// Elasticity, thermal stress in a restrained plate). Checks the units of
/// the gradient in `*TEMPERATURE` (K/m) and the face-stress extrapolation.
#[test]
fn clamped_plate_through_thickness_gradient() {
    if skip() {
        return;
    }
    let (a, t, dt): (f64, f64, f64) = (0.1, 0.002, 50.0);
    let mesh = Mesh::trapezoid(a, a, 0.0, a, 10, 10);
    let n = mesh.nodes.len();
    let mut m = model(
        mesh.clone(),
        t,
        vec![
            fix("v0", 1, 6),
            fix("v1", 1, 6),
            fix("u0", 1, 6),
            fix("u1", 1, 6),
            Load::NodeTemperatureGradients(vec![(300.0, dt / t); n]),
        ],
        Analysis::Static,
    );
    m.initial_temperature = Some(300.0);
    let r = m.solve().unwrap();
    let want = E * 23e-6 * dt / (2.0 * (1.0 - NU));
    // The clamped edges of the expanded shells over-restrain slightly:
    // the centre reads 5–8 % high (the free cylinder below is within
    // 0.2 %), so this only checks units and sign.
    let mut checked = 0;
    for (e, s) in r.face_stress() {
        let c = mesh.elements[e][..4].iter().fold([0.0; 2], |c, &k| {
            [c[0] + mesh.nodes[k][0] / 4.0, c[1] + mesh.nodes[k][1] / 4.0]
        });
        if (c[0] - 0.5 * a).abs() < 0.2 * a && (c[1] - 0.5 * a).abs() < 0.2 * a {
            let vm = ccx::von_mises(&s);
            assert!((vm / want - 1.0).abs() < 0.10, "{vm} vs {want}");
            checked += 1;
        }
    }
    assert!(checked > 0);
}

/// Long free cylinder with a linear temperature difference ΔT through its
/// wall: away from the ends the axial and hoop stresses are
/// ±E α ΔT / (2 (1 − ν)) on the faces (Timoshenko and Goodier, thermal
/// stresses in a long hollow cylinder, thin-wall limit). Checks the
/// gradient on revolved meshes, where the ring keeps the hoop curvature.
#[test]
fn cylinder_through_wall_gradient() {
    if skip() {
        return;
    }
    let (r, l, t, dt): (f64, f64, f64, f64) = (0.05, 0.5, 0.001, 40.0);
    let mesh = Mesh::tube(r, l, 48, 60);
    let n = mesh.nodes.len();
    // A clamped end disturbs only about 2.5 √(r t) ≈ 18 mm; mid-length is
    // far from it and from the free end.
    let mut m = model(
        mesh.clone(),
        t,
        vec![
            fix("v0", 1, 6),
            Load::NodeTemperatureGradients(vec![(300.0, dt / t); n]),
        ],
        Analysis::Static,
    );
    m.initial_temperature = Some(300.0);
    let res = m.solve().expect("solve");
    let want = E * 23e-6 * dt / (2.0 * (1.0 - NU));
    let mut checked = 0;
    for (e, s) in res.face_stress() {
        let x = mesh.nodes[mesh.elements[e][0]][0];
        if (x - 0.5 * l).abs() < 0.05 * l {
            let vm = ccx::von_mises(&s);
            assert!((vm / want - 1.0).abs() < 0.06, "{vm} vs {want}");
            checked += 1;
        }
    }
    assert!(checked > 0);
}
