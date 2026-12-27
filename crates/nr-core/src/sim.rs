//! Six-degree-of-freedom flight simulation, following OpenRocket 23.09's
//! RK4 stepper and event engine: launch rail, motor ignition and burnout,
//! ejection charges, stage separation, apogee, recovery deployment, descent
//! under recovery devices, tumbling and ground hit.
//!
//! The sustainer (the top stage) is followed to the ground; stages that
//! separate are recorded but not flown on.

use crate::aero::{fin_geometry, normal_force_with, roll_moment, Interference};
use crate::atmosphere;
use crate::control::{Commands, Controls, Flight};
use crate::design::{
    Component, Design, EventSpec, FlightBranch, FlightEvent, Geometry, Simulation,
};
use crate::drag::{axial_cd, drag, kinematic_viscosity};
use crate::motor::Motor;
use std::collections::BTreeMap;
use std::f64::consts::PI;

type V3 = [f64; 3];

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

/// Unit quaternion (w, x, y, z): rotates rocket axes into world axes.
#[derive(Debug, Clone, Copy)]
struct Quat([f64; 4]);

impl Quat {
    fn rotation(v: V3) -> Quat {
        let a = norm(v);
        if a < 1e-12 {
            return Quat([1.0, 0.0, 0.0, 0.0]);
        }
        let s = (a / 2.0).sin() / a;
        Quat([(a / 2.0).cos(), v[0] * s, v[1] * s, v[2] * s])
    }
    fn mul(self, o: Quat) -> Quat {
        let [a1, b1, c1, d1] = self.0;
        let [a2, b2, c2, d2] = o.0;
        Quat([
            a1 * a2 - b1 * b2 - c1 * c2 - d1 * d2,
            a1 * b2 + b1 * a2 + c1 * d2 - d1 * c2,
            a1 * c2 - b1 * d2 + c1 * a2 + d1 * b2,
            a1 * d2 + b1 * c2 - c1 * b2 + d1 * a2,
        ])
    }
    fn conj(self) -> Quat {
        let [w, x, y, z] = self.0;
        Quat([w, -x, -y, -z])
    }
    fn normalized(self) -> Quat {
        let n = self.0.iter().map(|v| v * v).sum::<f64>().sqrt();
        Quat(self.0.map(|v| v / n))
    }
    fn rotate(self, v: V3) -> V3 {
        let r = self.mul(Quat([0.0, v[0], v[1], v[2]])).mul(self.conj());
        [r.0[1], r.0[2], r.0[3]]
    }
    fn inv_rotate(self, v: V3) -> V3 {
        self.conj().rotate(v)
    }
    /// Rotation taking +z onto unit vector `d`.
    fn z_to(d: V3) -> Quat {
        let axis = [-d[1], d[0], 0.0];
        let s = norm(axis);
        let ang = d[2].clamp(-1.0, 1.0).acos();
        if s < 1e-12 {
            return if d[2] > 0.0 {
                Quat([1.0, 0.0, 0.0, 0.0])
            } else {
                Quat::rotation([PI, 0.0, 0.0])
            };
        }
        Quat::rotation(mul(axis, ang / s))
    }
}

/// Launch and model settings for one flight.
#[derive(Debug, Clone)]
pub struct SimOptions {
    /// Flight configuration (motor set) id; `None` uses the design default.
    pub config: Option<String>,
    pub rod_length: f64,
    /// Rail tilt from vertical and its azimuth, rad.
    pub rod_angle: f64,
    pub rod_direction: f64,
    pub launch_into_wind: bool,
    /// Mean wind speed (m/s) and the azimuth it blows from (rad).
    pub wind_speed: f64,
    pub wind_direction: f64,
    /// Wind by height above the launch site: (m, m/s, rad it blows from),
    /// in order of height. Empty for the same wind at every height.
    pub wind_levels: Vec<[f64; 3]>,
    /// Launch site height above sea level (m) and latitude (rad).
    pub launch_altitude: f64,
    /// Air model (standard, or anchored to launch-site temperature and pressure).
    pub atmosphere: atmosphere::Atmosphere,
    pub latitude: f64,
    /// Base time step (s) and largest turn per step (rad).
    pub time_step: f64,
    pub max_angle_step: f64,
    pub max_time: f64,
    /// In-flight control: OpenRocket's simulation extensions (see
    /// [`crate::control`]).
    pub extensions: Vec<crate::design::Extension>,
    /// Fin sets turned from their built cant in flight: (component, rad).
    pub cants: Vec<(usize, f64)>,
    /// Fin–body lift model: OpenRocket 26's NACA 1307 by default.
    pub interference: Interference,
    /// Model uncertainties held for the whole flight (Monte Carlo).
    pub variation: Variation,
    /// Wind turbulence intensity: the gusts' standard deviation over the
    /// mean wind speed (OpenRocket's `windturbulence`, 0.1 by default), and
    /// the seed of the gust sequence (see [`crate::turbulence`]).
    pub turbulence: f64,
    pub gust_seed: i32,
    /// The gust sequence, drawn when the flight starts.
    pub gusts: Option<std::sync::Arc<crate::turbulence::Gusts>>,
}

/// Uncertainties applied to one flight, as OpenRocket 26's Monte Carlo
/// listener applies them. Multipliers are 1 and offsets 0 by default.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Variation {
    /// Air density (through pressure, so Reynolds number follows).
    pub density: f64,
    /// Mass and inertia, and a shift of the CG aft, m.
    pub mass: f64,
    pub cg_shift: f64,
    /// Axial drag, normal force (with its moments and damping), thrust.
    pub drag: f64,
    pub normal_force: f64,
    pub thrust: f64,
    /// Extra drag factor once a recovery device is out.
    pub recovery_drag: f64,
    /// Added delay of motors lit in flight and of recovery deployment, s.
    pub ignition_delay: f64,
    pub deployment_delay: f64,
}

impl Default for Variation {
    fn default() -> Self {
        Variation {
            density: 1.0,
            mass: 1.0,
            cg_shift: 0.0,
            drag: 1.0,
            normal_force: 1.0,
            thrust: 1.0,
            recovery_drag: 1.0,
            ignition_delay: 0.0,
            deployment_delay: 0.0,
        }
    }
}

impl Variation {
    fn apply(&self, mut mp: MassProps) -> MassProps {
        mp.mass *= self.mass;
        mp.i_long *= self.mass;
        mp.i_roll *= self.mass;
        mp.cg += self.cg_shift;
        mp
    }
}

impl Default for SimOptions {
    fn default() -> Self {
        SimOptions {
            config: None,
            rod_length: 1.0,
            rod_angle: 0.0,
            rod_direction: PI / 2.0,
            launch_into_wind: true,
            wind_speed: 2.0,
            wind_direction: PI / 2.0,
            wind_levels: Vec::new(),
            launch_altitude: 0.0,
            atmosphere: atmosphere::Atmosphere::Standard,
            latitude: 28.61f64.to_radians(),
            time_step: 0.05,
            max_angle_step: 3f64.to_radians(),
            max_time: 1200.0,
            extensions: Vec::new(),
            cants: Vec::new(),
            interference: Interference::default(),
            variation: Variation::default(),
            turbulence: 0.1,
            gust_seed: 0,
            gusts: None,
        }
    }
}

impl SimOptions {
    /// Settings of a simulation stored in an OpenRocket file.
    pub fn from_simulation(sim: &Simulation) -> SimOptions {
        let d = SimOptions::default();
        let c = |k: &str| sim.conditions.get(k).copied();
        SimOptions {
            config: sim.motor_config.clone(),
            rod_length: c("launchrodlength").unwrap_or(d.rod_length),
            rod_angle: c("launchrodangle").map_or(d.rod_angle, f64::to_radians),
            rod_direction: c("launchroddirection").map_or(d.rod_direction, f64::to_radians),
            launch_into_wind: sim
                .condition_text
                .get("launchintowind")
                .is_none_or(|v| v == "true"),
            wind_speed: c("windaverage").unwrap_or(d.wind_speed),
            wind_direction: c("winddirection").map_or(d.wind_direction, crate::orkedit::wind_from),
            turbulence: crate::orkedit::turbulence_of(sim),
            wind_levels: if sim
                .condition_text
                .get("windmodeltype")
                .is_some_and(|m| m.eq_ignore_ascii_case("multilevel"))
            {
                let site = c("launchaltitude").unwrap_or(d.launch_altitude);
                sim.wind_levels
                    .iter()
                    .map(|l| [if sim.wind_msl { l[0] - site } else { l[0] }, l[1], l[2]])
                    .collect()
            } else {
                Vec::new()
            },
            launch_altitude: c("launchaltitude").unwrap_or(d.launch_altitude),
            atmosphere: match (
                sim.condition_text.get("atmosphere").map(String::as_str),
                c("basetemperature"),
                c("basepressure"),
            ) {
                (Some("extendedisa"), Some(t), Some(p)) => atmosphere::Atmosphere::Launch {
                    altitude: c("launchaltitude").unwrap_or(d.launch_altitude),
                    temperature: t,
                    pressure: p,
                },
                _ => d.atmosphere,
            },
            latitude: c("launchlatitude").map_or(d.latitude, f64::to_radians),
            time_step: c("timestep").unwrap_or(d.time_step),
            max_angle_step: c("maxanglestep").map_or(d.max_angle_step, |a| {
                // Stored in radians by OpenRocket.
                if a > 0.5 {
                    a.to_radians()
                } else {
                    a
                }
            }),
            max_time: c("maxtime").unwrap_or(d.max_time),
            extensions: sim.extensions.clone(),
            cants: Vec::new(),
            interference: d.interference,
            variation: d.variation,
            gust_seed: d.gust_seed,
            gusts: None,
        }
    }
}

/// A recorded flight.
#[derive(Debug, Clone, Default)]
pub struct Trajectory {
    pub time: Vec<f64>,
    pub altitude: Vec<f64>,
    pub velocity_z: Vec<f64>,
    pub airspeed: Vec<f64>,
    pub mach: Vec<f64>,
    pub aoa: Vec<f64>,
    pub thrust: Vec<f64>,
    pub drag_force: Vec<f64>,
    /// Axial drag coefficient (OpenRocket's `axial_drag_coefficient`).
    pub cd_axial: Vec<f64>,
    pub mass: Vec<f64>,
    pub cg: Vec<f64>,
    pub cp: Vec<f64>,
    pub cna: Vec<f64>,
    pub cn: Vec<f64>,
    /// Pitch inertia about the CG, kg·m²; loaded motor mass, kg.
    pub i_long: Vec<f64>,
    pub motor_mass: Vec<f64>,
    /// Lateral (pitch and yaw) rotation rate, rad/s.
    pub pitch_rate: Vec<f64>,
    /// Rate of spin about the rocket's own axis, rad/s.
    pub roll_rate: Vec<f64>,
    /// Ground speed and horizontal distance from the pad, m/s and m.
    pub velocity_total: Vec<f64>,
    pub position_xy: Vec<f64>,
    /// Last position east and north of the pad, m.
    pub position_en: [f64; 2],
    /// Events: time and kind (`launch`, `ignition`, `liftoff`, `launchrod`,
    /// `burnout`, `ejectioncharge`, `stageseparation`, `apogee`,
    /// `recoverydevicedeployment`, `tumble`, `groundhit`).
    pub events: Vec<(f64, String, Option<String>)>,
    pub warnings: Vec<String>,
}

impl Trajectory {
    pub fn apogee(&self) -> f64 {
        self.altitude.iter().copied().fold(0.0, f64::max)
    }
    pub fn max_airspeed(&self) -> f64 {
        self.airspeed.iter().copied().fold(0.0, f64::max)
    }
    pub fn max_mach(&self) -> f64 {
        self.mach.iter().copied().fold(0.0, f64::max)
    }
    pub fn event_time(&self, kind: &str) -> Option<f64> {
        self.events.iter().find(|e| e.1 == kind).map(|e| e.0)
    }

    fn pop(&mut self) {
        for v in [
            &mut self.time,
            &mut self.altitude,
            &mut self.velocity_z,
            &mut self.airspeed,
            &mut self.mach,
            &mut self.aoa,
            &mut self.thrust,
            &mut self.drag_force,
            &mut self.cd_axial,
            &mut self.mass,
            &mut self.cg,
            &mut self.cp,
            &mut self.cna,
            &mut self.cn,
            &mut self.i_long,
            &mut self.motor_mass,
            &mut self.pitch_rate,
            &mut self.roll_rate,
            &mut self.velocity_total,
            &mut self.position_xy,
        ] {
            v.pop();
        }
    }

    /// Lines a flight script printed; the first 20 are kept.
    fn note(&mut self, lines: &[String]) {
        for l in lines {
            let l = format!("flight script: {l}");
            let kept = self
                .warnings
                .iter()
                .filter(|w| w.starts_with("flight script: "))
                .count();
            if kept < 20 && !self.warnings.contains(&l) {
                self.warnings.push(l);
            }
        }
    }

    /// The flight as a stored-flight branch with OpenRocket's column names,
    /// so every analysis that reads OpenRocket flights can read ours.
    /// `launch_altitude` (m) sets the air properties; `length` (m) is the
    /// Reynolds-number length.
    pub fn to_branch(
        &self,
        name: &str,
        launch_altitude: f64,
        atmosphere: &atmosphere::Atmosphere,
        length: f64,
    ) -> FlightBranch {
        let n = self.time.len();
        let mut cols: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        let mut put = |k: &str, v: Vec<f64>| {
            cols.insert(k.to_string(), v);
        };
        let air: Vec<_> = self
            .altitude
            .iter()
            .map(|h| atmosphere.at((launch_altitude + h).max(-1000.0)))
            .collect();
        let pick = |f: &dyn Fn(&atmosphere::AirState) -> f64| -> Vec<f64> {
            air.iter().map(|a| a.as_ref().map_or(f64::NAN, f)).collect()
        };
        put("air_temperature", pick(&|a| a.temperature));
        put("air_pressure", pick(&|a| a.pressure));
        put("speed_of_sound", pick(&|a| a.speed_of_sound));
        put(
            "reynolds_number",
            (0..n)
                .map(|i| match &air[i] {
                    Some(a) => {
                        self.airspeed[i] * length / kinematic_viscosity(a.temperature, a.pressure)
                    }
                    None => f64::NAN,
                })
                .collect(),
        );
        // Accelerations by central differences of the recorded velocities.
        let diff = |v: &[f64]| -> Vec<f64> {
            (0..n)
                .map(|i| {
                    let (a, b) = (i.saturating_sub(1), (i + 1).min(n - 1));
                    let dt = self.time[b] - self.time[a];
                    if dt > 0.0 {
                        (v[b] - v[a]) / dt
                    } else {
                        0.0
                    }
                })
                .collect()
        };
        let az = diff(&self.velocity_z);
        let at = diff(&self.velocity_total);
        put("acceleration_z", az);
        put("acceleration_total", at.iter().map(|a| a.abs()).collect());
        put("time", self.time.clone());
        put("altitude", self.altitude.clone());
        put("velocity_z", self.velocity_z.clone());
        put("velocity_total", self.velocity_total.clone());
        put("position_xy", self.position_xy.clone());
        put("mach_number", self.mach.clone());
        put("aoa", self.aoa.clone());
        put("thrust_force", self.thrust.clone());
        put("drag_force", self.drag_force.clone());
        put("axial_drag_coefficient", self.cd_axial.clone());
        put("mass", self.mass.clone());
        put("motor_mass", self.motor_mass.clone());
        put("cg_location", self.cg.clone());
        put("cp_location", self.cp.clone());
        put("cna", self.cna.clone());
        put("normal_force_coeff", self.cn.clone());
        put("longitudinal_inertia", self.i_long.clone());
        put("pitch_rate", self.pitch_rate.clone());
        put("roll_rate", self.roll_rate.clone());
        FlightBranch {
            name: name.to_string(),
            events: self
                .events
                .iter()
                .map(|(t, k, src)| FlightEvent {
                    time: *t,
                    kind: k.clone(),
                    source: src.clone(),
                })
                .collect(),
            columns: cols,
        }
    }
}

/// Fly the design's simulations with our own simulator and store the
/// result as their flight data: every simulation when `all`, otherwise
/// only those OpenRocket left without data. A design with no simulations
/// gets one for its default motor configuration. Returns notes for the
/// report (which flights were simulated, and any warnings).
pub fn fill_flights(design: &mut Design, all: bool) -> Vec<String> {
    let mut notes = Vec::new();
    if design.simulations.is_empty() {
        design.simulations.push(Simulation {
            name: "RocketCooker simulation".into(),
            motor_config: design.default_config.clone(),
            ..Default::default()
        });
    }
    let length = design.length();
    for i in 0..design.simulations.len() {
        let sim = &design.simulations[i];
        let empty = sim.branches.first().is_none_or(|b| b.is_empty());
        if !all && !empty {
            continue;
        }
        let opts = SimOptions::from_simulation(sim);
        notes.extend(fly_into(design, i, &opts, length));
    }
    notes
}

/// Flies simulation `i` of the design with `opts` and stores the flight
/// in it, replacing what was there. Returns notes for the report.
pub fn fly_into(design: &mut Design, i: usize, opts: &SimOptions, length: f64) -> Vec<String> {
    let mut notes = Vec::new();
    match simulate_all(design, opts) {
        Ok(bodies) => {
            let t = &bodies[0].1;
            let s = &mut design.simulations[i];
            notes.push(format!(
                "'{}' flown by RocketCooker's simulator: apogee {:.0} m, peak Mach {:.2}",
                s.name,
                t.apogee(),
                t.max_mach()
            ));
            notes.extend(t.warnings.iter().map(|w| format!("'{}': {w}", s.name)));
            s.summary.insert("maxaltitude".into(), t.apogee());
            s.summary.insert("maxmach".into(), t.max_mach());
            s.summary.insert("maxvelocity".into(), t.max_airspeed());
            s.branches = bodies
                .iter()
                .map(|(name, t)| t.to_branch(name, opts.launch_altitude, &opts.atmosphere, length))
                .collect();
        }
        Err(e) => notes.push(format!(
            "'{}' could not be simulated: {e}",
            design.simulations[i].name
        )),
    }
    notes
}

/// Mass, CG (from the nose tip) and moments of inertia about the CG.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MassProps {
    pub mass: f64,
    pub cg: f64,
    pub i_long: f64,
    pub i_roll: f64,
}

impl MassProps {
    pub fn point(mass: f64, x: f64, i_long: f64, i_roll: f64) -> MassProps {
        MassProps {
            mass,
            cg: x,
            i_long,
            i_roll,
        }
    }
    pub fn combine(parts: &[MassProps]) -> MassProps {
        let m: f64 = parts.iter().map(|p| p.mass).sum();
        if m <= 0.0 {
            return MassProps::default();
        }
        let cg = parts.iter().map(|p| p.mass * p.cg).sum::<f64>() / m;
        let i_long = parts
            .iter()
            .map(|p| p.i_long + p.mass * (p.cg - cg).powi(2))
            .sum();
        let i_roll = parts.iter().map(|p| p.i_roll).sum();
        MassProps {
            mass: m,
            cg,
            i_long,
            i_roll,
        }
    }
}

/// Own moments of inertia of a part about its CG, as a solid or hollow
/// cylinder of its size: (transverse, roll), kg·m².
fn part_inertia(design: &Design, c: &Component) -> (f64, f64) {
    let m = c.mass;
    let l = c.length;
    let parent_inner = c.parent.and_then(|p| match &design.components[p].geometry {
        Geometry::Tube {
            outer_radius,
            thickness,
        } => Some(outer_radius - thickness),
        _ => None,
    });
    let (ro, ri) = match &c.geometry {
        Geometry::Tube {
            outer_radius,
            thickness,
        } => (*outer_radius, (outer_radius - thickness).max(0.0)),
        Geometry::NoseCone {
            aft_radius,
            thickness,
            ..
        } => (*aft_radius * 0.6, (*aft_radius * 0.6 - thickness).max(0.0)),
        Geometry::Transition {
            fore_radius,
            aft_radius,
            thickness,
            ..
        } => {
            let r = 0.5 * (fore_radius + aft_radius);
            (r, (r - thickness).max(0.0))
        }
        Geometry::Ring {
            outer_radius,
            inner_radius,
        } => (*outer_radius, *inner_radius),
        Geometry::FinSet { shape, .. } => {
            // Fins at the body surface plus half their span.
            let body = c
                .parent
                .and_then(|p| {
                    let b = &design.components[p];
                    b.geometry.radius_at(c.x - b.x, b.length)
                })
                .unwrap_or(0.0);
            let rc = body + 0.5 * shape.height();
            return (m * (l * l / 12.0 + rc * rc / 2.0), m * rc * rc);
        }
        _ => {
            let r = parent_inner.unwrap_or(0.0);
            (r, 0.0)
        }
    };
    let r2 = ro * ro + ri * ri;
    (m * (r2 / 4.0 + l * l / 12.0), m * r2 / 2.0)
}

/// Structure mass of the parts of `active` stages.
pub fn structure_mass(design: &Design, active: &[usize]) -> MassProps {
    let covered = |mut i: usize| -> bool {
        while let Some(p) = design.components[i].parent {
            if design.components[p].overrides_children {
                return true;
            }
            i = p;
        }
        false
    };
    let mut stages = Vec::new();
    for (si, stage) in design.stages.iter().enumerate() {
        if !active.contains(&si) {
            continue;
        }
        let parts: Vec<MassProps> = design
            .components
            .iter()
            .enumerate()
            .filter(|(i, c)| c.stage == si && !covered(*i) && c.mass > 0.0)
            .map(|(i, c)| {
                let n = design.copies(i);
                let (it, ir) = part_inertia(design, c);
                MassProps::point(c.mass * n, c.x + c.cg, it * n, ir * n)
            })
            .collect();
        let mut s = MassProps::combine(&parts);
        if let Some(m) = stage.mass_override {
            if stage.override_children && s.mass > 0.0 {
                let k = m / s.mass;
                s.i_long *= k;
                s.i_roll *= k;
                s.mass = m;
            } else {
                // Adds to the parts as a point mass at the CG override.
                let at = stage.x + stage.cg_override.unwrap_or(0.5 * stage.length);
                s = MassProps::combine(&[s, MassProps::point(m, at, 0.0, 0.0)]);
            }
        }
        if let Some(cg) = stage.cg_override {
            s.cg = stage.x + cg;
        }
        stages.push(s);
    }
    MassProps::combine(&stages)
}

/// Gravity at latitude `lat` (rad) and height `h` (m), WGS84 with an
/// inverse-square height correction (OpenRocket's model).
pub fn gravity(lat: f64, h: f64) -> f64 {
    let s2 = lat.sin().powi(2);
    let g0 = 9.7803267714 * (1.0 + 0.00193185138639 * s2) / (1.0 - 0.00669437999013 * s2).sqrt();
    let r = 6371000.0;
    g0 * (r / (r + h)).powi(2)
}

#[derive(Debug, Clone)]
struct MotorState<'a> {
    mount: usize,
    stage: usize,
    count: f64,
    /// Motor fore end from the nose tip, m.
    x: f64,
    motor: &'a Motor,
    ignition: EventSpec,
    delay: Option<f64>,
    ignition_time: Option<f64>,
    burned_out: bool,
}

impl MotorState<'_> {
    fn time(&self, t: f64) -> Option<f64> {
        self.ignition_time.map(|i| t - i)
    }
    fn thrust(&self, t0: f64, t1: f64) -> f64 {
        match self.ignition_time {
            Some(i) if !self.burned_out => {
                self.count
                    * self
                        .motor
                        .average_thrust((t0 - i).max(0.0), (t1 - i).max(0.0))
            }
            _ => 0.0,
        }
    }
    fn mass(&self, t: f64) -> MassProps {
        let mt = self.time(t).unwrap_or(0.0);
        let m = self.motor.mass_at(mt) * self.count;
        let (il, ir) = self.motor.inertia_at(mt);
        MassProps::point(
            m,
            self.x + self.motor.cg_at(mt),
            il * self.count,
            ir * self.count,
        )
    }
}

#[derive(Debug, Clone, Copy)]
struct State {
    t: f64,
    pos: V3,
    vel: V3,
    q: Quat,
    omega: V3,
}

struct Deriv {
    acc: V3,
    ang: V3,
    lateral_rate: f64,
    lateral_acc: f64,
    roll_acc: f64,
    /// How fast roll damping settles the spin, 1/s.
    roll_settling: f64,
    out: Sample,
}

#[derive(Debug, Clone, Copy, Default)]
struct Sample {
    airspeed: f64,
    mach: f64,
    aoa: f64,
    thrust: f64,
    drag: f64,
    cd: f64,
    mass: f64,
    cg: f64,
    cp: f64,
    cna: f64,
    cn: f64,
    i_long: f64,
    motor_mass: f64,
    pitch_rate: f64,
    roll_rate: f64,
}

/// Seconds from the burnout of the motor in mount `mount` (component id)
/// to apogee, flown with every ejection charge of the configuration
/// plugged so nothing opens early: the ejection delay that fires at the
/// top. OpenRocket calls this the optimum delay.
pub fn coast_to_apogee(design: &Design, opts: &SimOptions, mount: &str) -> Result<f64, String> {
    let config = opts
        .config
        .clone()
        .or_else(|| design.default_config.clone())
        .ok_or("the design has no flight configuration")?;
    let mut d = design.clone();
    for m in &mut d.motor_mounts {
        if let Some(mm) = m.motors.get_mut(&config) {
            mm.delay = None;
        }
    }
    let t = simulate(&d, opts)?;
    let burnout = t
        .events
        .iter()
        .filter(|e| e.1 == "burnout" && e.2.as_deref() == Some(mount))
        .map(|e| e.0)
        .fold(f64::NAN, f64::max);
    let apogee = t.event_time("apogee").ok_or("the flight has no apogee")?;
    if !burnout.is_finite() {
        return Err("that motor does not burn out in this flight".into());
    }
    Ok((apogee - burnout).max(0.0))
}

/// The listed delay closest to `coast`, preferring the shorter of two
/// equally close ones (a chute open just before apogee is slow too).
pub fn closest_delay(choices: &[f64], coast: f64) -> Option<f64> {
    choices
        .iter()
        .copied()
        .filter(|d| d.is_finite() && *d >= 0.0)
        .min_by(|a, b| {
            let (da, db) = ((a - coast).abs(), (b - coast).abs());
            da.partial_cmp(&db).unwrap().then(a.partial_cmp(b).unwrap())
        })
}

/// Fly a design. Returns the sustainer's trajectory.
pub fn simulate(design: &Design, opts: &SimOptions) -> Result<Trajectory, String> {
    Ok(simulate_all(design, opts)?.swap_remove(0).1)
}

/// Fly a design and every stage that separates from it. Returns each
/// body's name (its stage's) and trajectory, the sustainer first; a
/// separated stage's trajectory starts at its separation.
pub fn simulate_all(
    design: &Design,
    opts: &SimOptions,
) -> Result<Vec<(String, Trajectory)>, String> {
    let with_gusts;
    let opts = if opts.turbulence > 0.0 && opts.gusts.is_none() {
        let mut o = opts.clone();
        o.gusts = Some(std::sync::Arc::new(crate::turbulence::Gusts::new(
            o.gust_seed,
            o.max_time + 10.0,
        )));
        with_gusts = o;
        &with_gusts
    } else {
        opts
    };
    let config = opts.config.as_deref().or(design.default_config.as_deref());

    // Motors of this configuration.
    let mut motors: Vec<MotorState> = Vec::new();
    for m in &design.motor_mounts {
        let Some(mm) = config.and_then(|c| m.motors.get(c)) else {
            continue;
        };
        let Some(curve) = design.motor_for(mm) else {
            return Err(format!(
                "no thrust curve for motor {} {} in the file",
                mm.manufacturer, mm.designation
            ));
        };
        let c = &design.components[m.component];
        motors.push(MotorState {
            mount: m.component,
            stage: c.stage,
            count: m.count as f64 * design.copies(m.component),
            x: c.x + c.length + m.overhang - curve.length,
            motor: curve,
            ignition: mm.ignition.clone().unwrap_or_else(|| m.ignition.clone()),
            delay: mm.delay,
            ignition_time: None,
            burned_out: false,
        });
    }
    if motors.is_empty() {
        return Err("no motors in this flight configuration".into());
    }
    let rod = rod_direction(opts);
    let mut phases: Vec<(Option<usize>, Phase)> = vec![(
        None,
        Phase {
            st: State {
                t: 0.0,
                pos: [0.0; 3],
                vel: [0.0; 3],
                q: Quat::z_to(rod),
                omega: [0.0; 3],
            },
            active: (0..design.stages.len()).collect(),
            motors,
            queue: vec![(0.0, "launch".into(), None)],
            liftoff: false,
            rod_clear: false,
            apogee: false,
            tumbling: false,
            deployed: Vec::new(),
            max_alt: 0.0,
            prev_dt: opts.time_step / 5.0,
            last: Sample::default(),
        },
    )];
    let mut out = Vec::new();
    let mut controls = Controls::new(design, &opts.extensions)?;
    while let Some((stage, ph)) = phases.pop() {
        let own = (stage.is_none() && !controls.is_empty()).then_some(&mut controls);
        let (mut traj, spawned) = fly(design, opts, ph, own)?;
        let name = match stage {
            None => {
                traj.warnings.append(&mut controls.warnings);
                design
                    .stages
                    .first()
                    .map_or("Sustainer".to_string(), |s| s.name.clone())
            }
            Some(s) => design.stages[s].name.clone(),
        };
        out.push((name, traj));
        phases.extend(spawned.into_iter().map(|(s, p)| (Some(s), p)));
    }
    Ok(out)
}

/// The state a body carries from one flight phase to the next: the whole
/// stack at launch, or a stage from the moment it separates.
#[derive(Debug, Clone)]
struct Phase<'a> {
    st: State,
    active: Vec<usize>,
    motors: Vec<MotorState<'a>>,
    queue: Vec<(f64, String, Option<usize>)>,
    liftoff: bool,
    rod_clear: bool,
    apogee: bool,
    tumbling: bool,
    deployed: Vec<usize>,
    max_alt: f64,
    prev_dt: f64,
    last: Sample,
}

/// The wind (m/s, the way the air moves) at a height above the launch
/// site: the mean wind, or OpenRocket's multi-level wind interpolated
/// between levels (as vectors) and held beyond the top and bottom ones.
/// The wind at a height and time: the mean wind plus OpenRocket's
/// pink-noise gust along it (turbulence intensity × mean speed).
pub fn wind_now(opts: &SimOptions, t: f64, height: f64) -> V3 {
    let w = wind_at(opts, height);
    match &opts.gusts {
        Some(g) if opts.turbulence > 0.0 => mul(w, 1.0 + opts.turbulence * g.at(t)),
        _ => w,
    }
}

pub fn wind_at(opts: &SimOptions, height: f64) -> V3 {
    let vec = |speed: f64, from: f64| [-speed * from.sin(), -speed * from.cos(), 0.0];
    let l = &opts.wind_levels;
    match l.len() {
        0 => vec(opts.wind_speed, opts.wind_direction),
        _ if height <= l[0][0] => vec(l[0][1], l[0][2]),
        n if height >= l[n - 1][0] => vec(l[n - 1][1], l[n - 1][2]),
        _ => {
            let i = l.iter().rposition(|x| x[0] <= height).unwrap_or(0);
            let (a, b) = (l[i], l[i + 1]);
            let f = (height - a[0]) / (b[0] - a[0]);
            let (va, vb) = (vec(a[1], a[2]), vec(b[1], b[2]));
            [
                va[0] + f * (vb[0] - va[0]),
                va[1] + f * (vb[1] - va[1]),
                0.0,
            ]
        }
    }
}

fn rod_direction(opts: &SimOptions) -> V3 {
    let az = if opts.launch_into_wind {
        // Into the wind at the pad.
        let w = wind_at(opts, 0.0);
        if w[0] == 0.0 && w[1] == 0.0 {
            opts.wind_direction
        } else {
            (-w[0]).atan2(-w[1])
        }
    } else {
        opts.rod_direction
    };
    [
        opts.rod_angle.sin() * az.sin(),
        opts.rod_angle.sin() * az.cos(),
        opts.rod_angle.cos(),
    ]
}

/// Fly one body until it lands. Returns its trajectory and the stages that
/// separated from it on the way, each ready to fly on its own.
fn fly<'a>(
    design: &'a Design,
    opts: &SimOptions,
    ph: Phase<'a>,
    mut controls: Option<&mut Controls>,
) -> Result<(Trajectory, Vec<(usize, Phase<'a>)>), String> {
    let base = opts;
    let config = opts.config.as_deref().or(design.default_config.as_deref());
    let Phase {
        mut st,
        mut active,
        mut motors,
        mut queue,
        mut liftoff,
        mut rod_clear,
        mut apogee,
        mut tumbling,
        mut deployed,
        mut max_alt,
        mut prev_dt,
        mut last,
    } = ph;
    let mut spawned: Vec<(usize, Phase<'a>)> = Vec::new();
    let r_ref = design.max_radius();
    let a_ref = PI * r_ref * r_ref;
    let l_ref = 2.0 * r_ref;

    let rod = rod_direction(opts);
    let mut traj = Trajectory::default();
    let mut landed = false;
    let mut stopped = false;
    let mut prev_t = st.t;
    // The options with what the controls have changed so far in this flight.
    let mut live = opts.clone();
    if let Some(c) = controls.as_deref_mut() {
        let now = flight_now(&st, &last, 0.0, [false; 4]);
        let todo = c.start(&now, st.q.rotate([0.0, 0.0, 1.0]))?;
        if let Some(p) = todo.position {
            st.pos = p;
        }
        if let Some(v) = todo.velocity {
            st.vel = v;
        }
        carry_out(&todo, opts, &mut live, &mut queue, &motors, st.t, &mut traj);
        stopped = todo.stop;
    }
    let mut descent_cd: Option<f64> = None;

    // Damping multiplier pieces that do not change.
    let body_planform: f64 = design
        .components
        .iter()
        .filter(|c| matches!(c.kind.as_str(), "nosecone" | "transition" | "bodytube"))
        .map(|c| {
            let n = 50;
            let dx = c.length / n as f64;
            (0..n)
                .map(|i| {
                    let r0 = c.geometry.radius_at(i as f64 * dx, c.length).unwrap_or(0.0);
                    let r1 = c
                        .geometry
                        .radius_at((i + 1) as f64 * dx, c.length)
                        .unwrap_or(0.0);
                    (r0 + r1) * dx
                })
                .sum::<f64>()
        })
        .sum();

    let altitude_events = |design: &Design,
                           active: &[usize],
                           deployed: &[usize],
                           q: &mut Vec<(f64, String, Option<usize>)>,
                           t: f64,
                           h0: f64,
                           h1: f64| {
        for (i, c) in design.components.iter().enumerate() {
            if !active.contains(&c.stage) || deployed.contains(&i) {
                continue;
            }
            if let Some(d) = &c.deployment {
                let e = d.get(config);
                if e.event == "altitude" && h0 >= e.altitude && h1 <= e.altitude {
                    q.push((
                        t + (e.delay + opts.variation.deployment_delay).max(0.001),
                        "recoverydevicedeployment".into(),
                        Some(i),
                    ));
                }
            }
        }
    };

    loop {
        // Handle due events, in time order.
        queue.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut to_spawn: Vec<(usize, Vec<usize>)> = Vec::new();
        while let Some(pos) = queue.iter().position(|e| e.0 <= st.t + 1e-9) {
            let (et, kind, src) = queue.remove(pos);
            // Events of stages that have left this body belong to them.
            let owner = src.map(|i| match kind.as_str() {
                "stageseparation" | "stageseparation-start" => None,
                "ignition" | "burnout" => Some(motors[i].stage),
                _ => Some(design.components[i].stage),
            });
            if let Some(Some(o)) = owner {
                if !active.contains(&o) {
                    continue;
                }
            }
            let source = src.map(|i| match kind.as_str() {
                "stageseparation" | "stageseparation-start" => design.stages[i].id.clone(),
                "ignition" | "burnout" => design.components[motors[i].mount].id.clone(),
                _ => design.components[i].id.clone(),
            });
            // `src` is a stage for separations, a motor for ignition and
            // burnout, and a component otherwise.
            let src_stage = src.map(|i| match kind.as_str() {
                "stageseparation" | "stageseparation-start" => i,
                "ignition" | "burnout" => motors[i].stage,
                _ => design.components[i].stage,
            });
            // Motor ignition triggered by this event.
            // The serial stage at the bottom; it and its side boosters light
            // `automatic` motors at launch.
            let bottom = active
                .iter()
                .map(|&a| design.serial_root(a))
                .max()
                .unwrap_or(0);
            for (mi, m) in motors.iter().enumerate() {
                if m.ignition_time.is_some() || !active.contains(&m.stage) {
                    continue;
                }
                let upper_of =
                    |s: Option<usize>| s.and_then(|s| design.stage_above(s)) == Some(m.stage);
                let ev = m.ignition.event.as_str();
                let fire = match ev {
                    "automatic" if design.serial_root(m.stage) == bottom => kind == "launch",
                    "automatic" => kind == "ejectioncharge" && upper_of(src_stage),
                    "launch" => kind == "launch",
                    "ejectioncharge" => kind == "ejectioncharge" && upper_of(src_stage),
                    "burnout" => kind == "burnout" && upper_of(src_stage),
                    _ => false,
                };
                if fire {
                    // Varying the pad ignition would only shift the flight.
                    let extra = if liftoff {
                        opts.variation.ignition_delay
                    } else {
                        0.0
                    };
                    queue.push((
                        (et + m.ignition.delay + extra).max(et),
                        "ignition".into(),
                        Some(mi),
                    ));
                }
            }
            // Stage separation triggered by this event.
            for &s in active.iter().filter(|&&s| design.stage_above(s).is_some()) {
                let Some(sep) = &design.stages[s].separation else {
                    continue;
                };
                let e = sep.get(config);
                let fire = match e.event.as_str() {
                    "upperignition" => kind == "ignition" && src_stage == design.stage_above(s),
                    "ignition" => kind == "ignition" && src_stage == Some(s),
                    "burnout" => kind == "burnout" && src_stage == Some(s),
                    "ejection" => kind == "ejectioncharge" && src_stage == Some(s),
                    "launch" => kind == "launch",
                    _ => false,
                };
                if fire {
                    queue.push((et + e.delay, "stageseparation".into(), Some(s)));
                }
            }
            // Recovery deployment triggered by this event.
            for (i, c) in design.components.iter().enumerate() {
                if !active.contains(&c.stage) || deployed.contains(&i) {
                    continue;
                }
                let Some(d) = &c.deployment else { continue };
                let e = d.get(config);
                let fire = match e.event.as_str() {
                    "launch" => kind == "launch",
                    "ejection" => kind == "ejectioncharge" && src_stage == Some(c.stage),
                    "apogee" => kind == "apogee",
                    "lowerstageseparation" => {
                        kind == "stageseparation"
                            && src_stage.and_then(|s| design.stage_above(s)) == Some(c.stage)
                    }
                    _ => false,
                };
                if fire {
                    queue.push((
                        et + (e.delay + opts.variation.deployment_delay).max(0.001),
                        "recoverydevicedeployment".into(),
                        Some(i),
                    ));
                }
            }
            queue.sort_by(|a, b| a.0.total_cmp(&b.0));
            match kind.as_str() {
                "ignition" => {
                    let mi = src.unwrap();
                    if motors[mi].ignition_time.is_some() || !active.contains(&motors[mi].stage) {
                        continue;
                    }
                    motors[mi].ignition_time = Some(et);
                    let burn = motors[mi].motor.burn_time();
                    // Report the mount as the source of the burnout.
                    queue.push((et + burn, "burnout".into(), Some(mi)));
                    traj.events.push((et, kind, source.clone()));
                }
                "burnout" => {
                    let mi = src.unwrap();
                    motors[mi].burned_out = true;
                    let lit = motors
                        .iter()
                        .any(|m| m.ignition_time.is_some() && !m.burned_out);
                    if !liftoff && !lit && !queue.iter().any(|e| e.1 == "ignition") {
                        traj.warnings
                            .push("the motors burnt out before lift-off".into());
                        landed = true;
                    }
                    if let Some(d) = motors[mi].delay {
                        queue.push((et + d, "ejectioncharge".into(), Some(motors[mi].mount)));
                    }
                    traj.events.push((et, kind, source.clone()));
                }
                "stageseparation" => {
                    let s = src.unwrap();
                    let above = design.stage_above(s);
                    if active.contains(&s) && above.is_some_and(|a| active.contains(&a)) {
                        let dropped = design.stages_dropped_with(s);
                        active.retain(|a| !dropped.contains(a));
                        to_spawn.push((s, dropped));
                        traj.events.push((et, kind, source.clone()));
                    }
                }
                "recoverydevicedeployment" => {
                    let i = src.unwrap();
                    if active.contains(&design.components[i].stage) && !deployed.contains(&i) {
                        deployed.push(i);
                        liftoff = true;
                        descent_cd = None;
                        traj.events.push((et, kind, source.clone()));
                    }
                }
                // A separated stage's own record of leaving the stack.
                "stageseparation-start" => {
                    traj.events
                        .push((et, "stageseparation".into(), source.clone()));
                }
                "launch" | "ejectioncharge" | "apogee" | "liftoff" | "launchrod" => {
                    traj.events.push((et, kind, source.clone()));
                }
                _ => {}
            }
        }
        // The sample just recorded at this instant describes the stack before
        // the separation; drop it so the body's record starts afresh.
        if !to_spawn.is_empty() && traj.time.last() == Some(&st.t) {
            traj.pop();
        }
        // Separated stages fly on from here with everything still pending.
        for (s, dropped) in to_spawn {
            let mut events = queue.clone();
            events.push((st.t, "stageseparation-start".into(), Some(s)));
            spawned.push((
                s,
                Phase {
                    st,
                    active: dropped,
                    motors: motors.clone(),
                    queue: events,
                    liftoff,
                    rod_clear,
                    apogee,
                    tumbling,
                    deployed: deployed.clone(),
                    max_alt,
                    prev_dt,
                    last,
                },
            ));
        }
        if landed || stopped || st.t > opts.max_time {
            break;
        }
        let opts = &live;

        let next_event = queue.iter().map(|e| e.0).fold(f64::INFINITY, f64::min);
        let max_step = (next_event - st.t).max(0.001);
        let old_alt = st.pos[2];

        if !deployed.is_empty() || tumbling {
            // Point-mass descent (OpenRocket's landing and tumble steppers).
            let cd = *descent_cd.get_or_insert_with(|| {
                (if tumbling && deployed.is_empty() {
                    tumble_cd(design, &active, a_ref)
                } else {
                    deployed
                        .iter()
                        .map(|&i| {
                            let c = &design.components[i];
                            match &c.geometry {
                                Geometry::Recovery { cd, area, .. } => {
                                    design.copies(i) * cd.unwrap_or(0.8) * area / a_ref
                                }
                                _ => 0.0,
                            }
                        })
                        .sum::<f64>()
                        * opts.variation.recovery_drag
                }) * opts.variation.drag
            });
            let air = opts
                .atmosphere
                .at(opts.launch_altitude + st.pos[2].max(0.0))
                .ok_or("left the atmosphere model")?;
            let rel = sub(st.vel, wind_now(opts, st.t, st.pos[2]));
            let v = norm(rel);
            let mp = opts.variation.apply(MassProps::combine(&[
                structure_mass(design, &active),
                MassProps::combine(
                    &motors
                        .iter()
                        .filter(|m| active.contains(&m.stage))
                        .map(|m| m.mass(st.t))
                        .collect::<Vec<_>>(),
                ),
            ]));
            let drag_f = cd * 0.5 * air.density * opts.variation.density * v * v * a_ref;
            let mut acc = if v > 0.001 {
                mul(rel, -drag_f / (mp.mass * v))
            } else {
                [0.0; 3]
            };
            acc[2] -= gravity(opts.latitude, opts.launch_altitude + st.pos[2]);
            let jerk = norm(sub(acc, [0.0, 0.0, 0.0])) / prev_dt.max(1e-3);
            let mut dt = 0.5f64.min(if jerk > 1e-9 { 1.0 / jerk } else { 0.5 });
            dt = dt.max(0.001).min(max_step.max(0.001));
            let mut np = add(add(st.pos, mul(st.vel, dt)), mul(acc, dt * dt / 2.0));
            if np[2] < 0.0 && liftoff {
                let (a, v0, z0) = (acc[2], st.vel[2], st.pos[2]);
                let disc = (v0 * v0 - 2.0 * a * z0).max(0.0);
                dt = if a.abs() > 1e-12 {
                    (-v0 - disc.sqrt()) / a
                } else {
                    -z0 / v0
                };
                np = add(add(st.pos, mul(st.vel, dt)), mul(acc, dt * dt / 2.0));
                np[2] = 0.0;
            }
            st.pos = np;
            st.vel = add(st.vel, mul(acc, dt));
            st.t += dt;
            prev_dt = dt;
            last = Sample {
                airspeed: v,
                mach: v / air.speed_of_sound,
                aoa: last.aoa,
                thrust: 0.0,
                drag: drag_f,
                cd: last.cd,
                mass: mp.mass,
                cg: mp.cg,
                cp: last.cp,
                cna: last.cna,
                cn: 0.0,
                i_long: mp.i_long,
                motor_mass: last.motor_mass,
                pitch_rate: 0.0,
                roll_rate: 0.0,
            };
        } else {
            // Rigid-body RK4 step.
            // Thrust is averaged over the step and held for all four stages.
            let step_thrust = |dt: f64| -> f64 {
                motors
                    .iter()
                    .filter(|m| active.contains(&m.stage))
                    .map(|m| m.thrust(st.t, st.t + dt))
                    .sum::<f64>()
                    * opts.variation.thrust
            };
            let deriv = |s: &State, thrust: f64, motors: &[MotorState]| {
                derivative(
                    design,
                    s,
                    thrust,
                    motors,
                    &active,
                    rod,
                    rod_clear,
                    opts,
                    a_ref,
                    l_ref,
                    body_planform,
                )
            };
            let estimate = step_thrust(prev_dt.min(opts.time_step.max(0.001)).max(0.001));
            let mut k1 = deriv(&st, estimate, &motors)?;
            let mut dt = opts.time_step.max(0.001);
            dt = dt.min(max_step);
            if k1.lateral_rate > 1e-12 {
                dt = dt.min(opts.max_angle_step / k1.lateral_rate);
            }
            if k1.lateral_acc > 1e-12 {
                dt = dt.min(4f64.to_radians() / k1.lateral_acc);
            }
            // OpenRocket's limits on turn per step and change of roll rate.
            if k1.out.roll_rate != 0.0 {
                dt = dt.min((2.0 * 28.32f64.to_radians() / k1.out.roll_rate).abs());
            }
            if k1.roll_acc != 0.0 {
                dt = dt.min((2f64.to_radians() / k1.roll_acc).abs());
            }
            // Steps longer than about 2.8 settling times make the spin
            // oscillate about its steady rate instead of settling.
            if k1.roll_settling > 0.0 {
                dt = dt.min(1.0 / k1.roll_settling);
            }
            if !rod_clear {
                dt = dt.min(opts.time_step / 5.0);
                let v = norm(st.vel);
                if v > 1e-9 {
                    dt = dt.min(opts.rod_length / v / 10.0);
                }
            }
            dt = dt.min(1.5 * prev_dt).max(opts.time_step / 20.0);
            // Land exactly on the next event, so nothing is recorded past it
            // with the state from before it.
            if next_event > st.t + 1e-6 {
                dt = dt.min(next_event - st.t);
            }
            let thrust = step_thrust(dt);
            // As OpenRocket: redo k1 only when the estimate was off by >10 %.
            if (thrust - estimate).abs() > 0.1 * estimate + 0.001 {
                k1 = deriv(&st, thrust, &motors)?;
            }
            k1.out.thrust = thrust;
            let stage = |k: &Deriv, base: &State, h: f64| base.advance(k, h);
            let s2 = stage(&k1, &st, dt / 2.0);
            let k2 = deriv(&s2, thrust, &motors)?;
            let s3 = stage(&k2, &st, dt / 2.0);
            let k3 = deriv(&s3, thrust, &motors)?;
            let s4 = stage(&k3, &st, dt);
            let k4 = deriv(&s4, thrust, &motors)?;
            let comb =
                |a: V3, b: V3, c: V3, d: V3| mul(add(add(a, d), mul(add(b, c), 2.0)), dt / 6.0);
            let dv = comb(k1.acc, k2.acc, k3.acc, k4.acc);
            let dp = comb(st.vel, s2.vel, s3.vel, s4.vel);
            let dw = comb(k1.ang, k2.ang, k3.ang, k4.ang);
            let dq = comb(st.omega, s2.omega, s3.omega, s4.omega);
            st.vel = add(st.vel, dv);
            st.pos = add(st.pos, dp);
            st.omega = add(st.omega, dw);
            st.q = Quat::rotation(dq).mul(st.q).normalized();
            st.t += dt;
            prev_dt = dt;
            last = k4.out;
            last.thrust = thrust;
        }

        // Record.
        traj.time.push(st.t);
        traj.altitude.push(st.pos[2]);
        traj.velocity_z.push(st.vel[2]);
        traj.airspeed.push(last.airspeed);
        traj.mach.push(last.mach);
        traj.aoa.push(last.aoa);
        traj.thrust.push(last.thrust);
        traj.drag_force.push(last.drag);
        traj.cd_axial.push(last.cd);
        traj.mass.push(last.mass);
        traj.cg.push(last.cg);
        traj.cp.push(last.cp);
        traj.cna.push(last.cna);
        traj.cn.push(last.cn);
        traj.i_long.push(last.i_long);
        traj.motor_mass.push(last.motor_mass);
        traj.pitch_rate.push(last.pitch_rate);
        traj.roll_rate.push(last.roll_rate);
        traj.velocity_total.push(norm(st.vel));
        traj.position_xy.push(st.pos[0].hypot(st.pos[1]));
        traj.position_en = [st.pos[0], st.pos[1]];

        // Flight checks that raise events.
        if !landed {
            altitude_events(
                design, &active, &deployed, &mut queue, st.t, old_alt, st.pos[2],
            );
        }
        max_alt = max_alt.max(st.pos[2]);
        if !liftoff {
            if st.pos[2] < 0.0 {
                st.pos = [0.0; 3];
                st.vel = [0.0; 3];
            }
            if st.pos[2] > 0.02 {
                liftoff = true;
                queue.push((st.t, "liftoff".into(), None));
            }
        } else if st.pos[2] < 1e-9 && !landed {
            landed = true;
            traj.events.push((st.t, "groundhit".into(), None));
        }
        if liftoff && !rod_clear && norm(st.pos) > opts.rod_length {
            rod_clear = true;
            queue.push((st.t, "launchrod".into(), None));
        }
        if !apogee && st.pos[2] < max_alt - 0.01 {
            apogee = true;
            queue.push((prev_t, "apogee".into(), None));
        }
        if !tumbling
            && deployed.is_empty()
            && last.cg > last.cp
            && last.aoa > 30f64.to_radians()
            && (apogee || !active.contains(&0) || active.len() > 1)
            && apogee
        {
            tumbling = true;
            descent_cd = None;
            traj.events.push((st.t, "tumble".into(), None));
        }
        if let Some(c) = controls.as_deref_mut().filter(|_| !landed) {
            let burning = motors
                .iter()
                .any(|m| active.contains(&m.stage) && m.ignition_time.is_some() && !m.burned_out);
            let now = flight_now(
                &st,
                &last,
                st.t - prev_t,
                [burning, liftoff, rod_clear, apogee],
            );
            let todo = c.step(&now)?;
            if let Some(p) = todo.position {
                st.pos = p;
            }
            if let Some(v) = todo.velocity {
                st.vel = v;
            }
            if todo.drag.is_some() {
                descent_cd = None;
            }
            carry_out(&todo, base, &mut live, &mut queue, &motors, st.t, &mut traj);
            stopped = todo.stop;
        }
        prev_t = st.t;
    }
    if let Some(c) = controls {
        let burning = motors
            .iter()
            .any(|m| m.ignition_time.is_some() && !m.burned_out);
        let todo = c.end(&flight_now(
            &st,
            &last,
            0.0,
            [burning, liftoff, rod_clear, apogee],
        ))?;
        traj.note(&todo.notes);
    }
    traj.events.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok((traj, spawned))
}

/// The flight as a script sees it. `flags`: motor burning, lifted off, off
/// the rail, past apogee.
fn flight_now(st: &State, last: &Sample, step: f64, flags: [bool; 4]) -> Flight {
    let axis = st.q.rotate([0.0, 0.0, 1.0]);
    Flight {
        time: st.t,
        step,
        position: st.pos,
        velocity: st.vel,
        rotation: st.omega,
        airspeed: last.airspeed,
        mach: last.mach,
        aoa: last.aoa,
        tilt: axis[2].clamp(-1.0, 1.0).acos(),
        roll_rate: last.roll_rate,
        thrust: last.thrust,
        drag: last.drag,
        mass: last.mass,
        motor_burning: flags[0],
        liftoff: flags[1],
        rod_cleared: flags[2],
        apogee: flags[3],
    }
}

/// Turns a script's commands into events and changed flight options.
fn carry_out(
    todo: &Commands,
    base: &SimOptions,
    live: &mut SimOptions,
    queue: &mut Vec<(f64, String, Option<usize>)>,
    motors: &[MotorState],
    t: f64,
    traj: &mut Trajectory,
) {
    for (i, angle) in &todo.cant {
        match live.cants.iter_mut().find(|c| c.0 == *i) {
            Some(c) => c.1 = *angle,
            None => live.cants.push((*i, *angle)),
        }
    }
    if let Some(k) = todo.drag {
        live.variation.drag = base.variation.drag * k;
    }
    if let Some(k) = todo.thrust {
        live.variation.thrust = base.variation.thrust * k;
    }
    for i in &todo.deploy {
        queue.push((t, "recoverydevicedeployment".into(), Some(*i)));
    }
    for (mi, m) in motors.iter().enumerate() {
        if todo.ignite.contains(&m.mount) {
            queue.push((t, "ignition".into(), Some(mi)));
        }
    }
    for s in &todo.separate {
        queue.push((t, "stageseparation".into(), Some(*s)));
    }
    traj.note(&todo.notes);
}

impl State {
    fn advance(&self, k: &Deriv, h: f64) -> State {
        State {
            t: self.t + h,
            pos: add(self.pos, mul(self.vel, h)),
            vel: add(self.vel, mul(k.acc, h)),
            q: Quat::rotation(mul(self.omega, h)).mul(self.q).normalized(),
            omega: add(self.omega, mul(k.ang, h)),
        }
    }
}

/// Drag of a tumbling body (OpenRocket's tumble stepper).
fn tumble_cd(design: &Design, active: &[usize], a_ref: f64) -> f64 {
    let fin_eff = [0.0, 0.5, 1.0, 1.41, 1.81, 1.73, 1.90, 1.85];
    let (mut a_fins, mut a_body) = (0.0, 0.0);
    for (i, c) in design.components.iter().enumerate() {
        if !active.contains(&c.stage) {
            continue;
        }
        let n = design.copies(i);
        match &c.geometry {
            Geometry::FinSet { count, shape, .. } => {
                let k = (*count as usize).min(fin_eff.len() - 1);
                a_fins += n * shape.area() * fin_eff[k];
            }
            _ if matches!(c.kind.as_str(), "nosecone" | "transition" | "bodytube") => {
                let m = 50;
                let dx = c.length / m as f64;
                a_body += n
                    * (0..m)
                        .map(|j| {
                            let r0 = c.geometry.radius_at(j as f64 * dx, c.length).unwrap_or(0.0);
                            let r1 = c
                                .geometry
                                .radius_at((j + 1) as f64 * dx, c.length)
                                .unwrap_or(0.0);
                            (r0 + r1) * dx
                        })
                        .sum::<f64>();
            }
            _ => {}
        }
    }
    (1.42 * a_fins + 0.56 * a_body) / a_ref
}

#[allow(clippy::too_many_arguments)]
fn derivative(
    design: &Design,
    s: &State,
    thrust: f64,
    motors: &[MotorState],
    active: &[usize],
    rod: V3,
    rod_clear: bool,
    opts: &SimOptions,
    a_ref: f64,
    l_ref: f64,
    body_planform: f64,
) -> Result<Deriv, String> {
    let alt = opts.launch_altitude + s.pos[2];
    let air = opts
        .atmosphere
        .at(alt.max(-1000.0))
        .ok_or("left the atmosphere model")?;
    let air_rel = sub(s.vel, wind_now(opts, s.t, s.pos[2]));
    let body = s.q.inv_rotate(air_rel);
    let lat = body[0].hypot(body[1]);
    let v = norm(body);
    let theta = if lat > 1e-4 {
        body[1].atan2(body[0])
    } else {
        0.0
    };
    let aoa = if v > 0.01 {
        (body[2] / v).clamp(-1.0, 1.0).acos()
    } else {
        0.0
    };
    let mach = v / air.speed_of_sound;

    // Mass.
    let live: Vec<&MotorState> = motors
        .iter()
        .filter(|m| active.contains(&m.stage))
        .collect();
    let structure = structure_mass(design, active);
    let motor_mp = MassProps::combine(&live.iter().map(|m| m.mass(s.t)).collect::<Vec<_>>());
    let mp = opts
        .variation
        .apply(MassProps::combine(&[structure, motor_mp]));

    // Aerodynamics.
    let var = &opts.variation;
    let q = 0.5 * air.density * var.density * v * v;
    let lift = normal_force_with(design, mach, aoa, Some(theta), active, opts.interference);
    let cna = lift.cna * var.normal_force;
    let cn = cna * aoa.min(PI / 2.0);
    let cp = if lift.cp.is_finite() { lift.cp } else { mp.cg };
    let d = drag(
        design,
        mach,
        v,
        kinematic_viscosity(air.temperature, air.pressure * var.density),
        active,
    );
    let cd_axial = axial_cd(aoa, d.total()) * var.drag;
    let drag_force = cd_axial * q * a_ref;
    let f_n = cn * q * a_ref;

    // Rotation rates in the flow frame.
    let rot = s.q.inv_rotate(s.omega);
    let (ct, stt) = (theta.cos(), theta.sin());
    let rot_flow = [
        ct * rot[0] + stt * rot[1],
        -stt * rot[0] + ct * rot[1],
        rot[2],
    ];
    let (pitch_rate, yaw_rate) = if lat < 0.001 {
        (0.0, 0.0)
    } else {
        (rot_flow[1], rot_flow[0])
    };
    let lateral_rate = pitch_rate.hypot(yaw_rate);

    // Linear acceleration in the flow frame, then to world.
    let a_flow = [-f_n / mp.mass, 0.0, (thrust - drag_force) / mp.mass];
    let a_body = [
        ct * a_flow[0] - stt * a_flow[1],
        stt * a_flow[0] + ct * a_flow[1],
        a_flow[2],
    ];
    let mut acc = s.q.rotate(a_body);
    acc[2] -= gravity(opts.latitude, alt);

    let (ang, lateral_acc, roll_acc, roll_settling) = if !rod_clear {
        // Held on the rail: only motion along it.
        acc = mul(
            rod,
            dot(acc, rod).max(if s.pos[2] <= 0.0 { 0.0 } else { f64::MIN }),
        );
        ([0.0; 3], 0.0, 0.0, 0.0)
    } else {
        let mut cm = cn * (cp - mp.cg) / l_ref;
        // Pitch damping (OpenRocket's empirical body and fin terms, ×3).
        let length = design.length();
        let dbar = if length > 0.0 {
            body_planform / length
        } else {
            0.0
        };
        let mut damp = 0.275 * dbar / (a_ref * l_ref) * (mp.cg.powi(4) + (length - mp.cg).powi(4));
        for (i, c) in design.components.iter().enumerate() {
            if !active.contains(&c.stage) {
                continue;
            }
            if let Geometry::FinSet { count, shape, .. } = &c.geometry {
                let g = fin_geometry(shape);
                let mid = c.x + g.mac_lead + 0.5 * g.mac_length;
                damp += 0.6
                    * design.copies(i)
                    * (*count).min(4) as f64
                    * g.area
                    * (mid - mp.cg).abs().powi(3)
                    / (a_ref * l_ref);
            }
        }
        damp *= 3.0;
        if v > 1e-9 {
            let pd = (damp * (pitch_rate / v).powi(2)).min(cm.abs());
            cm -= pitch_rate.signum() * pd;
        }
        // A normal-force variation scales the moment and its damping alike.
        cm *= var.normal_force;
        let mom_y = cm * q * a_ref * l_ref;
        // Yaw damping acts against the yaw rate.
        let mom_x = if v > 1e-9 {
            -yaw_rate.signum()
                * (damp * (yaw_rate / v).powi(2))
                * q
                * a_ref
                * l_ref
                * var.normal_force
        } else {
            0.0
        };
        let (turn, brake) = roll_moment(design, mach, v, aoa, rot[2], active, &|i, own| {
            opts.cants.iter().find(|c| c.0 == i).map_or(own, |c| c.1)
        });
        let per_moment = if mp.i_roll > 0.0 {
            q * a_ref * l_ref * var.normal_force / mp.i_roll
        } else {
            0.0
        };
        let roll_acc = (turn - brake) * per_moment;
        let roll_settling = if rot[2] != 0.0 {
            brake / rot[2] * per_moment
        } else {
            0.0
        };
        let w_flow = [mom_x / mp.i_long, mom_y / mp.i_long, 0.0];
        let w_body = [
            ct * w_flow[0] - stt * w_flow[1],
            stt * w_flow[0] + ct * w_flow[1],
            roll_acc,
        ];
        let la = w_flow[0].abs().max(w_flow[1].abs());
        (s.q.rotate(w_body), la, roll_acc, roll_settling)
    };

    Ok(Deriv {
        acc,
        ang,
        lateral_rate,
        lateral_acc,
        roll_acc,
        roll_settling,
        out: Sample {
            airspeed: v,
            mach,
            aoa,
            thrust,
            drag: drag_force,
            cd: cd_axial,
            mass: mp.mass,
            cg: mp.cg,
            cp,
            cna,
            cn,
            i_long: mp.i_long,
            motor_mass: motor_mp.mass,
            pitch_rate: lateral_rate,
            roll_rate: rot[2],
        },
    })
}
