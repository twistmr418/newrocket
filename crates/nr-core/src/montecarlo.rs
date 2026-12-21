//! Monte Carlo dispersion: the same flight many times with wind, launcher
//! and model uncertainties sampled per run, as OpenRocket 26's landing
//! dispersion does it (same parameters, distributions and statistics).
//!
//! Each parameter draws from its own random stream, so changing one
//! spread leaves the others' samples unchanged. Runs use every CPU.

use crate::design::Design;
use crate::sim::{simulate_all, SimOptions, Variation};

/// How a parameter is spread. `spread` is the standard deviation for
/// `Normal` and `LogNormal` (of the log), the half-width for `Uniform`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Distribution {
    Normal,
    Uniform,
    /// Only for multipliers: 1 + variation stays positive.
    LogNormal,
}

/// What is varied. Units: m/s for wind speed, rad for angles, m for the
/// CG shift, s for delays, and fractions for multipliers (0.05 = 5 %).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Parameter {
    WindSpeed,
    WindDirection,
    AirDensity,
    LaunchGuideAngle,
    LaunchGuideDirection,
    TotalMass,
    CgAxial,
    AxialDrag,
    NormalForce,
    Thrust,
    IgnitionDelay,
    RecoveryDrag,
    DeploymentDelay,
}

impl Parameter {
    pub const ALL: [Parameter; 13] = [
        Parameter::WindSpeed,
        Parameter::WindDirection,
        Parameter::AirDensity,
        Parameter::LaunchGuideAngle,
        Parameter::LaunchGuideDirection,
        Parameter::TotalMass,
        Parameter::CgAxial,
        Parameter::AxialDrag,
        Parameter::NormalForce,
        Parameter::Thrust,
        Parameter::IgnitionDelay,
        Parameter::RecoveryDrag,
        Parameter::DeploymentDelay,
    ];

    /// OpenRocket's XML name (`wind_speed`, `cg_axial`, …).
    pub fn xml_name(self) -> &'static str {
        match self {
            Parameter::WindSpeed => "wind_speed",
            Parameter::WindDirection => "wind_direction",
            Parameter::AirDensity => "air_density",
            Parameter::LaunchGuideAngle => "launch_guide_angle",
            Parameter::LaunchGuideDirection => "launch_guide_direction",
            Parameter::TotalMass => "total_mass",
            Parameter::CgAxial => "cg_axial",
            Parameter::AxialDrag => "axial_drag",
            Parameter::NormalForce => "normal_force",
            Parameter::Thrust => "thrust",
            Parameter::IgnitionDelay => "ignition_delay",
            Parameter::RecoveryDrag => "recovery_drag",
            Parameter::DeploymentDelay => "deployment_delay",
        }
    }

    pub fn from_xml_name(s: &str) -> Option<Parameter> {
        Parameter::ALL.into_iter().find(|p| p.xml_name() == s)
    }

    /// Whether the variation multiplies a model quantity.
    pub fn is_multiplier(self) -> bool {
        matches!(
            self,
            Parameter::AirDensity
                | Parameter::TotalMass
                | Parameter::AxialDrag
                | Parameter::NormalForce
                | Parameter::Thrust
                | Parameter::RecoveryDrag
        )
    }
}

impl Distribution {
    pub fn from_xml_name(s: &str) -> Option<Distribution> {
        match s {
            "normal" => Some(Distribution::Normal),
            "uniform" => Some(Distribution::Uniform),
            "log_normal" => Some(Distribution::LogNormal),
            _ => None,
        }
    }

    fn sample(self, rng: &mut Rng, spread: f64) -> f64 {
        if spread == 0.0 {
            return 0.0;
        }
        match self {
            Distribution::Normal => rng.gaussian() * spread,
            Distribution::Uniform => (2.0 * rng.uniform() - 1.0) * spread,
            Distribution::LogNormal => (rng.gaussian() * spread).exp_m1(),
        }
    }
}

/// Number of runs, seed and the spread of each varied parameter.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    pub runs: usize,
    pub seed: u64,
    pub uncertainties: Vec<(Parameter, Distribution, f64)>,
}

impl Settings {
    /// A starting point for a club launch when nothing better is known:
    /// gusts of ±1 m/s and ±10°, a hand-aimed rail (1°, 5°), parts weighed
    /// to 2 %, drag and lift models good to 5 % and 3 %, motor impulse to
    /// 3 %, parachutes to 10 % and charge timing to 0.3 s. These are our
    /// assumptions, not measured values; set your own when you have them.
    pub fn typical() -> Settings {
        use Distribution::*;
        use Parameter::*;
        Settings {
            runs: 200,
            seed: 1,
            uncertainties: vec![
                (WindSpeed, Normal, 1.0),
                (WindDirection, Normal, 10f64.to_radians()),
                (AirDensity, Normal, 0.02),
                (LaunchGuideAngle, Normal, 1f64.to_radians()),
                (LaunchGuideDirection, Normal, 5f64.to_radians()),
                (TotalMass, Normal, 0.02),
                (CgAxial, Normal, 0.005),
                (AxialDrag, Normal, 0.05),
                (NormalForce, Normal, 0.03),
                (Thrust, Normal, 0.03),
                (IgnitionDelay, Normal, 0.1),
                (RecoveryDrag, Normal, 0.1),
                (DeploymentDelay, Normal, 0.3),
            ],
        }
    }
}

/// SplitMix64 with Box–Muller normals: small, fast and reproducible.
#[derive(Clone, Debug)]
struct Rng(u64, Option<f64>);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed, None)
    }
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    /// Uniform in [0, 1).
    fn uniform(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn gaussian(&mut self) -> f64 {
        if let Some(g) = self.1.take() {
            return g;
        }
        let u1 = 1.0 - self.uniform();
        let u2 = self.uniform();
        let r = (-2.0 * u1.ln()).sqrt();
        let a = std::f64::consts::TAU * u2;
        self.1 = Some(r * a.sin());
        r * a.cos()
    }
}

/// One sampled set of variations.
#[derive(Clone, Debug, Default)]
pub struct Sample {
    pub values: Vec<(Parameter, f64)>,
    /// Seed of this run's wind gusts (each run meets different gusts).
    pub gust_seed: i32,
}

impl Sample {
    pub fn get(&self, p: Parameter) -> f64 {
        self.values.iter().find(|v| v.0 == p).map_or(0.0, |v| v.1)
    }

    /// The flight options of this run: `base` with the sample applied.
    pub fn apply(&self, base: &SimOptions) -> SimOptions {
        use Parameter::*;
        let mut o = base.clone();
        o.gust_seed = self.gust_seed;
        o.gusts = None;
        let mult = |p| (1.0 + self.get(p)).max(0.01);
        o.rod_angle += self.get(LaunchGuideAngle);
        o.wind_speed = (o.wind_speed + self.get(WindSpeed)).max(0.0);
        o.wind_direction += self.get(WindDirection);
        for l in &mut o.wind_levels {
            l[1] = (l[1] + self.get(WindSpeed)).max(0.0);
            l[2] += self.get(WindDirection);
        }
        // "Into the wind" follows the varied wind; the aiming error adds on.
        let intended = if o.launch_into_wind {
            o.wind_direction
        } else {
            o.rod_direction
        };
        o.launch_into_wind = false;
        o.rod_direction = intended + self.get(LaunchGuideDirection);
        o.variation = Variation {
            density: mult(AirDensity),
            mass: mult(TotalMass),
            cg_shift: self.get(CgAxial),
            drag: mult(AxialDrag),
            normal_force: mult(NormalForce),
            thrust: mult(Thrust),
            recovery_drag: mult(RecoveryDrag),
            ignition_delay: self.get(IgnitionDelay),
            deployment_delay: self.get(DeploymentDelay),
        };
        o
    }
}

/// Draws the samples of all runs, one random stream per parameter.
pub fn samples(settings: &Settings) -> Vec<Sample> {
    let mut seeds = Rng::new(settings.seed);
    let mut streams: Vec<Rng> = Parameter::ALL
        .iter()
        .map(|_| Rng::new(seeds.next_u64()))
        .collect();
    let mut gusts = Rng::new(seeds.next_u64());
    (0..settings.runs)
        .map(|_| Sample {
            gust_seed: gusts.next_u64() as i32,
            values: Parameter::ALL
                .iter()
                .zip(streams.iter_mut())
                .map(|(&p, rng)| {
                    let v = settings
                        .uncertainties
                        .iter()
                        .find(|u| u.0 == p)
                        .map_or(0.0, |&(_, d, s)| d.sample(rng, s));
                    (p, v)
                })
                .collect(),
        })
        .collect()
}

/// Where one body came down in one run, m east and north of the pad.
#[derive(Clone, Debug, PartialEq)]
pub struct Landing {
    pub body: String,
    pub east: f64,
    pub north: f64,
    /// Vertical speed at touchdown, m/s.
    pub speed: f64,
}

/// Results of one run (the main body's flight, plus every landing).
#[derive(Clone, Debug, Default)]
pub struct Run {
    pub sample: Sample,
    pub apogee: f64,
    pub max_velocity: f64,
    pub max_mach: f64,
    pub max_acceleration: f64,
    pub time_to_apogee: f64,
    pub flight_time: f64,
    pub landing_velocity: f64,
    pub landings: Vec<Landing>,
    pub error: Option<String>,
}

/// Mean, sample standard deviation and nearest-rank quantiles.
#[derive(Clone, Debug, PartialEq)]
pub struct Stats {
    pub n: usize,
    pub mean: f64,
    pub sd: f64,
    pub min: f64,
    pub max: f64,
    sorted: Vec<f64>,
}

impl Stats {
    pub fn from(values: impl IntoIterator<Item = f64>) -> Option<Stats> {
        let mut v: Vec<f64> = values.into_iter().filter(|x| x.is_finite()).collect();
        if v.is_empty() {
            return None;
        }
        v.sort_by(f64::total_cmp);
        let n = v.len();
        let mean = v.iter().sum::<f64>() / n as f64;
        let sd = if n > 1 {
            (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt()
        } else {
            0.0
        };
        Some(Stats {
            n,
            mean,
            sd,
            min: v[0],
            max: v[n - 1],
            sorted: v,
        })
    }

    /// Nearest-rank quantile, `p` in (0, 1].
    pub fn quantile(&self, p: f64) -> f64 {
        let i = ((p * self.n as f64).ceil() as usize).clamp(1, self.n) - 1;
        self.sorted[i]
    }
}

/// Landing spread of one body: mean point, covariance ellipse and the
/// radius about the mean that holds a given share of the landings.
#[derive(Clone, Debug, PartialEq)]
pub struct Dispersion {
    pub body: String,
    pub n: usize,
    pub mean_east: f64,
    pub mean_north: f64,
    /// Standard deviations along the ellipse's axes, m, and the bearing of
    /// the major axis, rad clockwise from north.
    pub sigma_major: f64,
    pub sigma_minor: f64,
    pub major_bearing: f64,
    distances: Vec<f64>,
}

impl Dispersion {
    pub fn from(body: &str, points: &[(f64, f64)]) -> Option<Dispersion> {
        let n = points.len();
        if n == 0 {
            return None;
        }
        let me = points.iter().map(|p| p.0).sum::<f64>() / n as f64;
        let mn = points.iter().map(|p| p.1).sum::<f64>() / n as f64;
        let den = if n > 1 { (n - 1) as f64 } else { 1.0 };
        let (mut ee, mut nn, mut en) = (0.0, 0.0, 0.0);
        for &(e, no) in points {
            ee += (e - me) * (e - me);
            nn += (no - mn) * (no - mn);
            en += (e - me) * (no - mn);
        }
        let (ee, nn, en) = (ee / den, nn / den, en / den);
        let tr = ee + nn;
        let disc = (ee - nn).hypot(2.0 * en);
        // Counter-clockwise from east, then as a bearing.
        let angle = 0.5 * (2.0 * en).atan2(ee - nn);
        let bearing = angle
            .cos()
            .atan2(angle.sin())
            .rem_euclid(std::f64::consts::PI);
        let mut distances: Vec<f64> = points.iter().map(|p| (p.0 - me).hypot(p.1 - mn)).collect();
        distances.sort_by(f64::total_cmp);
        Some(Dispersion {
            body: body.to_string(),
            n,
            mean_east: me,
            mean_north: mn,
            sigma_major: (0.5 * (tr + disc)).max(0.0).sqrt(),
            sigma_minor: (0.5 * (tr - disc)).max(0.0).sqrt(),
            major_bearing: bearing,
            distances,
        })
    }

    /// Distance from the mean point that holds share `p` of the landings.
    pub fn containment_radius(&self, p: f64) -> f64 {
        let i = ((p * self.n as f64).ceil() as usize).clamp(1, self.n) - 1;
        self.distances[i]
    }

    pub fn mean_range(&self) -> f64 {
        self.mean_east.hypot(self.mean_north)
    }
}

/// All runs and their statistics.
#[derive(Clone, Debug, Default)]
pub struct Results {
    pub runs: Vec<Run>,
}

impl Results {
    fn ok(&self) -> impl Iterator<Item = &Run> {
        self.runs.iter().filter(|r| r.error.is_none())
    }
    pub fn failed(&self) -> usize {
        self.runs.iter().filter(|r| r.error.is_some()).count()
    }
    pub fn apogee(&self) -> Option<Stats> {
        Stats::from(self.ok().map(|r| r.apogee))
    }
    pub fn max_velocity(&self) -> Option<Stats> {
        Stats::from(self.ok().map(|r| r.max_velocity))
    }
    pub fn max_mach(&self) -> Option<Stats> {
        Stats::from(self.ok().map(|r| r.max_mach))
    }
    pub fn max_acceleration(&self) -> Option<Stats> {
        Stats::from(self.ok().map(|r| r.max_acceleration))
    }
    pub fn time_to_apogee(&self) -> Option<Stats> {
        Stats::from(self.ok().map(|r| r.time_to_apogee))
    }
    pub fn flight_time(&self) -> Option<Stats> {
        Stats::from(self.ok().map(|r| r.flight_time))
    }
    pub fn landing_velocity(&self) -> Option<Stats> {
        Stats::from(self.ok().map(|r| r.landing_velocity))
    }

    /// Landing spread of each body that flew, in order of first landing.
    pub fn dispersions(&self) -> Vec<Dispersion> {
        let mut names: Vec<&str> = Vec::new();
        for r in self.ok() {
            for l in &r.landings {
                if !names.contains(&l.body.as_str()) {
                    names.push(&l.body);
                }
            }
        }
        names
            .into_iter()
            .filter_map(|b| {
                let pts: Vec<(f64, f64)> = self
                    .ok()
                    .flat_map(|r| r.landings.iter().filter(|l| l.body == b))
                    .map(|l| (l.east, l.north))
                    .collect();
                Dispersion::from(b, &pts)
            })
            .collect()
    }
}

/// Flies one sample.
pub fn run_one(design: &Design, base: &SimOptions, sample: Sample) -> Run {
    let opts = sample.apply(base);
    let mut run = Run {
        sample,
        ..Run::default()
    };
    match simulate_all(design, &opts) {
        Err(e) => run.error = Some(e),
        Ok(flights) => {
            for (i, (name, t)) in flights.iter().enumerate() {
                if t.time.is_empty() {
                    continue;
                }
                let landed = t.events.iter().any(|e| e.1 == "groundhit");
                if landed {
                    // Stages that share a name are told apart by order.
                    let same = flights[..i].iter().filter(|f| f.0 == *name).count();
                    let body = if same == 0 {
                        name.clone()
                    } else {
                        format!("{name} ({})", same + 1)
                    };
                    run.landings.push(Landing {
                        body,
                        east: t.position_en[0],
                        north: t.position_en[1],
                        speed: -t.velocity_z.last().copied().unwrap_or(0.0),
                    });
                }
                if i == 0 {
                    run.apogee = t.apogee();
                    run.max_velocity = t.max_airspeed();
                    run.max_mach = t.max_mach();
                    run.max_acceleration = t
                        .to_branch(
                            name,
                            opts.launch_altitude,
                            &opts.atmosphere,
                            design.length(),
                        )
                        .column("acceleration_total")
                        .map_or(f64::NAN, |a| a.iter().copied().fold(0.0, f64::max));
                    run.time_to_apogee = t.event_time("apogee").unwrap_or(f64::NAN);
                    run.flight_time = t.time.last().copied().unwrap_or(f64::NAN);
                    run.landing_velocity = if landed {
                        -t.velocity_z.last().copied().unwrap_or(f64::NAN)
                    } else {
                        f64::NAN
                    };
                }
            }
        }
    }
    run
}

/// Flies every sample of `settings` on all CPUs.
pub fn run(design: &Design, base: &SimOptions, settings: &Settings) -> Results {
    let all = samples(settings);
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(all.len().max(1));
    if threads <= 1 {
        // One core, or no threads at all (the browser build).
        return Results {
            runs: all
                .iter()
                .map(|s| run_one(design, base, s.clone()))
                .collect(),
        };
    }
    let chunk = all.len().div_ceil(threads.max(1)).max(1);
    let mut runs: Vec<Run> = Vec::with_capacity(all.len());
    std::thread::scope(|scope| {
        let handles: Vec<_> = all
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    part.iter()
                        .map(|s| run_one(design, base, s.clone()))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for h in handles {
            runs.extend(h.join().unwrap_or_default());
        }
    });
    Results { runs }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_reproducible_and_independent() {
        let mut s = Settings::typical();
        s.runs = 2000;
        let a = samples(&s);
        assert_eq!(a.len(), 2000);
        let ws = Stats::from(a.iter().map(|x| x.get(Parameter::WindSpeed))).unwrap();
        assert!(ws.mean.abs() < 0.08 && (ws.sd - 1.0).abs() < 0.05, "{ws:?}");
        // Changing one spread leaves the others' draws alone.
        let mut s2 = s.clone();
        s2.uncertainties[0].2 = 3.0;
        let b = samples(&s2);
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.get(Parameter::Thrust), y.get(Parameter::Thrust));
            assert!(
                (3.0 * x.get(Parameter::WindSpeed) - y.get(Parameter::WindSpeed)).abs() < 1e-12
            );
        }
        // Uniform stays within its half-width; log-normal stays above -1.
        s.uncertainties = vec![
            (Parameter::CgAxial, Distribution::Uniform, 0.01),
            (Parameter::Thrust, Distribution::LogNormal, 2.0),
        ];
        for x in samples(&s) {
            assert!(x.get(Parameter::CgAxial).abs() <= 0.01);
            assert!(x.get(Parameter::Thrust) > -1.0);
        }
    }

    #[test]
    fn ellipse_of_a_tilted_cloud() {
        // Points along a line 30° east of north, spread mostly along it.
        let b = 30f64.to_radians();
        let mut rng = Rng::new(7);
        let pts: Vec<(f64, f64)> = (0..4000)
            .map(|_| {
                let (u, v) = (10.0 * rng.gaussian(), 2.0 * rng.gaussian());
                (
                    100.0 + u * b.sin() + v * b.cos(),
                    50.0 + u * b.cos() - v * b.sin(),
                )
            })
            .collect();
        let d = Dispersion::from("x", &pts).unwrap();
        assert!((d.mean_east - 100.0).abs() < 0.5 && (d.mean_north - 50.0).abs() < 0.5);
        assert!((d.sigma_major - 10.0).abs() < 0.4, "{}", d.sigma_major);
        assert!((d.sigma_minor - 2.0).abs() < 0.1, "{}", d.sigma_minor);
        assert!((d.major_bearing - b).abs() < 0.02, "{}", d.major_bearing);
        // About 95 % within 2.45 σ for a circle; here just ordered radii.
        assert!(d.containment_radius(0.5) < d.containment_radius(0.95));
    }
}
