//! Physical sanity checks of the heating analysis on every OpenRocket
//! example: no surface may get hotter than the hottest total temperature
//! of the flight or colder than the coldest air, inner faces never exceed
//! their surface, and a faster flight heats the same rocket more.

use nr_core::heating::{analyse, HeatingOptions};
use nr_core::materials::{Aliases, Library};
use nr_core::ork::read_file;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn heating_is_physically_bounded_on_all_examples() {
    let lib = Library::load_dir(&root().join("materials/library")).unwrap();
    let aliases = Aliases::load(&root().join("materials/aliases.toml")).unwrap();
    let mut analysed = 0;
    for e in std::fs::read_dir(root().join("validation/openrocket/examples")).unwrap() {
        let path = e.unwrap().path();
        let d = read_file(&path).unwrap();
        for (si, sim) in d.simulations.iter().enumerate() {
            let Some(b) = sim.branches.first().filter(|b| !b.is_empty()) else {
                continue;
            };
            let t = b.column("air_temperature").unwrap();
            let m = b.column("mach_number").unwrap();
            let t_max = t
                .iter()
                .zip(m)
                .filter(|(a, b)| a.is_finite() && b.is_finite())
                .map(|(a, b)| a * (1.0 + 0.2 * b * b))
                .fold(0.0, f64::max);
            let t_min = t
                .iter()
                .copied()
                .filter(|v| v.is_finite())
                .fold(f64::MAX, f64::min);
            let r = analyse(&d, si, &lib, &aliases, &HeatingOptions::default()).unwrap();
            for p in r.parts.iter().filter(|p| p.skipped.is_none()) {
                for s in &p.stations {
                    analysed += 1;
                    let ctx = format!(
                        "{} / {} / {} / {}",
                        path.display(),
                        sim.name,
                        p.name,
                        s.label
                    );
                    assert!(
                        s.peak_surface_temperature <= t_max + 0.5,
                        "{ctx}: {} > total temperature {t_max}",
                        s.peak_surface_temperature
                    );
                    assert!(
                        s.peak_surface_temperature >= t_min - 0.5,
                        "{ctx}: below coldest air"
                    );
                    assert!(
                        s.peak_inner_temperature <= s.peak_surface_temperature + 0.5,
                        "{ctx}: inner hotter than surface"
                    );
                }
            }
        }
    }
    assert!(analysed > 1000, "only {analysed} stations analysed");
}

#[test]
fn faster_flight_heats_more() {
    let lib = Library::load_dir(&root().join("materials/library")).unwrap();
    let aliases = Aliases::load(&root().join("materials/aliases.toml")).unwrap();
    let d = read_file(&root().join("validation/openrocket/examples/Dual parachute deployment.ork"))
        .unwrap();
    let peak_nose = |sim: usize| {
        let r = analyse(&d, sim, &lib, &aliases, &HeatingOptions::default()).unwrap();
        r.parts
            .iter()
            .find(|p| p.kind == "nosecone")
            .unwrap()
            .peak_surface()
            .unwrap()
            .0
    };
    let mach = |sim: usize| d.simulations[sim].summary["maxmach"];
    let (slow, fast) = if mach(0) < mach(2) { (0, 2) } else { (2, 0) };
    assert!(mach(fast) > mach(slow) + 0.1);
    assert!(peak_nose(fast) > peak_nose(slow) + 1.0);
}
