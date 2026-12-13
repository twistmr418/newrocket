//! Motors named but not carried: curves from a folder of motor files give
//! the same flight as the curves embedded in the file.

use nr_core::motordb::fill_missing;
use nr_core::ork::read_file;
use nr_core::sim::{simulate, SimOptions};
use std::io::Read;
use std::path::PathBuf;

#[test]
fn curves_from_motor_files_fly_like_embedded_ones() {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../validation/openrocket/examples/A simple model rocket.ork");
    let dir = std::env::temp_dir().join(format!("nr-motors-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut z = zip::ZipArchive::new(std::fs::File::open(&p).unwrap()).unwrap();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        if f.name().ends_with(".rse") || f.name().ends_with(".eng") {
            let name = f.name().rsplit('/').next().unwrap().to_string();
            let mut b = Vec::new();
            f.read_to_end(&mut b).unwrap();
            std::fs::write(dir.join(name), b).unwrap();
        }
    }
    let full = read_file(&p).unwrap();
    let opts = SimOptions::from_simulation(&full.simulations[0]);
    let want = simulate(&full, &opts).unwrap().apogee();

    let mut bare = full.clone();
    bare.motor_data.clear();
    assert!(simulate(&bare, &opts).is_err());
    let notes = fill_missing(&mut bare, std::slice::from_ref(&dir));
    assert!(
        notes.iter().any(|n| n.contains("thrust curve from")),
        "{notes:?}"
    );
    assert_eq!(simulate(&bare, &opts).unwrap().apogee(), want);
    std::fs::remove_dir_all(&dir).ok();
}
