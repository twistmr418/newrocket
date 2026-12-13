//! A rocket built from scratch (no OpenRocket file, no stored flight):
//! starter design, a motor from a thrust-curve file, flown and checked.

use nr_core::check::{run, CheckOptions};
use nr_core::materials::{Aliases, Library};
use nr_core::orkedit::OrkFile;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// AeroTech I211W as ThrustCurve.org lists it (RASP format).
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
fn a_new_rocket_with_a_motor_flies_and_is_checked() {
    let mut f = OrkFile::new_rocket("Scratch");
    let d = f.design().unwrap();
    let mmt = d
        .components
        .iter()
        .find(|c| c.kind == "innertube")
        .unwrap()
        .id
        .clone();
    f.set_motor(&mmt, "AeroTech", "I211W", 0.038, 0.248, Some(10.0))
        .unwrap();
    let dir = std::env::temp_dir().join(format!("nr-scratch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("i211w.eng"), I211W).unwrap();
    let mut d = f.design().unwrap();
    nr_core::motordb::fill_missing(&mut d, std::slice::from_ref(&dir));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(d.simulations.is_empty(), "no stored flight");
    let lib = Library::load_dir(&root().join("materials/library")).unwrap();
    let aliases = Aliases::load(&root().join("materials/aliases.toml")).unwrap();
    let out = run(&mut d, &lib, &aliases, &CheckOptions::default()).unwrap();
    let apogee = d.simulations[out.sim].summary["maxaltitude"];
    // A 1 kg-class 66 mm rocket on an I211: several hundred metres.
    assert!(apogee > 300.0 && apogee < 2000.0, "apogee {apogee}");
    assert!(out.report.parts.len() >= 6);
    // Its own parts are checked: the motor mount's rings carry the thrust.
    assert!(out
        .report
        .parts
        .iter()
        .flat_map(|p| p.checks.iter())
        .any(|c| c.name == "centering ring under thrust"));
}
