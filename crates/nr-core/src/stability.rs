//! Mass, CG, CP and static margin of a design on the pad: what a designer
//! watches while editing.

use crate::aero;
use crate::design::Design;
use crate::sim::{structure_mass, MassProps};

#[derive(Debug, Clone, serde::Serialize)]
pub struct Stability {
    /// Lift-off mass with motors, kg (structure only when no motor).
    pub mass: f64,
    /// Structure mass, kg.
    pub structure_mass: f64,
    /// CG from the nose tip, m.
    pub cg: f64,
    /// CP from the nose tip, m.
    pub cp: f64,
    /// Normal-force slope, per radian, on the maximum body cross-section.
    pub cna: f64,
    /// (CP − CG) / maximum diameter; OpenRocket's "stability" in calibers.
    pub margin_calibers: f64,
    /// Motors counted in the mass, as "Manufacturer Designation".
    pub motors: Vec<String>,
}

/// Stability of every stage together at lift-off, for flight
/// configuration `config` (the design's default when `None`), at `mach`
/// and a small angle of attack.
pub fn at_launch(design: &Design, config: Option<&str>, mach: f64) -> Stability {
    let active: Vec<usize> = (0..design.stages.len()).collect();
    let structure = structure_mass(design, &active);
    let config = config.or(design.default_config.as_deref());
    let mut parts = vec![structure];
    let mut motors = Vec::new();
    for m in &design.motor_mounts {
        let Some(mm) = config.and_then(|c| m.motors.get(c)) else {
            continue;
        };
        let Some(curve) = design.motor_for(mm) else {
            continue;
        };
        let c = &design.components[m.component];
        let count = m.count as f64 * design.copies(m.component);
        let x = c.x + c.length + m.overhang - curve.length;
        parts.push(MassProps::point(
            curve.launch_mass() * count,
            x + curve.cg_at(0.0),
            0.0,
            0.0,
        ));
        motors.push(format!("{} {}", mm.manufacturer, mm.designation));
    }
    let total = MassProps::combine(&parts);
    let lift = aero::normal_force(design, mach, 0.5f64.to_radians(), None, &active);
    let d = 2.0 * design.max_radius();
    Stability {
        mass: total.mass,
        structure_mass: structure.mass,
        cg: total.cg,
        cp: lift.cp,
        cna: lift.cna,
        margin_calibers: if d > 0.0 {
            (lift.cp - total.cg) / d
        } else {
            0.0
        },
        motors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_is_stable_and_longer_fins_move_cp_aft() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../validation/openrocket/examples/Dual parachute deployment.ork");
        let mut f = crate::orkedit::OrkFile::open_path(&path).unwrap();
        let d = f.design().unwrap();
        let s = at_launch(&d, None, 0.3);
        assert!(s.mass > s.structure_mass, "{s:?}");
        assert_eq!(s.motors.len(), 1);
        assert!(s.margin_calibers > 1.0 && s.margin_calibers < 6.0, "{s:?}");
        let fins = d
            .components
            .iter()
            .find(|c| c.kind.ends_with("finset"))
            .unwrap();
        f.set(&fins.id, "height", "0.12").unwrap();
        let s2 = at_launch(&f.design().unwrap(), None, 0.3);
        assert!(
            s2.cp > s.cp && s2.margin_calibers > s.margin_calibers,
            "{s2:?}"
        );
    }
}
