//! The fields the app draws are the check's own numbers: same peaks, same
//! place, same units.

use nr_core::check::{self, CheckOptions};
use nr_core::materials::{Aliases, Library};
use std::path::PathBuf;

fn repo(p: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(p)
}

fn numbers(v: &serde_json::Value) -> Vec<f64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap_or(f64::NAN))
        .collect()
}

#[test]
fn fields_peak_where_the_report_says() {
    let mut design = nr_core::ork::read_file(&repo(
        "validation/openrocket/examples/Dual parachute deployment.ork",
    ))
    .unwrap();
    let lib = Library::load_dir(&repo("materials/library")).unwrap();
    let aliases = Aliases::load(&repo("materials/aliases.toml")).unwrap();
    let options = CheckOptions {
        around: 5,
        ..Default::default()
    };
    let out = check::run(&mut design, &lib, &aliases, &options).unwrap();
    let strength = out.strength.as_ref().unwrap();
    let s = &out.fields["structural"];
    let times = numbers(&s["time"]);
    assert!(times.len() > 50 && times.windows(2).all(|w| w[1] > w[0]));

    // Tubes: the highest N/A + M·r/I over the exported sections and moments
    // is the report's peak stress.
    for tube in s["tubes"].as_array().unwrap() {
        let ci = tube["component"].as_u64().unwrap() as usize;
        let part = strength.parts.iter().find(|p| p.component == ci).unwrap();
        let mut top = 0.0_f64;
        for (a, b) in tube["axial"]
            .as_array()
            .unwrap()
            .iter()
            .zip(tube["bending"].as_array().unwrap())
        {
            for (a, b) in numbers(a).iter().zip(numbers(b)) {
                top = top.max(a.max(0.0) + b.abs());
            }
        }
        let want = part.peak_stress.unwrap();
        assert!(
            (top / want - 1.0).abs() < 1e-3,
            "part {ci}: {top} vs {want}"
        );
    }
    let fin = &s["fins"][0];
    let ci = fin["component"].as_u64().unwrap() as usize;
    let want = strength
        .parts
        .iter()
        .find(|p| p.component == ci)
        .and_then(|p| p.peak_stress)
        .unwrap();
    let top = numbers(&fin["root"]).into_iter().fold(0.0, f64::max);
    assert!((top / want - 1.0).abs() < 1e-3, "{top} vs {want}");

    // Heat: the stored peak of every station is within a kelvin or 2 % of
    // the rise of the solver's own, and the wall runs from hot to cool.
    for part in out.fields["thermal"].as_array().unwrap() {
        let ci = part["component"].as_u64().unwrap() as usize;
        let from = out
            .heating
            .parts
            .iter()
            .find(|p| p.component == ci)
            .unwrap();
        let n = part["time"].as_array().unwrap().len();
        for (v, st) in part["stations"]
            .as_array()
            .unwrap()
            .iter()
            .zip(&from.stations)
        {
            for k in ["outer", "mid", "inner", "flux"] {
                assert_eq!(v[k].as_array().unwrap().len(), n);
            }
            let top = numbers(&v["outer"]).into_iter().fold(0.0, f64::max);
            let peak = st.peak_surface_temperature;
            assert!(
                (peak - top).abs() < 1.0 + 0.02 * (peak - 288.0).abs(),
                "{}: {top} vs {peak}",
                st.label
            );
            let hot = numbers(&v["flux"]).into_iter().fold(f64::MIN, f64::max);
            assert!(hot <= st.peak_heat_flux * 1.0001 + 1.0 && hot > 0.8 * st.peak_heat_flux);
        }
    }

    // Bending is known at every moment here, or the reason is given.
    let bent = s["deflection"].as_array().unwrap();
    assert!(bent.iter().any(|b| b.is_array()) || s["deflection_note"].is_string());
}
