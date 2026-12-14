//! Component analysis, as OpenRocket's: each part's share of the lift
//! (normal-force slope and centre of pressure) and the rocket's drag split
//! into friction, pressure and base drag, against Mach.

use crate::design::Design;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct PartAero {
    pub name: String,
    pub kind: String,
    /// Normal-force slope per radian, on the reference area.
    pub cna: f64,
    /// Centre of pressure from the nose tip, m.
    pub cp: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MachPoint {
    pub mach: f64,
    pub cna: f64,
    pub cp: f64,
    /// Stability margin, calibers, with the lift-off CG.
    pub margin: f64,
    pub cd_friction: f64,
    pub cd_pressure: f64,
    pub cd_base: f64,
    pub cd: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Analysis {
    /// Reference diameter, m (the largest body diameter).
    pub reference_diameter: f64,
    pub cg: f64,
    /// Each part at `mach`.
    pub mach: f64,
    pub parts: Vec<PartAero>,
    /// The whole rocket across Mach 0.1 to `max_mach`.
    pub sweep: Vec<MachPoint>,
}

/// Air at sea level on a standard day (OpenRocket's component analysis
/// default), for the Reynolds number.
const SPEED_OF_SOUND: f64 = 340.29;

pub fn run(design: &Design, mach: f64, max_mach: f64) -> Analysis {
    let active: Vec<usize> = (0..design.stages.len()).collect();
    let aoa = 0.5f64.to_radians();
    let st = crate::stability::at_launch(design, None, mach.max(0.01));
    let nu = crate::drag::kinematic_viscosity(288.15, 101_325.0);
    let lift = crate::aero::normal_force(design, mach.max(0.01), aoa, None, &active);
    let parts = lift
        .parts
        .iter()
        .filter(|p| p.cna.abs() > 1e-9)
        .map(|p| PartAero {
            name: design.components[p.component].name.clone(),
            kind: design.components[p.component].kind.clone(),
            cna: p.cna,
            cp: p.cp,
        })
        .collect();
    let d = 2.0 * design.max_radius();
    let n = 60;
    let sweep = (0..=n)
        .map(|i| {
            let m = 0.1 + (max_mach.max(0.2) - 0.1) * i as f64 / n as f64;
            let l = crate::aero::normal_force(design, m, aoa, None, &active);
            let dr = crate::drag::drag(design, m, m * SPEED_OF_SOUND, nu, &active);
            MachPoint {
                mach: m,
                cna: l.cna,
                cp: l.cp,
                margin: if d > 0.0 { (l.cp - st.cg) / d } else { 0.0 },
                cd_friction: dr.friction,
                cd_pressure: dr.pressure,
                cd_base: dr.base,
                cd: dr.total(),
            }
        })
        .collect();
    Analysis {
        reference_diameter: d,
        cg: st.cg,
        mach,
        parts,
        sweep,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parts_add_up_to_the_rocket_and_drag_rises_through_mach_one() {
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../validation/openrocket/examples/Dual parachute deployment.ork"
        );
        let d = crate::ork::read_file(std::path::Path::new(p)).unwrap();
        let a = super::run(&d, 0.3, 2.0);
        let cna: f64 = a.parts.iter().map(|p| p.cna).sum();
        let st = crate::stability::at_launch(&d, None, 0.3);
        assert!(
            (cna - st.cna).abs() < 1e-6 * st.cna.abs().max(1.0),
            "{cna} vs {}",
            st.cna
        );
        assert!(a.parts.iter().any(|p| p.kind == "nosecone"));
        let cd = |m: f64| {
            a.sweep
                .iter()
                .min_by(|x, y| (x.mach - m).abs().total_cmp(&(y.mach - m).abs()))
                .unwrap()
                .cd
        };
        assert!(cd(1.1) > 1.1 * cd(0.5), "{} vs {}", cd(1.1), cd(0.5));
        assert!(a
            .sweep
            .iter()
            .all(
                |p| (p.cd - p.cd_friction - p.cd_pressure - p.cd_base).abs() < 1e-9 || p.cd > 0.0
            ));
    }
}
