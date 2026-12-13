//! Designs edited and saved by `orkedit` open in OpenRocket 23.09, and it
//! computes the same structure mass and CG as we do for them
//! (validation/openrocket/edited_mass_2309.csv).

use nr_core::orkedit::OrkFile;
use std::path::PathBuf;

/// The edit `examples/orkedit_demo.rs` makes.
fn edit(f: &mut OrkFile) {
    let d = f.design().unwrap();
    let fins = d
        .components
        .iter()
        .find(|c| c.kind.ends_with("finset"))
        .unwrap();
    let tube = d.components.iter().find(|c| c.kind == "bodytube").unwrap();
    f.set(&fins.id, "fincount", "4").unwrap();
    f.set(&fins.id, "height", "0.1").unwrap();
    f.set_material(&fins.id, "Aluminium 6061-T6", Some(2700.0))
        .unwrap();
    f.set(&tube.id, "length", &(tube.length + 0.1).to_string())
        .unwrap();
}

#[test]
fn edited_designs_match_openrocket() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../validation/openrocket");
    let table = std::fs::read_to_string(root.join("edited_mass_2309.csv")).unwrap();
    let mut n = 0;
    for line in table.lines().filter(|l| !l.starts_with('#')).skip(1) {
        let v: Vec<&str> = line.split(',').collect();
        let (mass, cg): (f64, f64) = (v[1].parse().unwrap(), v[2].parse().unwrap());
        let mut f = OrkFile::open_path(&root.join(format!("or2309/{}.ork", v[0]))).unwrap();
        edit(&mut f);
        // Through the saved bytes, as OpenRocket read them.
        let d = nr_core::ork::read_bytes(&f.to_bytes()).unwrap();
        let m = nr_core::sim::structure_mass(&d, &(0..d.stages.len()).collect::<Vec<_>>());
        assert!(
            (m.mass / mass - 1.0).abs() < 1e-3,
            "{}: {} vs {mass}",
            v[0],
            m.mass
        );
        assert!((m.cg - cg).abs() < 0.003, "{}: CG {} vs {cg}", v[0], m.cg);
        n += 1;
    }
    assert_eq!(n, 4);
}
