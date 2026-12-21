//! Tube fins: reading, building, editing, loads and the wall check.

use nr_core::check::{run, CheckOptions};
use nr_core::design::{touching_tube_radius, Design, Geometry};
use nr_core::materials::{Aliases, Library};
use nr_core::orkedit::OrkFile;

fn tubes(d: &Design) -> (u32, f64, f64) {
    d.components
        .iter()
        .find_map(|c| match c.geometry {
            Geometry::TubeFinSet {
                count,
                outer_radius,
                roll,
                ..
            } => Some((count, outer_radius, roll)),
            _ => None,
        })
        .expect("tube fins")
}

/// A starter rocket whose flat fins are swapped for tube fins.
fn rocket(keep_flat: bool) -> (OrkFile, String, f64) {
    let mut f = OrkFile::new_rocket("Tubes");
    let d = f.design().unwrap();
    let flat = d
        .components
        .iter()
        .find(|c| c.kind == "trapezoidfinset")
        .unwrap();
    let body = &d.components[flat.parent.unwrap()];
    let Geometry::Tube { outer_radius, .. } = body.geometry else {
        panic!()
    };
    if !keep_flat {
        f.remove_part(&flat.id).unwrap();
    }
    let id = f.add_part(&body.id, "tubefinset", None).unwrap();
    (f, id, outer_radius)
}

#[test]
fn automatic_tubes_touch() {
    // Six tubes round a body of their own size touch; eight must be smaller.
    assert!((touching_tube_radius(0.02, 6) - 0.02).abs() < 1e-12);
    let r = touching_tube_radius(0.02, 8);
    let between_axes = 2.0 * (0.02 + r) * (std::f64::consts::PI / 8.0).sin();
    assert!((between_axes - 2.0 * r).abs() < 1e-12);
    assert_eq!(touching_tube_radius(0.02, 2), 0.02);
}

#[test]
fn edits_reach_the_design() {
    let (mut f, id, body) = rocket(false);
    assert!((tubes(&f.design().unwrap()).1 - body).abs() < 1e-9);
    f.set(&id, "fincount", "8").unwrap();
    f.set(&id, "angleoffset", "30").unwrap();
    let (n, r, roll) = tubes(&f.design().unwrap());
    assert_eq!(n, 8);
    assert!((r - touching_tube_radius(body, 8)).abs() < 1e-9);
    assert!((roll.to_degrees() - 30.0).abs() < 1e-9);
    // OpenRocket reads <rotation> after <angleoffset>, so both must change.
    assert_eq!(f.child_text(&id, "rotation").as_deref(), Some("30"));
    f.set(&id, "radius", "0.011").unwrap();
    assert!((tubes(&f.design().unwrap()).1 - 0.011).abs() < 1e-12);
    f.set(&id, "radius", "auto").unwrap();
    assert!((tubes(&f.design().unwrap()).1 - r).abs() < 1e-9);
    assert!(f.set(&id, "fincount", "9").is_err());
    assert!(f.set(&id, "radius", "0").is_err());
}

fn repo(p: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(p)
}

const I211W: &str = "; AeroTech I211W
I211W 38 248 6-8-10-12-14 0.2513 0.455 AeroTech
0.044 257.3
0.134 295.5
0.226 296.1
0.318 298.2
0.408 295.1
0.499 287.7
0.591 282.6
0.682 272.9
0.773 267.0
0.864 257.6
0.955 250.5
1.047 238.6
1.138 228.6
1.228 215.1
1.320 198.0
1.411 180.6
1.502 161.3
1.593 146.7
1.684 134.5
1.776 101.2
1.867 52.69
1.957 35.46
2.049 24.32
2.141 11.16
2.232 4.587
2.324 0.0
;
";

#[test]
fn tube_walls_are_checked() {
    let lib = Library::load_dir(&repo("materials/library")).unwrap();
    let aliases = Aliases::load(&repo("materials/aliases.toml")).unwrap();
    let dir = std::env::temp_dir().join(format!("nr-tubes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("i211w.eng"), I211W).unwrap();
    let mut forces = Vec::new();
    for keep_flat in [false, true] {
        let (mut f, id, _) = rocket(keep_flat);
        let mmt = f
            .design()
            .unwrap()
            .components
            .iter()
            .find(|c| c.kind == "innertube")
            .unwrap()
            .id
            .clone();
        f.set_motor(&mmt, "AeroTech", "I211W", 0.038, 0.248, Some(10.0))
            .unwrap();
        let mut d = f.design().unwrap();
        nr_core::motordb::fill_missing(&mut d, std::slice::from_ref(&dir));
        let out = run(&mut d, &lib, &aliases, &CheckOptions::default()).unwrap();
        let ci = d.components.iter().position(|c| c.id == id).unwrap();
        let loads =
            nr_core::loads::analyse(&d, out.sim, &nr_core::loads::LoadOptions::default()).unwrap();
        assert!(loads.warnings.iter().all(|w| !w.contains("tube fins")));
        let peak = loads
            .samples
            .iter()
            .flat_map(|s| &s.fins)
            .filter(|l| l.component == ci)
            .map(|l| l.force_per_fin)
            .fold(0.0, f64::max);
        assert!(peak > 0.0);
        forces.push(peak);
        let names: Vec<_> = out
            .report
            .parts
            .iter()
            .filter(|p| p.name == "Tube fins")
            .flat_map(|p| p.checks.iter().map(|c| c.name.clone()))
            .collect();
        assert!(
            names.iter().any(|n| n == "tube fin wall bending"),
            "{names:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
    // With flat fins as well, they take part of the lift.
    assert!(forces[1] < forces[0], "{forces:?}");
}

#[test]
fn wall_stress_formula() {
    // 10 N on a 20 mm mean-radius tube, 100 mm long, 1 mm wall:
    // M = 0.5542 · 10 · 0.02 = 0.1108 N·m; σ = 6 M / (L t²) = 6.65 MPa.
    let s = nr_core::strength::tube_fin_stress(
        10.0,
        0.0205,
        0.001,
        0.1,
        nr_core::strength::tube_fin_moment_factor(6, false),
    );
    assert!((s / 6.65e6 - 1.0).abs() < 0.002, "{s}");
}
