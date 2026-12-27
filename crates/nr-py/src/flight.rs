//! Designs, flights and dispersion from Python.
//!
//! ```python
//! import rocketcooker as nr
//! d = nr.load("my_rocket.ork")
//! flights = d.simulate(wind_speed=4)          # sustainer first, then dropped stages
//! f = flights[0]
//! f.apogee, f.max_mach, f["altitude"]        # OpenRocket column names, SI units
//! d.disperse(runs=500)["apogee"]["mean"]
//! ```

use nr_core::aero::{normal_force_with, Interference};
use nr_core::design::Design as CoreDesign;
use nr_core::montecarlo::{self, Distribution, Parameter, Settings, Stats};
use nr_core::sim::{simulate_all, SimOptions, Trajectory};
use nr_core::{atmosphere, drag, flightlog};
use pyo3::exceptions::{PyKeyError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};

fn err(e: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(e.to_string())
}

fn interference(name: &str) -> PyResult<Interference> {
    match name {
        "naca1307" => Ok(Interference::Naca1307),
        "barrowman" => Ok(Interference::Barrowman),
        _ => Err(err(format!(
            "interference is 'naca1307' (OpenRocket 26) or 'barrowman' (23.09), not '{name}'"
        ))),
    }
}

/// A rocket design read from an OpenRocket file.
#[pyclass(module = "rocketcooker")]
pub struct Design {
    inner: CoreDesign,
}

/// One body's flight: the rocket, or a stage after it dropped away.
#[pyclass(module = "rocketcooker")]
pub struct Flight {
    #[pyo3(get)]
    name: String,
    traj: Trajectory,
    branch: nr_core::design::FlightBranch,
}

/// Reads an OpenRocket `.ork` file (zip, gzip or plain XML). Motors the
/// file names without a thrust curve are looked up in `motors` (.eng,
/// .rse, OpenRocket's motors.db, or folders of them), `NR_MOTORS` and
/// OpenRocket's own database; see `Design.warnings` for what was used.
#[pyfunction]
#[pyo3(signature = (path, motors=None))]
fn load(path: &str, motors: Option<Vec<String>>) -> PyResult<Design> {
    let mut inner = nr_core::designfile::read_path(std::path::Path::new(path)).map_err(err)?;
    let extra: Vec<std::path::PathBuf> = motors
        .unwrap_or_default()
        .into_iter()
        .map(Into::into)
        .collect();
    let notes = nr_core::motordb::fill_missing(&mut inner, &extra);
    inner.warnings.extend(notes);
    Ok(Design { inner })
}

impl Design {
    fn sim_index(&self, sim: Option<&Bound<'_, PyAny>>) -> PyResult<Option<usize>> {
        let Some(s) = sim else { return Ok(None) };
        if let Ok(i) = s.extract::<usize>() {
            return if i < self.inner.simulations.len() {
                Ok(Some(i))
            } else {
                Err(err(format!("no simulation {i}")))
            };
        }
        let name: String = s.extract()?;
        self.inner
            .simulations
            .iter()
            .position(|x| x.name == name)
            .map(Some)
            .ok_or_else(|| err(format!("no simulation named '{name}'")))
    }

    /// Launch settings: the stored simulation's, then keyword overrides.
    fn options(
        &self,
        sim: Option<&Bound<'_, PyAny>>,
        kw: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<SimOptions> {
        let mut o = match self.sim_index(sim)? {
            Some(i) => SimOptions::from_simulation(&self.inner.simulations[i]),
            None => self
                .inner
                .simulations
                .first()
                .map(SimOptions::from_simulation)
                .unwrap_or_default(),
        };
        let Some(kw) = kw else { return Ok(o) };
        for (k, v) in kw.iter() {
            let key: String = k.extract()?;
            let f = || v.extract::<f64>();
            match key.as_str() {
                "config" => o.config = v.extract()?,
                "rod_length" => o.rod_length = f()?,
                "rod_angle" => o.rod_angle = f()?.to_radians(),
                "rod_direction" => {
                    o.rod_direction = f()?.to_radians();
                    o.launch_into_wind = false;
                }
                "launch_into_wind" => o.launch_into_wind = v.extract()?,
                "wind_speed" => o.wind_speed = f()?,
                "wind_direction" => o.wind_direction = f()?.to_radians(),
                "launch_altitude" => o.launch_altitude = f()?,
                "latitude" => o.latitude = f()?.to_radians(),
                "time_step" => o.time_step = f()?,
                "max_time" => o.max_time = f()?,
                "interference" => o.interference = interference(&v.extract::<String>()?)?,
                "thrust_factor" => o.variation.thrust = f()?,
                "drag_factor" => o.variation.drag = f()?,
                "mass_factor" => o.variation.mass = f()?,
                "cg_shift" => o.variation.cg_shift = f()?,
                _ => {
                    return Err(err(format!(
                        "unknown option '{key}'; use rod_length, rod_angle, rod_direction, \\
                         launch_into_wind, wind_speed, wind_direction, launch_altitude, \\
                         latitude, time_step, max_time, config, interference, thrust_factor, \\
                         drag_factor, mass_factor or cg_shift"
                    )))
                }
            }
        }
        Ok(o)
    }
}

fn stats<'py>(py: Python<'py>, s: Option<Stats>) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new_bound(py);
    if let Some(s) = s {
        d.set_item("n", s.n)?;
        d.set_item("mean", s.mean)?;
        d.set_item("sd", s.sd)?;
        d.set_item("min", s.min)?;
        d.set_item("max", s.max)?;
        d.set_item("p05", s.quantile(0.05))?;
        d.set_item("p50", s.quantile(0.5))?;
        d.set_item("p95", s.quantile(0.95))?;
    }
    Ok(d)
}

#[pymethods]
impl Design {
    #[getter]
    fn name(&self) -> String {
        self.inner.name.clone()
    }

    /// Stored simulation names, in file order.
    #[getter]
    fn simulations(&self) -> Vec<String> {
        self.inner
            .simulations
            .iter()
            .map(|s| s.name.clone())
            .collect()
    }

    /// What the reader could not represent exactly, and where motor
    /// curves came from.
    #[getter]
    fn warnings(&self) -> Vec<String> {
        self.inner.warnings.clone()
    }

    #[getter]
    fn stages(&self) -> Vec<String> {
        self.inner.stages.iter().map(|s| s.name.clone()).collect()
    }

    /// Overall length and largest body radius, m.
    #[getter]
    fn length(&self) -> f64 {
        self.inner.length()
    }
    #[getter]
    fn reference_radius(&self) -> f64 {
        self.inner.max_radius()
    }

    /// Parts as dicts: name, kind, stage, x (front from the nose tip, m),
    /// length, mass (kg), cg (from the part's front, m) and material.
    #[getter]
    fn parts<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let l = PyList::empty_bound(py);
        for c in &self.inner.components {
            let d = PyDict::new_bound(py);
            d.set_item("name", &c.name)?;
            d.set_item("kind", &c.kind)?;
            d.set_item("stage", &self.inner.stages[c.stage].name)?;
            d.set_item("x", c.x)?;
            d.set_item("length", c.length)?;
            d.set_item("mass", c.mass)?;
            d.set_item("cg", c.cg)?;
            d.set_item("material", c.material.as_ref().map(|m| m.name.clone()))?;
            l.append(d)?;
        }
        Ok(l)
    }

    /// Normal-force slope (per rad) and centre of pressure (m from the nose
    /// tip) of the whole rocket, averaged over roll.
    #[pyo3(signature = (mach, aoa_deg=0.0, interference="naca1307"))]
    fn lift(&self, mach: f64, aoa_deg: f64, interference: &str) -> PyResult<(f64, f64)> {
        let m = self::interference(interference)?;
        let l = normal_force_with(&self.inner, mach, aoa_deg.to_radians(), None, &[], m);
        Ok((l.cna, l.cp))
    }

    /// Zero-angle drag coefficient at a Mach number and altitude (m), split
    /// into friction, pressure, base and overrides, plus the total.
    #[pyo3(signature = (mach, altitude=0.0))]
    fn drag<'py>(&self, py: Python<'py>, mach: f64, altitude: f64) -> PyResult<Bound<'py, PyDict>> {
        let air =
            atmosphere::standard(altitude, 0.0).ok_or_else(|| err("altitude outside 0..86 km"))?;
        let v = mach * air.speed_of_sound;
        let nu = drag::kinematic_viscosity(air.temperature, air.pressure);
        let c = drag::drag(&self.inner, mach, v, nu, &[]);
        let d = PyDict::new_bound(py);
        d.set_item("friction", c.friction)?;
        d.set_item("pressure", c.pressure)?;
        d.set_item("base", c.base)?;
        d.set_item("overridden", c.overridden)?;
        d.set_item("total", c.total())?;
        Ok(d)
    }

    /// Flies the design with a stored simulation's launch settings (`sim`:
    /// index or name, default the first), changed by keyword: rod_length
    /// (m), rod_angle and rod_direction (deg), wind_speed (m/s),
    /// wind_direction (deg, where it blows from), launch_altitude (m),
    /// latitude (deg), time_step, max_time (s), config (motor configuration
    /// id), interference ('naca1307' or 'barrowman'), thrust_factor,
    /// drag_factor, mass_factor, cg_shift (m). Returns one Flight per body,
    /// the rocket first.
    #[pyo3(signature = (sim=None, **options))]
    fn simulate(
        &self,
        py: Python<'_>,
        sim: Option<&Bound<'_, PyAny>>,
        options: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Vec<Flight>> {
        let o = self.options(sim, options)?;
        let d = &self.inner;
        let flights = py.allow_threads(|| simulate_all(d, &o)).map_err(err)?;
        let length = d.length();
        Ok(flights
            .into_iter()
            .map(|(name, traj)| Flight {
                branch: traj.to_branch(&name, o.launch_altitude, &o.atmosphere, length),
                name,
                traj,
            })
            .collect())
    }

    /// Monte Carlo flights. Spreads come from the simulation's saved
    /// OpenRocket settings, else a typical club launch (our assumption);
    /// `vary` overrides them: {"wind_speed": ("normal", 2.0), ...} in m/s,
    /// rad, m, s, or fractions for multipliers. Returns a dict with
    /// statistics per metric, landing ellipses per body and every run.
    #[pyo3(signature = (runs=None, seed=None, sim=None, vary=None, **options))]
    fn disperse<'py>(
        &self,
        py: Python<'py>,
        runs: Option<usize>,
        seed: Option<u64>,
        sim: Option<&Bound<'py, PyAny>>,
        vary: Option<&Bound<'py, PyDict>>,
        options: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let base = self.options(sim, options)?;
        let stored = self
            .sim_index(sim)?
            .or((!self.inner.simulations.is_empty()).then_some(0))
            .and_then(|i| self.inner.simulations[i].dispersion.clone());
        let assumed = stored.is_none();
        let mut s = stored.unwrap_or_else(Settings::typical);
        if let Some(n) = runs {
            s.runs = n;
        }
        if let Some(x) = seed {
            s.seed = x;
        }
        if let Some(vary) = vary {
            for (k, v) in vary.iter() {
                let key: String = k.extract()?;
                let p = Parameter::from_xml_name(&key)
                    .ok_or_else(|| err(format!("unknown parameter '{key}'")))?;
                let (dist, spread): (String, f64) = v.extract()?;
                let dist = Distribution::from_xml_name(&dist)
                    .ok_or_else(|| err(format!("unknown distribution '{dist}'")))?;
                if dist == Distribution::LogNormal && !p.is_multiplier() {
                    return Err(err(format!("log_normal does not apply to {key}")));
                }
                s.uncertainties.retain(|u| u.0 != p);
                s.uncertainties.push((p, dist, spread));
            }
        }
        if s.runs == 0 {
            return Err(err("runs must be at least 1"));
        }
        let d = &self.inner;
        let r = py.allow_threads(|| montecarlo::run(d, &base, &s));

        let out = PyDict::new_bound(py);
        out.set_item("runs", s.runs)?;
        out.set_item("seed", s.seed)?;
        out.set_item("assumed_spreads", assumed)?;
        let unc = PyDict::new_bound(py);
        for (p, dist, spread) in &s.uncertainties {
            let name = match dist {
                Distribution::Normal => "normal",
                Distribution::Uniform => "uniform",
                Distribution::LogNormal => "log_normal",
            };
            unc.set_item(p.xml_name(), (name, *spread))?;
        }
        out.set_item("uncertainties", unc)?;
        out.set_item("failed", r.failed())?;
        out.set_item("apogee", stats(py, r.apogee())?)?;
        out.set_item("max_velocity", stats(py, r.max_velocity())?)?;
        out.set_item("max_mach", stats(py, r.max_mach())?)?;
        out.set_item("max_acceleration", stats(py, r.max_acceleration())?)?;
        out.set_item("time_to_apogee", stats(py, r.time_to_apogee())?)?;
        out.set_item("flight_time", stats(py, r.flight_time())?)?;
        out.set_item("landing_velocity", stats(py, r.landing_velocity())?)?;
        let land = PyList::empty_bound(py);
        for x in r.dispersions() {
            let d = PyDict::new_bound(py);
            d.set_item("body", &x.body)?;
            d.set_item("n", x.n)?;
            d.set_item("mean_east", x.mean_east)?;
            d.set_item("mean_north", x.mean_north)?;
            d.set_item("sigma_major", x.sigma_major)?;
            d.set_item("sigma_minor", x.sigma_minor)?;
            d.set_item("major_bearing_deg", x.major_bearing.to_degrees())?;
            d.set_item("radius_50", x.containment_radius(0.5))?;
            d.set_item("radius_95", x.containment_radius(0.95))?;
            land.append(d)?;
        }
        out.set_item("landings", land)?;
        let all = PyList::empty_bound(py);
        for run in &r.runs {
            let d = PyDict::new_bound(py);
            for p in Parameter::ALL {
                d.set_item(p.xml_name(), run.sample.get(p))?;
            }
            d.set_item("apogee", run.apogee)?;
            d.set_item("max_velocity", run.max_velocity)?;
            d.set_item("max_mach", run.max_mach)?;
            d.set_item("max_acceleration", run.max_acceleration)?;
            d.set_item("time_to_apogee", run.time_to_apogee)?;
            d.set_item("flight_time", run.flight_time)?;
            d.set_item("landing_velocity", run.landing_velocity)?;
            let pts: Vec<(String, f64, f64)> = run
                .landings
                .iter()
                .map(|l| (l.body.clone(), l.east, l.north))
                .collect();
            d.set_item("landings", pts)?;
            d.set_item("error", run.error.clone())?;
            all.append(d)?;
        }
        out.set_item("all_runs", all)?;
        Ok(out)
    }

    /// Compares an altimeter log (CSV) with the simulation and fits drag
    /// and parachute-drag factors. Returns logged, simulated and fitted
    /// summaries (apogee, time_to_apogee, max_velocity, descent,
    /// drogue_descent, flight_time), the factors and notes.
    #[pyo3(signature = (path, sim=None, **options))]
    fn compare_log<'py>(
        &self,
        py: Python<'py>,
        path: &str,
        sim: Option<&Bound<'py, PyAny>>,
        options: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let o = self.options(sim, options)?;
        let text = std::fs::read_to_string(path).map_err(err)?;
        let log = flightlog::parse(&text).map_err(err)?.corrected(&o);
        let d = &self.inner;
        let c = py
            .allow_threads(|| flightlog::compare_corrected(d, &o, &log))
            .map_err(err)?;
        let summary = |s: &flightlog::Summary| -> PyResult<Bound<'py, PyDict>> {
            let x = PyDict::new_bound(py);
            x.set_item("apogee", s.apogee)?;
            x.set_item("time_to_apogee", s.time_to_apogee)?;
            x.set_item("max_velocity", s.max_velocity)?;
            x.set_item("descent", s.descent)?;
            x.set_item("drogue_descent", s.drogue_descent)?;
            x.set_item("flight_time", s.flight_time)?;
            Ok(x)
        };
        let out = PyDict::new_bound(py);
        out.set_item("logged", summary(&c.measured)?)?;
        out.set_item("simulated", summary(&c.simulated)?)?;
        out.set_item("fitted", summary(&c.calibrated)?)?;
        out.set_item("drag_factor", c.drag_factor)?;
        out.set_item("recovery_factor", c.recovery_factor)?;
        out.set_item("notes", c.notes.clone())?;
        out.set_item("log_time", log.time.clone())?;
        out.set_item("log_height", log.height.clone())?;
        Ok(out)
    }

    fn __repr__(&self) -> String {
        format!(
            "<rocketcooker.Design '{}': {} parts, {} stages, {} simulations>",
            self.inner.name,
            self.inner.components.len(),
            self.inner.stages.len(),
            self.inner.simulations.len()
        )
    }
}

#[pymethods]
impl Flight {
    #[getter]
    fn apogee(&self) -> f64 {
        self.traj.apogee()
    }
    #[getter]
    fn max_speed(&self) -> f64 {
        self.traj.max_airspeed()
    }
    #[getter]
    fn max_mach(&self) -> f64 {
        self.traj.max_mach()
    }
    /// Vertical speed at touchdown, m/s (None if it did not land).
    #[getter]
    fn landing_speed(&self) -> Option<f64> {
        self.traj
            .events
            .iter()
            .any(|e| e.1 == "groundhit")
            .then(|| -self.traj.velocity_z.last().copied().unwrap_or(f64::NAN))
    }
    /// Last position, m east and north of the pad.
    #[getter]
    fn landing_point(&self) -> (f64, f64) {
        (self.traj.position_en[0], self.traj.position_en[1])
    }
    /// (time, kind, source) for each event.
    #[getter]
    fn events(&self) -> Vec<(f64, String, Option<String>)> {
        self.traj.events.clone()
    }
    #[getter]
    fn warnings(&self) -> Vec<String> {
        self.traj.warnings.clone()
    }
    /// Recorded series, named as in OpenRocket's data types.
    #[getter]
    fn columns(&self) -> Vec<String> {
        self.branch.columns.keys().cloned().collect()
    }
    /// Time of the first event of a kind, if any.
    fn event_time(&self, kind: &str) -> Option<f64> {
        self.traj.event_time(kind)
    }
    fn __getitem__(&self, column: &str) -> PyResult<Vec<f64>> {
        self.branch
            .columns
            .get(column)
            .cloned()
            .ok_or_else(|| PyKeyError::new_err(format!("no column '{column}'")))
    }
    /// All series as a dict of lists (`pandas.DataFrame(f.data)` works).
    #[getter]
    fn data<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new_bound(py);
        for (k, v) in &self.branch.columns {
            d.set_item(k, v.clone())?;
        }
        Ok(d)
    }
    fn __len__(&self) -> usize {
        self.traj.time.len()
    }
    fn __repr__(&self) -> String {
        format!(
            "<rocketcooker.Flight '{}': apogee {:.1} m, max Mach {:.2}, {} samples>",
            self.name,
            self.traj.apogee(),
            self.traj.max_mach(),
            self.traj.time.len()
        )
    }
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(load, m)?)?;
    m.add_class::<Design>()?;
    m.add_class::<Flight>()?;
    Ok(())
}
