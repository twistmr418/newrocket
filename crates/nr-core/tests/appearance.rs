//! Paint and decals: read as OpenRocket writes them, written back, and
//! carried over from RockSim colours.

use nr_core::design::{Appearance, Decal};
use nr_core::orkedit::OrkFile;
use std::path::Path;

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

#[test]
fn openrocket_paint_and_decals_are_read() {
    let f = OrkFile::open_path(
        &root().join("validation/openrocket/examples/A simple model rocket.ork"),
    )
    .unwrap();
    let d = f.design().unwrap();
    let tube = d.components.iter().find(|c| c.kind == "bodytube").unwrap();
    let a = tube.appearance.as_ref().unwrap();
    assert_eq!(a.paint, [212, 185, 145, 255]);
    let decal = a.decal.as_ref().unwrap();
    assert_eq!(decal.image, "decals/BodyStripe.png");
    assert_eq!(decal.edge, "CLAMP");
    assert_eq!(decal.offset, [0.0, -0.2]);
    assert_eq!(decal.scale, [1.0, 10.0]);
    assert!(f
        .entry(&decal.image)
        .is_some_and(|b| b.starts_with(b"\x89PNG")));
}

#[test]
fn appearance_is_written_and_read_back() {
    let mut f = OrkFile::new_rocket("Paint test");
    let d = f.design().unwrap();
    let nose = d
        .components
        .iter()
        .find(|c| c.kind == "nosecone")
        .unwrap()
        .id
        .clone();
    // The starter is plain XML: adding an image makes it a zip archive.
    f.add_entry("decals/logo.png", b"\x89PNG fake".to_vec());
    let a = Appearance {
        paint: [242, 85, 29, 255],
        shine: 0.8,
        decal: Some(Decal {
            image: "decals/logo.png".into(),
            rotation: 0.5,
            edge: "STICKER".into(),
            center: [0.5, 0.5],
            offset: [-0.25, -0.1],
            scale: [2.0, 4.0],
        }),
    };
    f.set_appearance(&nose, &a).unwrap();
    let again = OrkFile::open(&f.to_bytes()).unwrap();
    let back = again.design().unwrap();
    let got = back
        .components
        .iter()
        .find(|c| c.id == nose)
        .unwrap()
        .appearance
        .clone();
    assert_eq!(got.as_ref(), Some(&a));
    assert_eq!(again.entry("decals/logo.png"), Some(&b"\x89PNG fake"[..]));
    let mut bad = a.clone();
    bad.decal.as_mut().unwrap().edge = "WRAP".into();
    assert!(f.set_appearance(&nose, &bad).is_err());
    f.unset_appearance(&nose).unwrap();
    assert!(f
        .design()
        .unwrap()
        .components
        .iter()
        .find(|c| c.id == nose)
        .unwrap()
        .appearance
        .is_none());
}

#[test]
fn rocksim_colours_become_paint() {
    let rkt =
        std::fs::read_to_string(root().join("validation/rocksim/rocksimTestRocket1.rkt")).unwrap();
    let d = nr_core::rocksim::read(&rkt).unwrap();
    let painted = d
        .components
        .iter()
        .filter(|c| c.appearance.is_some())
        .count();
    assert!(painted > 3, "{painted}");
    let mount = d.components.iter().find(|c| c.kind == "innertube").unwrap();
    assert_eq!(mount.appearance.as_ref().unwrap().paint, [0, 0, 250, 255]);
}
