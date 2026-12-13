#[test]
fn dbg() {
    for f in ["3D_printable_nose_cone_and_fins", "Deployable_payload"] {
        let d = nr_core::ork::read_file(std::path::Path::new(&format!(
            "../../validation/openrocket/or2309/{f}.ork"
        )))
        .unwrap();
        for (k, m) in &d.motor_data {
            println!(
                "{f} data {k} {} {} burn {:.2} I {:.2}",
                m.manufacturer,
                m.designation,
                m.burn_time(),
                m.total_impulse()
            );
        }
        for mm in &d.motor_mounts {
            for (c, m) in &mm.motors {
                println!(
                    "  cfg {c} {} {} {:?} -> {:?}",
                    m.manufacturer,
                    m.designation,
                    m.digest,
                    d.motor_for(m).map(|x| x.designation.clone())
                );
            }
        }
        for s in &d.simulations {
            println!("  sim {} cfg {:?}", s.name, s.motor_config);
        }
    }
}
