//! Design model: the rocket's parts with absolute positions, geometry and
//! materials, plus any stored flight simulations.
//!
//! Axial position `x` is measured from the nose tip towards the tail, in
//! metres, as in OpenRocket.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A material as stored in a design file (not yet matched to the library).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignMaterial {
    pub name: String,
    /// bulk (kg/m³), surface (kg/m²) or line (kg/m).
    pub kind: String,
    pub density: f64,
    /// In-plane shear modulus, Pa (0 when unknown).
    pub shear_modulus: f64,
    pub group: Option<String>,
}

/// Parachute shroud lines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShroudLines {
    pub count: u32,
    /// Length of each line, m.
    pub length: f64,
    pub material: Option<DesignMaterial>,
}

/// Fin planform shapes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outline", rename_all = "snake_case")]
pub enum FinShape {
    Trapezoid {
        root_chord: f64,
        tip_chord: f64,
        sweep: f64,
        height: f64,
    },
    Elliptical {
        root_chord: f64,
        height: f64,
    },
    /// Outline points (x along root, y outward), m.
    Freeform {
        points: Vec<[f64; 2]>,
    },
}

impl FinShape {
    pub fn root_chord(&self) -> f64 {
        match self {
            FinShape::Trapezoid { root_chord, .. } | FinShape::Elliptical { root_chord, .. } => {
                *root_chord
            }
            // OpenRocket orders points from the root leading edge to the
            // root trailing edge, so the root chord is last.x − first.x.
            FinShape::Freeform { points } => match (points.first(), points.last()) {
                (Some(a), Some(b)) => b[0] - a[0],
                _ => 0.0,
            },
        }
    }

    /// Span from root to tip, m.
    pub fn height(&self) -> f64 {
        match self {
            FinShape::Trapezoid { height, .. } | FinShape::Elliptical { height, .. } => *height,
            FinShape::Freeform { points } => points.iter().map(|p| p[1]).fold(0.0, f64::max),
        }
    }

    /// Planform centroid (x from the root leading edge, y outward from the
    /// root), m.
    pub fn centroid(&self) -> (f64, f64) {
        let poly = |pts: &[[f64; 2]]| -> Option<(f64, f64)> {
            let n = pts.len();
            let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
            for i in 0..n {
                let (p, q) = (pts[i], pts[(i + 1) % n]);
                let cross = p[0] * q[1] - q[0] * p[1];
                a += cross;
                cx += (p[0] + q[0]) * cross;
                cy += (p[1] + q[1]) * cross;
            }
            (a.abs() > 1e-15).then_some((cx / (3.0 * a), cy / (3.0 * a)))
        };
        let fallback = (0.5 * self.root_chord(), 0.5 * self.height());
        match self {
            FinShape::Trapezoid {
                root_chord,
                tip_chord,
                sweep,
                height,
            } => poly(&[
                [0.0, 0.0],
                [*sweep, *height],
                [sweep + tip_chord, *height],
                [*root_chord, 0.0],
            ])
            .unwrap_or(fallback),
            FinShape::Elliptical { root_chord, height } => (
                0.5 * root_chord,
                4.0 * height / (3.0 * std::f64::consts::PI),
            ),
            FinShape::Freeform { points } => poly(points).unwrap_or(fallback),
        }
    }

    /// Axial position of the planform centroid from the root leading edge, m.
    pub fn centroid_x(&self) -> f64 {
        self.centroid().0
    }

    /// Planform area of one fin, m².
    pub fn area(&self) -> f64 {
        match self {
            FinShape::Trapezoid {
                root_chord,
                tip_chord,
                height,
                ..
            } => 0.5 * (root_chord + tip_chord) * height,
            FinShape::Elliptical { root_chord, height } => {
                std::f64::consts::PI / 4.0 * root_chord * height
            }
            FinShape::Freeform { points } => {
                // Shoelace formula over the closed outline.
                let n = points.len();
                0.5 * (0..n)
                    .map(|i| {
                        let (a, b) = (points[i], points[(i + 1) % n]);
                        a[0] * b[1] - b[0] * a[1]
                    })
                    .sum::<f64>()
                    .abs()
            }
        }
    }

    /// Equivalent tip chord for a trapezoid with the same root, span and area,
    /// used by the flutter estimate for non-trapezoidal fins.
    pub fn equivalent_tip_chord(&self) -> f64 {
        match self {
            FinShape::Trapezoid { tip_chord, .. } => *tip_chord,
            _ => (2.0 * self.area() / self.height() - self.root_chord()).max(0.0),
        }
    }
}

/// Part geometry by kind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Geometry {
    NoseCone {
        shape: String,
        shape_parameter: f64,
        aft_radius: f64,
        thickness: f64,
        /// Pointing backwards (a tail cone): the radius grows from the aft
        /// end forward instead.
        flipped: bool,
    },
    Transition {
        shape: String,
        fore_radius: f64,
        aft_radius: f64,
        thickness: f64,
    },
    /// Body tube, inner tube, coupler, launch lug.
    Tube {
        outer_radius: f64,
        thickness: f64,
    },
    FinSet {
        count: u32,
        shape: FinShape,
        thickness: f64,
        /// Cant angle, radians.
        cant: f64,
        /// Roll position of the first fin around the body, radians.
        roll: f64,
        /// Edge profile: `square`, `rounded` or `airfoil`.
        cross_section: String,
        fillet_radius: f64,
        fillet_material: Option<DesignMaterial>,
        /// Fin tab through the body wall: (height, length, front of the tab
        /// from the root leading edge), m.
        #[serde(default)]
        tab: Option<[f64; 3]>,
    },
    TubeFinSet {
        count: u32,
        outer_radius: f64,
        thickness: f64,
        /// Roll position of the first tube, rad.
        #[serde(default)]
        roll: f64,
    },
    /// Centering ring, bulkhead, engine block.
    Ring {
        outer_radius: f64,
        inner_radius: f64,
    },
    /// Parachute or streamer: drag coefficient (None when `auto` and not
    /// known) and reference area, m².
    Recovery {
        cd: Option<f64>,
        area: f64,
        /// Parachute shroud lines (none for streamers).
        lines: Option<ShroudLines>,
    },
    /// Shock cord: length, m. Its line material is the part's material.
    ShockCord {
        length: f64,
    },
    /// Mass components, shock cords, rail buttons, assemblies.
    /// Rail button: diameters and heights, m.
    RailButton {
        outer_diameter: f64,
        inner_diameter: f64,
        height: f64,
        inner_height: f64,
    },
    Other,
}

impl Geometry {
    /// Outer radius of a nose, transition or tube at `x` from its fore end,
    /// for a part `length` long. `None` for other parts.
    pub fn radius_at(&self, x: f64, length: f64) -> Option<f64> {
        match self {
            Geometry::NoseCone {
                shape,
                shape_parameter,
                aft_radius,
                flipped,
                ..
            } => {
                let x = if *flipped { length - x } else { x };
                Some(crate::shapes::radius(
                    shape,
                    x,
                    *aft_radius,
                    length,
                    *shape_parameter,
                ))
            }
            Geometry::Transition {
                shape,
                fore_radius,
                aft_radius,
                ..
            } => Some(crate::shapes::transition_radius(
                shape,
                x,
                *fore_radius,
                *aft_radius,
                length,
                1.0,
            )),
            Geometry::Tube { outer_radius, .. } => Some(*outer_radius),
            _ => None,
        }
    }
}

/// One part of the rocket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Component {
    pub id: String,
    pub name: String,
    /// OpenRocket element name, e.g. `bodytube`, `trapezoidfinset`.
    pub kind: String,
    /// Index of the parent in [`Design::components`], `None` for stages.
    pub parent: Option<usize>,
    /// Index of the stage this part belongs to.
    pub stage: usize,
    /// Absolute position of the part's front end from the nose tip, m.
    pub x: f64,
    /// Axial length, m (root chord for fins).
    pub length: f64,
    pub material: Option<DesignMaterial>,
    pub geometry: Geometry,
    /// Mass of this part alone (all instances), kg: the design's override
    /// when set, otherwise estimated from geometry and material.
    pub mass: f64,
    /// Centre of mass of this part from its front end, m.
    pub cg: f64,
    /// The mass override already includes all sub-parts.
    pub overrides_children: bool,
    /// OpenRocket instance count (rail buttons, lugs, rings) and the axial
    /// spacing between instances, m.
    pub instances: u32,
    pub instance_separation: f64,
    /// Pod sets and side boosters: distance of each copy's axis from the
    /// parent's axis (m) and the first copy's angle (degrees); copies are
    /// spread evenly round the parent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radial: Option<[f64; 2]>,
    /// OpenRocket surface finish (`normal`, `smooth`, ...), when given.
    pub finish: Option<String>,
    /// Drag coefficient set by the designer in place of the computed one,
    /// and whether it also stands for the parts inside.
    pub cd_override: Option<f64>,
    pub cd_override_children: bool,
    /// Recovery devices: when they open.
    pub deployment: Option<ConfigEvent>,
    /// Shoulders of a nose cone or transition (the part that slides into
    /// the tube).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shoulders: Vec<Shoulder>,
    /// Paint and decal (OpenRocket's appearance), when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appearance: Option<Appearance>,
}

/// How a part looks: OpenRocket's `<appearance>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Appearance {
    /// Red, green, blue, alpha, 0-255.
    pub paint: [u8; 4],
    /// 0 (matte) to 1 (gloss).
    pub shine: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decal: Option<Decal>,
}

/// An image on a part's surface, placed as OpenRocket places it: texture
/// coordinates u round the part and v along it (0 at the front) are
/// mapped by T(-center) R(rotation) T(center) S(scale) T(offset).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Decal {
    /// Image path inside the `.ork` archive (`decals/x.png`).
    pub image: String,
    /// Radians.
    pub rotation: f64,
    /// `REPEAT`, `MIRROR`, `CLAMP` or `STICKER`.
    pub edge: String,
    pub center: [f64; 2],
    pub offset: [f64; 2],
    pub scale: [f64; 2],
}

/// A nose cone's or transition's shoulder: a short tube, with an optional
/// cap closing its far end.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shoulder {
    /// Front end, from the part's front end, m (negative ahead of it).
    pub front: f64,
    pub length: f64,
    pub radius: f64,
    pub thickness: f64,
    /// A cap closes the end away from the part.
    pub capped: bool,
    /// The shoulder is ahead of the part (a fore shoulder, or a flipped
    /// nose's), so its cap is at its front end.
    pub ahead: bool,
}

impl Component {
    /// Whether the part's surface is in the airflow (heated and loaded by air).
    pub fn is_external(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "nosecone"
                | "bodytube"
                | "transition"
                | "trapezoidfinset"
                | "ellipticalfinset"
                | "freeformfinset"
                | "tubefinset"
                | "launchlug"
                | "railbutton"
        )
    }
}

/// A stage: a named group of parts that can separate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stage {
    pub id: String,
    pub name: String,
    pub x: f64,
    pub length: f64,
    /// When this stage drops away from the stage above it.
    pub separation: Option<ConfigEvent>,
    /// Designer's mass and CG (from the stage's front) for the stage, and
    /// whether the mass stands for all its parts.
    pub mass_override: Option<f64>,
    pub cg_override: Option<f64>,
    pub override_children: bool,
    /// For a parallel (side-booster) stage, the stage it is strapped to.
    pub parallel_to: Option<usize>,
}

/// A trigger for an action: `launch`, `ignition`, `burnout`, `ejection`,
/// `apogee`, `altitude`, `upperignition`, `automatic`, `never`, ...
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventSpec {
    pub event: String,
    /// For `altitude`: the height above launch, m.
    pub altitude: f64,
    pub delay: f64,
}

/// An event with per-flight-configuration overrides.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigEvent {
    pub default: EventSpec,
    pub per_config: BTreeMap<String, EventSpec>,
}

impl ConfigEvent {
    /// The event for flight configuration `config`.
    pub fn get(&self, config: Option<&str>) -> &EventSpec {
        config
            .and_then(|c| self.per_config.get(c))
            .unwrap_or(&self.default)
    }
}

/// A motor loaded in a mount for one flight configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MountedMotor {
    /// Key into [`Design::motor_data`] when the file carries the curve.
    pub digest: Option<String>,
    pub manufacturer: String,
    pub designation: String,
    pub diameter: f64,
    pub length: f64,
    /// Ejection delay, s; `None` for plugged or no ejection charge.
    pub delay: Option<f64>,
    /// Ignition for this configuration, overriding the mount's default.
    pub ignition: Option<EventSpec>,
}

/// A part that holds motors (an inner tube or body tube).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotorMount {
    pub component: usize,
    /// How far the motor sticks out of the aft end, m.
    pub overhang: f64,
    /// Motors side by side in the mount (cluster).
    pub count: u32,
    pub ignition: EventSpec,
    /// Motor per flight configuration id.
    pub motors: BTreeMap<String, MountedMotor>,
}

/// A flight event from a stored simulation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlightEvent {
    pub time: f64,
    pub kind: String,
    /// Id of the component that caused it, when given.
    pub source: Option<String>,
}

/// One flight branch (a stage's own trajectory after separation).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FlightBranch {
    pub name: String,
    pub events: Vec<FlightEvent>,
    /// Time series keyed by OpenRocket data type name (`time`, `altitude`,
    /// `mach_number`, `aoa`, ...), SI units. Missing values are NaN.
    pub columns: BTreeMap<String, Vec<f64>>,
}

impl FlightBranch {
    /// OpenRocket 23.09 and older do not store C_Nα. Derive it from the
    /// normal-force coefficient and angle of attack where the angle is
    /// large enough to divide by (over 0.5°), and hold the nearest such
    /// value in time elsewhere. Does nothing if C_Nα is already present.
    pub fn fill_cna(&mut self) {
        if self.columns.contains_key("cna") {
            return;
        }
        let (Some(cn), Some(aoa)) = (self.column("normal_force_coeff"), self.column("aoa")) else {
            return;
        };
        let n = cn.len().min(aoa.len());
        let min_aoa = 0.5f64.to_radians();
        let known: Vec<Option<f64>> = (0..n)
            .map(|i| {
                let (c, a) = (cn[i], aoa[i]);
                (c.is_finite() && a.is_finite() && a.abs() > min_aoa && c / a > 0.0)
                    .then_some(c / a)
            })
            .collect();
        if known.iter().all(Option::is_none) {
            return;
        }
        let mut out = vec![f64::NAN; n];
        for (i, slot) in out.iter_mut().enumerate() {
            // Nearest sample with a usable value.
            let mut best: Option<(usize, f64)> = None;
            for (j, v) in known.iter().enumerate() {
                if let Some(v) = v {
                    let d = i.abs_diff(j);
                    if best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, *v));
                    }
                }
            }
            *slot = best.map_or(f64::NAN, |b| b.1);
        }
        self.columns.insert("cna".into(), out);
    }

    pub fn column(&self, name: &str) -> Option<&[f64]> {
        self.columns.get(name).map(|v| v.as_slice())
    }

    pub fn len(&self) -> usize {
        self.columns.get("time").map_or(0, |v| v.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Maximum finite value of a column.
    pub fn max(&self, name: &str) -> Option<f64> {
        self.column(name)?
            .iter()
            .copied()
            .filter(|v| v.is_finite())
            .reduce(f64::max)
    }
}

/// An OpenRocket simulation extension: its id and its settings as written.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Extension {
    pub id: String,
    #[serde(default)]
    pub entries: BTreeMap<String, String>,
}

/// A stored simulation with its flight data.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Simulation {
    pub name: String,
    pub motor_config: Option<String>,
    /// Summary values from the file (`maxaltitude`, `maxmach`, ...).
    pub summary: BTreeMap<String, f64>,
    /// Numeric launch conditions (`launchrodlength`, `launchrodangle` in
    /// degrees, `windaverage` in m/s, ...).
    pub conditions: BTreeMap<String, f64>,
    /// The other launch settings as written (`launchintowind`, models).
    pub condition_text: BTreeMap<String, String>,
    /// Simulation extensions: scripts, air-start, roll control and stopping
    /// early (see [`crate::control`]).
    #[serde(default)]
    pub extensions: Vec<Extension>,
    /// Monte Carlo landing-dispersion settings (OpenRocket 26).
    pub dispersion: Option<crate::montecarlo::Settings>,
    /// OpenRocket's multi-level wind: (altitude m, speed m/s, direction it
    /// blows from, rad) by altitude, used when the wind model is
    /// `multilevel`; altitudes above the launch site unless `wind_msl`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wind_levels: Vec<[f64; 3]>,
    #[serde(default)]
    pub wind_msl: bool,
    /// Flight data is not written to design files; it is flown again.
    #[serde(skip)]
    pub branches: Vec<FlightBranch>,
}

/// A complete design.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Design {
    pub name: String,
    pub designer: Option<String>,
    pub stages: Vec<Stage>,
    pub components: Vec<Component>,
    pub simulations: Vec<Simulation>,
    /// Things the reader could not represent exactly.
    #[serde(skip)]
    pub warnings: Vec<String>,
    pub motor_mounts: Vec<MotorMount>,
    /// Thrust curves carried in the file, by digest.
    pub motor_data: BTreeMap<String, crate::motor::Motor>,
    /// Flight configuration ids in file order, and the default one.
    pub configs: Vec<String>,
    pub default_config: Option<String>,
}

impl Design {
    /// How many copies of a part fly: the product of the instance counts of
    /// the pod sets and side boosters it sits in.
    /// The serial stage a stage belongs to: itself, or for side boosters
    /// the serial stage they are strapped to.
    pub fn serial_root(&self, mut s: usize) -> usize {
        while let Some(p) = self.stages.get(s).and_then(|st| st.parallel_to) {
            s = p;
        }
        s
    }

    /// The stage a stage separates from: the one it is strapped to, or the
    /// serial stage above it. None for the top stage.
    pub fn stage_above(&self, s: usize) -> Option<usize> {
        if let Some(p) = self.stages.get(s)?.parallel_to {
            return Some(p);
        }
        (0..s).rev().find(|&i| self.stages[i].parallel_to.is_none())
    }

    /// Stages that leave with stage `s` when it separates: for a serial
    /// stage, it and everything below it; for side boosters, the boosters
    /// and whatever is strapped to them.
    pub fn stages_dropped_with(&self, s: usize) -> Vec<usize> {
        (0..self.stages.len())
            .filter(|&i| {
                if self.stages[s].parallel_to.is_some() {
                    let mut j = i;
                    loop {
                        if j == s {
                            return true;
                        }
                        match self.stages[j].parallel_to {
                            Some(p) => j = p,
                            None => return false,
                        }
                    }
                } else {
                    self.serial_root(i) >= s
                }
            })
            .collect()
    }

    /// Sideways offsets (m, in the plane across the rocket's axis) of every
    /// copy of a part, one per pod or booster it sits in; `[[0, 0]]` for
    /// a part on the rocket's axis.
    pub fn offsets(&self, mut ci: usize) -> Vec<[f64; 2]> {
        let mut out = vec![[0.0, 0.0]];
        while let Some(p) = self.components[ci].parent {
            let c = &self.components[p];
            if let Some([r, a]) = c.radial {
                let n = c.instances.max(1);
                out = (0..n)
                    .flat_map(|k| {
                        let t = (a + 360.0 * k as f64 / n as f64).to_radians();
                        let (dy, dz) = (r * t.cos(), r * t.sin());
                        out.iter().map(move |o| [o[0] + dy, o[1] + dz])
                    })
                    .collect();
            }
            ci = p;
        }
        out
    }

    pub fn copies(&self, mut ci: usize) -> f64 {
        let mut m = 1.0;
        while let Some(p) = self.components[ci].parent {
            let c = &self.components[p];
            if matches!(c.kind.as_str(), "podset" | "parallelstage") {
                m *= c.instances.max(1) as f64;
            }
            ci = p;
        }
        m
    }

    /// The thrust curve for a mounted motor: by digest, else by maker and
    /// designation (digests differ between OpenRocket versions).
    pub fn motor_for(&self, m: &MountedMotor) -> Option<&crate::motor::Motor> {
        if let Some(found) = m.digest.as_ref().and_then(|d| self.motor_data.get(d)) {
            return Some(found);
        }
        let norm = |s: &str| s.to_ascii_lowercase().replace([' ', '-'], "");
        self.motor_data.values().find(|c| {
            norm(&c.designation) == norm(&m.designation)
                && (m.manufacturer.is_empty() || norm(&c.manufacturer) == norm(&m.manufacturer))
        })
    }

    /// Overall length from nose tip to the aft end of the last stage, m.
    pub fn length(&self) -> f64 {
        self.stages
            .iter()
            .map(|s| s.x + s.length)
            .fold(0.0, f64::max)
    }

    /// Maximum body radius, m.
    pub fn max_radius(&self) -> f64 {
        self.components
            .iter()
            .map(|c| match &c.geometry {
                Geometry::NoseCone { aft_radius, .. } => *aft_radius,
                Geometry::Transition {
                    fore_radius,
                    aft_radius,
                    ..
                } => fore_radius.max(*aft_radius),
                Geometry::Tube { outer_radius, .. } if c.is_external() => *outer_radius,
                _ => 0.0,
            })
            .fold(0.0, f64::max)
    }

    pub fn children(&self, index: usize) -> impl Iterator<Item = (usize, &Component)> {
        self.components
            .iter()
            .enumerate()
            .filter(move |(_, c)| c.parent == Some(index))
    }
}
/// Outer radius at which `count` tube fins round a body of radius `body`
/// just touch each other, which is what OpenRocket's automatic tube fin
/// size gives. One or two tubes can't touch, so they match the body.
pub fn touching_tube_radius(body: f64, count: u32) -> f64 {
    if count < 3 {
        return body;
    }
    let s = (std::f64::consts::PI / count as f64).sin();
    body * s / (1.0 - s)
}
