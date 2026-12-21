//! Drag separation: whether the nose cone slides off as the rocket slows.
//!
//! After burnout drag slows the whole rocket at D/m. The nose cone's own
//! drag usually slows it less than that, so the rest of the rocket drags
//! back from it and only the fit of its shoulder, or shear pins, keeps it
//! on. The pull on that joint is
//!
//! F = mₙ·(D − T)/m − Dₙ
//!
//! with mₙ and Dₙ the mass and drag of the nose cone and what it carries.
//! Gravity acts on both sides alike and drops out.

use crate::constants::{G0, R_AIR};
use crate::design::{Design, Geometry};
use crate::drag::{drag, kinematic_viscosity};
use crate::loads::LoadResult;
use crate::report::{Check, Status};
use crate::safety;

/// Pull on the nose cone's joint, at its worst.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pull {
    pub component: usize,
    pub time: f64,
    /// Force pulling the joint apart, N; zero or less when drag holds it on.
    pub force: f64,
    /// Weight of everything behind the joint then, N.
    pub weight_behind: f64,
    /// Push on the nose if the air inside were still at launch pressure, N.
    pub trapped_air: f64,
}

/// The nose cone alone: it and all it carries.
fn front(design: &Design, nose: usize) -> (Design, f64) {
    let inside = |mut i: usize| loop {
        if i == nose {
            return true;
        }
        match design.components[i].parent {
            Some(p) => i = p,
            None => return false,
        }
    };
    let covered = design.components[nose].overrides_children;
    let mass = design
        .components
        .iter()
        .enumerate()
        .filter(|(i, _)| *i == nose || (!covered && inside(*i)))
        .map(|(_, c)| c.mass)
        .sum();
    let mut d = design.clone();
    d.components = vec![design.components[nose].clone()];
    d.components[0].parent = None;
    (d, mass)
}

/// The worst pull on the nose cone's joint in a flight, or `None` without a
/// nose cone that slides into a tube.
pub fn nose_pull(design: &Design, loads: &LoadResult) -> Option<Pull> {
    let ci = design
        .components
        .iter()
        .position(|c| c.kind == "nosecone" && c.stage == 0)?;
    let nose = &design.components[ci];
    let Geometry::NoseCone {
        aft_radius,
        flipped: false,
        ..
    } = nose.geometry
    else {
        return None;
    };
    let (alone, mass) = front(design, ci);
    let area = std::f64::consts::PI * aft_radius * aft_radius;
    let total_length = design.length();
    let launch_pressure = loads.samples.first()?.pressure;
    loads
        .samples
        .iter()
        .filter(|s| s.velocity > 1.0 && s.mach.is_finite())
        .map(|s| {
            let slowing = (s.drag - s.thrust) / s.mass;
            // Skin friction as part of the long rocket, not of a short one:
            // the same Reynolds number for the nose alone.
            let rho = s.pressure / (R_AIR * s.air_temperature);
            let nu =
                kinematic_viscosity(s.air_temperature, s.pressure) * nose.length / total_length;
            let cd = drag(&alone, s.mach, s.velocity, nu, &[]);
            // Base drag acts on the nose only when it flies alone.
            let own = (cd.friction + cd.pressure + cd.overridden)
                * 0.5
                * rho
                * s.velocity
                * s.velocity
                * area;
            Pull {
                component: ci,
                time: s.time,
                force: mass * slowing - own,
                weight_behind: (s.mass - mass).max(0.0) * G0,
                trapped_air: (launch_pressure - s.pressure).max(0.0) * area,
            }
        })
        .max_by(|a, b| a.force.total_cmp(&b.force))
}

/// What a nose cone's name says its joint holds ("Nose cone, held 40 lb"), N.
pub fn held(name: &str) -> Option<f64> {
    let (_, rest) = name
        .to_lowercase()
        .rsplit_once("held ")
        .map(|(a, b)| (a.to_string(), b.to_string()))?;
    let lb: f64 = rest.trim().strip_suffix("lb")?.trim().parse().ok()?;
    (lb > 0.0).then_some(lb * 4.448_221_615_260_5)
}

/// Judges the pull. With a known joint strength that is the allowable.
/// Without one, the joint passes when the usual fit would do: tight enough
/// to lift the rocket by its nose cone.
pub fn check(design: &Design, p: &Pull, fs: f64) -> Check {
    let air = if p.trapped_air > 1.0 {
        format!(
            "; without a vent hole, trapped air would add up to {:.0} N",
            p.trapped_air
        )
    } else {
        String::new()
    };
    let (status, detail) = if p.force <= 0.0 {
        (
            Status::Pass,
            format!("the nose cone's own drag keeps it on while the rocket slows{air}"),
        )
    } else if let Some(allow) = held(&design.components[p.component].name) {
        (
            safety::load_verdict(allow, p.force, fs).into(),
            format!(
                "the slowing rocket pulls the nose cone off with {:.1} N vs a joint that holds {allow:.0} N; margin of safety {:+.2} at FS {fs}{air}",
                p.force,
                safety::margin_of_safety(allow, p.force, fs)
            ),
        )
    } else if p.force * fs <= p.weight_behind {
        (
            Status::Pass,
            format!(
                "the slowing rocket pulls the nose cone off with {:.1} N; a fit tight enough to lift the rocket by its nose cone ({:.1} N) holds it with FS {fs}{air}",
                p.force, p.weight_behind
            ),
        )
    } else {
        (
            Status::Marginal,
            format!(
                "the slowing rocket pulls the nose cone off with {:.1} N, more than a fit that just lifts the rocket ({:.1} N) can be trusted with at FS {fs}: use shear pins or a joint that holds {:.0} N, and enter what it holds{air}",
                p.force,
                p.weight_behind,
                p.force * fs
            ),
        )
    };
    Check {
        name: "nose cone pulled off by drag".into(),
        status,
        detail,
        time: Some(p.time),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joint_strength_is_read_from_the_name() {
        assert!((held("Nose cone, held 40 lb").unwrap() - 177.93).abs() < 0.01);
        assert_eq!(held("2 lb nose cone"), None);
        assert_eq!(held("Nose cone"), None);
    }
}
