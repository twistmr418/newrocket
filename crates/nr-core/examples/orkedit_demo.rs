//! Edit a design and save it: `cargo run --example orkedit_demo in.ork out.ork`.
use nr_core::orkedit::OrkFile;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut f = OrkFile::open_path(std::path::Path::new(&a[0])).unwrap();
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
    std::fs::write(&a[1], f.to_bytes()).unwrap();
    let d2 = f.design().unwrap();
    let m = nr_core::sim::structure_mass(&d2, &(0..d2.stages.len()).collect::<Vec<_>>());
    println!("ours: mass {:.4} kg cg {:.4} m", m.mass, m.cg);
}
