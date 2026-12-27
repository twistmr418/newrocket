//! In-flight control: OpenRocket's simulation extensions.
//!
//! A flight can start in the air, stop early, steer a fin set with a roll
//! controller, or run a JavaScript of the user's own after every step.
//! Scripts written for OpenRocket's scripting extension run as they are as
//! long as they keep to the calls in `prelude.js`; anything else stops the
//! flight with a message, so a script is never half obeyed. Scripts can't
//! reach files, the network or anything outside the flight.
//!
//! As a simplification, controls act on the main body only: stages that
//! have separated fly on without them.

use crate::design::{Design, Extension};
use boa_engine::{Context, Source};
use serde::{Deserialize, Serialize};

const PRELUDE: &str = include_str!("prelude.js");

/// Most passes through one loop in a script before it is taken to hang.
const LOOP_LIMIT: u64 = 200_000;

/// The rocket as a script sees it: SI units, angles in radians.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Flight {
    pub time: f64,
    pub step: f64,
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub rotation: [f64; 3],
    pub airspeed: f64,
    pub mach: f64,
    pub aoa: f64,
    /// Angle between the rocket's axis and vertical.
    pub tilt: f64,
    pub roll_rate: f64,
    pub thrust: f64,
    pub drag: f64,
    pub mass: f64,
    pub motor_burning: bool,
    pub liftoff: bool,
    pub rod_cleared: bool,
    pub apogee: bool,
}

/// What a script asked for since the last step.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Commands {
    pub position: Option<[f64; 3]>,
    pub velocity: Option<[f64; 3]>,
    /// Cant of fin sets: (component, rad).
    pub cant: Vec<(usize, f64)>,
    /// Components to deploy, motor mounts to light, stages to drop.
    pub deploy: Vec<usize>,
    pub ignite: Vec<usize>,
    pub separate: Vec<usize>,
    /// Factors on drag and thrust from here on.
    pub drag: Option<f64>,
    pub thrust: Option<f64>,
    pub stop: bool,
    pub notes: Vec<String>,
}

/// OpenRocket's roll controller: a PI controller on the roll rate that
/// turns one fin set at a limited speed (its RollControl example).
#[derive(Debug, Clone)]
struct RollControl {
    fins: usize,
    start: f64,
    set_point: f64,
    fin_rate: f64,
    max_angle: f64,
    kp: f64,
    ki: f64,
    integral: f64,
    position: f64,
    before: f64,
}

impl RollControl {
    fn step(&mut self, t: f64, roll_rate: f64) -> Option<f64> {
        let dt = t - self.before;
        self.before = t;
        if t < self.start {
            return None;
        }
        let error = self.set_point - roll_rate;
        self.integral += error * dt;
        let want = self.kp * error + self.ki * self.integral;
        let turn = self.fin_rate * dt;
        self.position = want
            .clamp(self.position - turn, self.position + turn)
            .clamp(-self.max_angle, self.max_angle);
        Some(self.position)
    }
}

/// Everything that acts on one flight.
#[derive(Default)]
pub struct Controls {
    air_start: Option<(f64, f64)>,
    stop: Option<(f64, usize)>,
    steps: usize,
    roll: Vec<RollControl>,
    scripts: Vec<Context>,
    pub warnings: Vec<String>,
}

/// What an extension is, whatever package its id names.
pub fn kind(id: &str) -> &str {
    id.rsplit('.').next().unwrap_or(id)
}

fn failed(e: impl std::fmt::Display) -> String {
    format!("the flight script failed: {e}")
}

impl Controls {
    pub fn new(design: &Design, extensions: &[Extension]) -> Result<Controls, String> {
        let mut out = Controls::default();
        for e in extensions {
            let num = |k: &str, default: f64| {
                e.entries
                    .get(k)
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .filter(|v| v.is_finite())
                    .unwrap_or(default)
            };
            match kind(&e.id) {
                "AirStart" => {
                    out.air_start =
                        Some((num("launchAltitude", 100.0), num("launchVelocity", 50.0)));
                }
                "StopSimulation" => {
                    out.stop = Some((num("stopTime", 10.0), num("stopStep", 5000.0) as usize));
                }
                "RollControl" => {
                    let name = e
                        .entries
                        .get("controlFinName")
                        .map_or("CONTROL", String::as_str);
                    let fins = design
                        .components
                        .iter()
                        .position(|c| c.name == name && c.kind.ends_with("finset"))
                        .ok_or_else(|| {
                            format!("roll control: there is no fin set named '{name}'")
                        })?;
                    out.roll.push(RollControl {
                        fins,
                        start: num("startTime", 0.5),
                        set_point: num("setPoint", 0.0),
                        fin_rate: num("finRate", 10f64.to_radians()),
                        max_angle: num("maxFinAngle", 15f64.to_radians()),
                        kp: num("KP", 0.007),
                        ki: num("KI", 0.2),
                        integral: 0.0,
                        position: 0.0,
                        before: 0.0,
                    });
                }
                "ScriptingExtension" => {
                    let source = e.entries.get("script").map_or("", String::as_str);
                    let language = e
                        .entries
                        .get("language")
                        .map_or("JavaScript", String::as_str);
                    if source.trim().is_empty()
                        || e.entries.get("enabled").is_some_and(|v| v == "false")
                    {
                        continue;
                    }
                    if !matches!(
                        language.to_ascii_lowercase().as_str(),
                        "javascript" | "ecmascript" | "js" | "graal.js" | "nashorn"
                    ) {
                        out.warnings.push(format!(
                            "the flight's {language} script was not run: only JavaScript is supported"
                        ));
                        continue;
                    }
                    out.scripts.push(load(design, source)?);
                }
                // These only print or save; damping is always computed.
                "CSVSave" | "PrintSimulation" | "DampingMoment" => {}
                other => out.warnings.push(format!(
                    "the OpenRocket simulation extension '{other}' is not modelled"
                )),
            }
        }
        Ok(out)
    }

    pub fn is_empty(&self) -> bool {
        self.air_start.is_none()
            && self.stop.is_none()
            && self.roll.is_empty()
            && self.scripts.is_empty()
    }

    /// Commands before the first step. `axis` is the way the rocket points.
    pub fn start(&mut self, f: &Flight, axis: [f64; 3]) -> Result<Commands, String> {
        let mut c = self.call("start", f)?;
        if let Some((height, speed)) = self.air_start {
            c.position = Some([0.0, 0.0, height]);
            c.velocity = Some(axis.map(|a| a * speed));
        }
        Ok(c)
    }

    /// Commands after a step.
    pub fn step(&mut self, f: &Flight) -> Result<Commands, String> {
        self.steps += 1;
        let mut c = self.call("step", f)?;
        for r in &mut self.roll {
            if let Some(a) = r.step(f.time, f.roll_rate) {
                c.cant.push((r.fins, a));
            }
        }
        if let Some((time, steps)) = self.stop {
            c.stop |= f.time >= time || self.steps >= steps;
        }
        Ok(c)
    }

    pub fn end(&mut self, f: &Flight) -> Result<Commands, String> {
        self.call("end", f)
    }

    fn call(&mut self, hook: &str, f: &Flight) -> Result<Commands, String> {
        let mut all = Commands::default();
        if self.scripts.is_empty() {
            return Ok(all);
        }
        let state = serde_json::to_string(f).map_err(failed)?;
        let code = format!("__rocketcooker.{hook}({state})");
        for s in &mut self.scripts {
            let v = s.eval(Source::from_bytes(&code)).map_err(explain)?;
            let text = v
                .as_string()
                .map(|t| t.to_std_string_escaped())
                .ok_or_else(|| failed("no answer"))?;
            let c: Commands = serde_json::from_str(&text)
                .map_err(|_| failed("it gave a value that is not a number"))?;
            all.position = c.position.or(all.position);
            all.velocity = c.velocity.or(all.velocity);
            all.cant.extend(c.cant);
            all.deploy.extend(c.deploy);
            all.ignite.extend(c.ignite);
            all.separate.extend(c.separate);
            all.drag = c.drag.or(all.drag);
            all.thrust = c.thrust.or(all.thrust);
            all.stop |= c.stop;
            all.notes.extend(c.notes);
        }
        Ok(all)
    }
}

/// The first line of a script error, with a hint for OpenRocket calls that
/// are missing here.
fn explain(e: boa_engine::JsError) -> String {
    let text = e.to_string();
    let text = text.lines().next().unwrap_or("unknown error").trim();
    if text.contains("not a callable function") {
        failed(format!(
            "{text}. It may use a part of OpenRocket that RocketCooker doesn't have"
        ))
    } else if text.contains("maximum number of iteration") {
        failed("a loop in it never ends")
    } else if text.contains("abrupt end") {
        failed("it ends too soon: a closing bracket is probably missing")
    } else {
        failed(text.trim_end_matches("(native)").trim_end())
    }
}

/// Starts a script: the calls it may use, the rocket's parts, then its own
/// top-level code.
fn load(design: &Design, source: &str) -> Result<Context, String> {
    let mut js = Context::default();
    let limits = js.runtime_limits_mut();
    limits.set_loop_iteration_limit(LOOP_LIMIT);
    limits.set_recursion_limit(256);
    let parts: Vec<_> = design
        .components
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let cant = match &c.geometry {
                crate::design::Geometry::FinSet { cant, .. } => Some(*cant),
                _ => None,
            };
            let mount = design.motor_mounts.iter().any(|m| m.component == i);
            serde_json::json!({
                "index": i, "name": c.name, "kind": c.kind, "cant": cant,
                "deploys": c.deployment.is_some(), "mount": mount,
            })
        })
        .collect();
    let stages: Vec<_> = design.stages.iter().map(|s| &s.name).collect();
    let setup = serde_json::json!({ "parts": parts, "stages": stages });
    js.eval(Source::from_bytes(PRELUDE)).map_err(explain)?;
    js.eval(Source::from_bytes(&format!(
        "__rocketcooker.setup({setup})"
    )))
    .map_err(explain)?;
    js.eval(Source::from_bytes(source)).map_err(explain)?;
    js.eval(Source::from_bytes("__rocketcooker.check()"))
        .map_err(explain)?;
    Ok(js)
}

/// Reads a script without flying it, to report mistakes as it is saved.
pub fn check_script(design: &Design, source: &str) -> Result<(), String> {
    load(design, source).map(|_| ())
}
