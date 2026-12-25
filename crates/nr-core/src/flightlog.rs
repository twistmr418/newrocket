//! Altimeter flight logs: read any CSV export with a time column and a
//! height or altitude column, find launch, apogee and landing, and compare
//! with a simulated flight.
//!
//! Columns are recognised by name in English and Spanish, with units taken
//! from the header (`ft`, `feet`, `m`, `G`, `ft/s`, `mph`, `ms`, `hPa`, …):
//! AltOS (EasyMini, TeleMetrum, EasyMega), Featherweight Raven and Blue
//! Raven, Eggtimer, PerfectFlite, Jolly Logic and most home-built loggers.
//! Text lines before the header are skipped. Repeated rows are dropped.

use crate::atmosphere::Atmosphere;
use crate::design::Design;
use crate::sim::{simulate, SimOptions, Trajectory};

const G0: f64 = 9.806_65;
const FT: f64 = 0.3048;

/// A cleaned altimeter record, SI units, time from launch.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FlightLog {
    pub time: Vec<f64>,
    /// Height above the pad, m.
    pub height: Vec<f64>,
    /// Vertical speed (logged, or from the height), m/s.
    pub velocity: Vec<f64>,
    /// Logged acceleration (m/s²) if the logger has an accelerometer.
    pub acceleration: Option<Vec<f64>>,
    /// The logger's own flight states, if it writes them (`boost`, `coast`,
    /// `drogue`, `main`, `landed`).
    pub states: Vec<(f64, String)>,
    /// Heights come from a satellite receiver, not from air pressure.
    pub gps: bool,
    /// The logger recorded a vertical speed of its own.
    pub speed_logged: bool,
    /// Start and end of a stretch of the climb where the pressure reading
    /// went backwards, as it does when shock waves cross the static ports
    /// near Mach 1. Height and speed are unreliable there.
    pub upset: Option<(f64, f64)>,
    /// Notes on what was assumed or fixed while reading.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Time,
    Height,
    Altitude,
    Velocity,
    Acceleration,
    State,
}

/// Recognise a column and its scale to SI from its header text.
fn classify(header: &str) -> Option<(Kind, f64)> {
    let h = header.trim().trim_matches('"').to_lowercase();
    let has = |w: &str| h.contains(w);
    let unit_ft = has("(ft") || has("[ft") || has(" ft") || has("feet") || h.ends_with("_ft");
    let length = if unit_ft { FT } else { 1.0 };
    // Order matters: "time" also appears in "time to apogee" style names.
    if has("state") && !has("statem") {
        return Some((Kind::State, 1.0));
    }
    if h == "t" || has("time") || has("tiempo") || h == "ms" || has("millis") || has("seconds") {
        let scale = if has("(ms") || has("[ms") || h == "ms" || has("millis") || h.ends_with("_ms")
        {
            1e-3
        } else {
            1.0
        };
        return Some((Kind::Time, scale));
    }
    if has("veloc") || has("speed") || has("velocidad") || h == "vel" || has("fveloc") {
        let s = if has("mph") {
            0.447_04
        } else if has("ft/s") || has("fps") || unit_ft {
            FT
        } else if has("km/h") {
            1.0 / 3.6
        } else {
            1.0
        };
        return Some((Kind::Velocity, s));
    }
    if has("accel") || has("aceler") {
        let s = if has("(g") || has("[g") || h.ends_with(" g") || has("_g") || has("gs)") {
            G0
        } else if has("ft/s") || unit_ft {
            FT
        } else {
            1.0
        };
        return Some((Kind::Acceleration, s));
    }
    if has("agl") || has("height") || has("altura") {
        return Some((Kind::Height, length));
    }
    if has("alt") {
        return Some((Kind::Altitude, length));
    }
    None
}

fn split(line: &str) -> Vec<&str> {
    let d = if line.contains('\t') {
        '\t'
    } else if line.contains(';') && !line.contains(',') {
        ';'
    } else {
        ','
    };
    line.split(d).map(str::trim).collect()
}

/// Reads an altimeter CSV export.
pub fn parse(text: &str) -> Result<FlightLog, String> {
    let lines: Vec<&str> = text.lines().collect();
    // The header is the first line naming a time and a height or altitude
    // column whose next line is numeric.
    let mut header = None;
    for (i, l) in lines.iter().enumerate() {
        let cols: Vec<Option<(Kind, f64)>> = split(l).into_iter().map(classify).collect();
        let has = |k: Kind| cols.iter().flatten().any(|c| c.0 == k);
        if has(Kind::Time) && (has(Kind::Height) || has(Kind::Altitude)) {
            if let Some(next) = lines.get(i + 1) {
                let first = split(next);
                let numeric = first.iter().filter(|x| x.parse::<f64>().is_ok()).count();
                if numeric >= 2 {
                    header = Some((i, cols));
                    break;
                }
            }
        }
    }
    let (start, cols) = header.ok_or(
        "no header with a time column and a height or altitude column; \
         name them e.g. `time (s)` and `altitude (ft)`",
    )?;
    let pick = |k: Kind| cols.iter().position(|c| c.is_some_and(|c| c.0 == k));
    let ti = pick(Kind::Time).unwrap();
    let (hi, absolute) = match pick(Kind::Height) {
        Some(i) => (i, false),
        None => (pick(Kind::Altitude).unwrap(), true),
    };
    let vi = pick(Kind::Velocity);
    let ai = pick(Kind::Acceleration);
    // AltOS writes a numeric state and then its name: take the last.
    let si = cols
        .iter()
        .rposition(|c| c.is_some_and(|c| c.0 == Kind::State));
    let scale = |i: usize| cols[i].map_or(1.0, |c| c.1);

    let mut log = FlightLog::default();
    let mut vel = Vec::new();
    let mut acc = Vec::new();
    let mut last: Option<Vec<String>> = None;
    let mut dropped = 0;
    for l in &lines[start + 1..] {
        let f = split(l);
        let num = |i: usize| f.get(i).and_then(|x| x.parse::<f64>().ok());
        let (Some(t), Some(h)) = (num(ti), num(hi)) else {
            continue;
        };
        let row: Vec<String> = f.iter().map(|s| s.to_string()).collect();
        if last.as_ref() == Some(&row) {
            dropped += 1;
            continue;
        }
        last = Some(row);
        let t = t * scale(ti);
        if log.time.last().is_some_and(|&p| t <= p) {
            dropped += 1;
            continue;
        }
        log.time.push(t);
        log.height.push(h * scale(hi));
        vel.push(vi.and_then(num).map(|v| v * scale(vi.unwrap())));
        acc.push(ai.and_then(num).map(|a| a * scale(ai.unwrap())));
        if let Some(s) = si.and_then(|i| f.get(i)) {
            // Prefer a name over a number when both are logged.
            let name = s.trim_matches('"').to_lowercase();
            if log.states.last().is_none_or(|p| p.1 != name) {
                log.states.push((t, name));
            }
        }
    }
    if log.time.len() < 10 {
        return Err(format!("only {} data rows", log.time.len()));
    }
    if dropped > 0 {
        log.notes
            .push(format!("dropped {dropped} repeated or out-of-order rows"));
    }
    if log.states.iter().all(|s| s.1.parse::<f64>().is_ok()) {
        // Numbers only: not useful as names.
        log.states.clear();
    }
    let n = log.time.len();
    if absolute {
        // Altitude above sea level: the pad is the median of what was logged
        // before launch, else the first sample.
        let ground = pre_launch_level(&log.time, &log.height);
        for h in &mut log.height {
            *h -= ground;
        }
        log.notes.push(format!(
            "altitude above sea level; pad taken as {ground:.1} m"
        ));
    }
    log.gps = split(lines[start])[hi].to_lowercase().contains("gps");
    log.speed_logged = vel.iter().all(Option::is_some);
    log.velocity = if log.speed_logged {
        vel.into_iter().map(|v| v.unwrap()).collect()
    } else {
        smooth_derivative(&log.time, &log.height, 0.25)
    };
    if acc.iter().all(Option::is_some) && n > 0 {
        log.acceleration = Some(acc.into_iter().map(|a| a.unwrap()).collect());
    }
    shift_to_launch(&mut log);
    log.upset = pressure_upset(&log.time, &log.height);
    if let (Some((a, b)), None, false) = (log.upset, &log.acceleration, log.gps) {
        log.notes.push(format!(
            "the logged height runs backwards during the climb, from {a:.1} to {b:.1} s: \
             shock waves at the pressure ports near Mach 1. A top speed can't be read \
             from this log"
        ));
    }
    Ok(log)
}

/// The part of the climb where the logged height drops well below a height
/// it had already passed, if there is one: a rocket can't do that before
/// apogee, but a static port near Mach 1 can.
fn pressure_upset(t: &[f64], h: &[f64]) -> Option<(f64, f64)> {
    let apex = (0..h.len()).max_by(|&a, &b| h[a].total_cmp(&h[b]))?;
    let limit = (0.01 * h[apex]).max(15.0);
    let mut span: Option<(usize, usize)> = None;
    let mut top = 0;
    for i in 0..=apex {
        if h[i] >= h[top] {
            top = i;
        } else if h[top] - h[i] > limit {
            let start = span.map_or(top, |s| s.0);
            span = Some((start, i));
        }
    }
    let (a, b) = span?;
    // Over once the height is back above everything before it.
    let peak = h[..=b].iter().copied().fold(f64::MIN, f64::max);
    let end = (b..=apex).find(|&i| h[i] >= peak).unwrap_or(apex);
    Some((t[a], t[end]))
}

/// Pad level: median height over the start of the log, up to a second
/// before it first climbs 2 m (the first sample if there is no such time).
fn pre_launch_level(t: &[f64], h: &[f64]) -> f64 {
    let h0 = h[0];
    let Some(k) = h.iter().position(|x| x - h0 > 2.0) else {
        return h0;
    };
    let mut pad: Vec<f64> = (0..k)
        .filter(|&i| t[i] < t[k] - 1.0)
        .map(|i| h[i])
        .collect();
    if pad.is_empty() {
        return h0;
    }
    pad.sort_by(f64::total_cmp);
    pad[pad.len() / 2]
}

/// Least-squares slope over a centred window of `half` seconds each side.
pub fn smooth_derivative(t: &[f64], y: &[f64], half: f64) -> Vec<f64> {
    let n = t.len();
    let (mut lo, mut hi) = (0, 0);
    (0..n)
        .map(|i| {
            while t[i] - t[lo] > half {
                lo += 1;
            }
            while hi + 1 < n && t[hi + 1] - t[i] <= half {
                hi += 1;
            }
            let (a, b) = if hi > lo {
                (lo, hi)
            } else {
                (i.saturating_sub(1), (i + 1).min(n - 1))
            };
            let m = (b - a + 1) as f64;
            let tm = t[a..=b].iter().sum::<f64>() / m;
            let ym = y[a..=b].iter().sum::<f64>() / m;
            let (mut sxy, mut sxx) = (0.0, 0.0);
            for j in a..=b {
                sxy += (t[j] - tm) * (y[j] - ym);
                sxx += (t[j] - tm).powi(2);
            }
            if sxx > 0.0 {
                sxy / sxx
            } else {
                0.0
            }
        })
        .collect()
}

/// Sets time zero at lift-off. A logger that starts saving only after
/// launch is extrapolated back assuming it started from rest under steady
/// thrust (h = v·t/2), which is what most baro loggers need.
fn shift_to_launch(log: &mut FlightLog) {
    let n = log.time.len();
    let apex = (0..n)
        .max_by(|&a, &b| log.height[a].total_cmp(&log.height[b]))
        .unwrap_or(0);
    // First sample of the climb that never returns below 1 m before apogee.
    let mut k = apex;
    while k > 0 && log.height[k - 1] > 1.0 {
        k -= 1;
    }
    let t0 = if k == 0 && log.height[0] > 1.0 {
        let v = log.velocity[0].max(1.0);
        let t0 = log.time[0] - 2.0 * log.height[0] / v;
        log.notes.push(format!(
            "log starts {:.2} s after lift-off at {:.1} m; lift-off time extrapolated",
            log.time[0] - t0,
            log.height[0]
        ));
        t0
    } else {
        // Interpolate the 1 m crossing, then back off the time to climb it
        // from rest.
        let (t1, h1) = (log.time[k], log.height[k]);
        let (tp, hp) = if k > 0 {
            (log.time[k - 1], log.height[k - 1])
        } else {
            (t1, h1)
        };
        let tc = if h1 > hp {
            tp + (1.0 - hp) / (h1 - hp) * (t1 - tp)
        } else {
            t1
        };
        let v = log.velocity[k].max(1.0);
        tc - 2.0 / v
    };
    for t in &mut log.time {
        *t -= t0;
    }
    for s in &mut log.states {
        s.0 -= t0;
    }
}

/// Summary numbers of a flight, measured or simulated.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    pub apogee: f64,
    pub time_to_apogee: f64,
    /// Fastest climb, m/s.
    pub max_velocity: f64,
    /// Mean descent speed over the last part of the descent (main chute),
    /// and over the part between apogee and the main (drogue), m/s.
    pub descent: f64,
    pub drogue_descent: Option<f64>,
    /// Time from launch to touchdown, s.
    pub flight_time: f64,
}

/// Summarises any height/vertical-speed record from launch at t = 0.
pub fn summarize(t: &[f64], h: &[f64], v: &[f64]) -> Summary {
    let n = t.len();
    let apex = (0..n).max_by(|&a, &b| h[a].total_cmp(&h[b])).unwrap_or(0);
    let max_v = v[..=apex].iter().copied().fold(0.0, f64::max);
    // Touchdown: first time after apogee within 2 m of the pad, or the end.
    let land = (apex..n).find(|&i| h[i] < 2.0).unwrap_or(n - 1);
    // Descent rates from straight-line fits: the last 40 % of the height
    // (main), and the first half after apogee when a faster stretch exists.
    let rate = |a: usize, b: usize| -> Option<f64> {
        if b <= a + 2 {
            return None;
        }
        let m = (b - a) as f64;
        let tm = t[a..b].iter().sum::<f64>() / m;
        let hm = h[a..b].iter().sum::<f64>() / m;
        let (mut sxy, mut sxx) = (0.0, 0.0);
        for j in a..b {
            sxy += (t[j] - tm) * (h[j] - hm);
            sxx += (t[j] - tm).powi(2);
        }
        (sxx > 0.0).then_some(-sxy / sxx)
    };
    let top = h[apex];
    let below = |frac: f64| (apex..=land).find(|&i| h[i] < frac * top).unwrap_or(land);
    let main_start = below(0.4);
    let descent = rate(main_start, land.max(main_start + 1)).unwrap_or(f64::NAN);
    let upper = rate(below(0.9), below(0.6));
    let drogue = upper.filter(|u| *u > 1.3 * descent);
    Summary {
        apogee: top,
        time_to_apogee: t[apex],
        max_velocity: max_v,
        descent,
        drogue_descent: drogue,
        flight_time: t[land],
    }
}

impl FlightLog {
    /// Top speed is NaN when only a disturbed pressure reading gives it.
    pub fn summary(&self) -> Summary {
        let mut s = summarize(&self.time, &self.height, &self.velocity);
        if self.upset.is_some() && self.acceleration.is_none() && !self.gps {
            s.max_velocity = f64::NAN;
        }
        s
    }

    /// The log with its heights in true metres. A barometric altimeter
    /// assumes a standard day, so it reads low when the air is warmer; this
    /// uses the launch-site weather of `opts` to put that right.
    pub fn corrected(&self, opts: &SimOptions) -> FlightLog {
        let mut log = self.clone();
        if self.gps || opts.atmosphere == Atmosphere::Standard {
            return log;
        }
        let height = |h: f64| {
            opts.atmosphere
                .height_from_indicated(opts.launch_altitude, h)
        };
        let Some(heights) = self.height.iter().map(|&h| height(h)).collect() else {
            return log;
        };
        log.height = heights;
        // Speeds worked out from pressure stretch with the heights. One
        // logged next to an accelerometer is taken as measured by it.
        if !(self.speed_logged && self.acceleration.is_some()) {
            for (v, &h) in log.velocity.iter_mut().zip(&self.height) {
                if let (Some(a), Some(b)) = (height(h - 5.0), height(h + 5.0)) {
                    *v *= (b - a) / 10.0;
                }
            }
        }
        let (was, now) = (self.summary().apogee, log.summary().apogee);
        if (now / was - 1.0).abs() > 0.005 {
            log.notes.push(format!(
                "the altimeter's own apogee is {was:.0} m, which assumes a standard day; \
                 with the launch site's temperature and pressure that is {now:.0} m, \
                 and the heights here are corrected for it"
            ));
        }
        log
    }
}

impl Trajectory {
    /// The same summary as a log gives, from launch.
    pub fn summary(&self) -> Summary {
        let t0 = self.event_time("launch").unwrap_or(0.0);
        let t: Vec<f64> = self.time.iter().map(|x| x - t0).collect();
        summarize(&t, &self.altitude, &self.velocity_z)
    }
}

/// A logged flight next to the simulated one, and the model factors that
/// bring the simulation onto the log.
#[derive(Debug, Clone)]
pub struct Comparison {
    pub measured: Summary,
    pub simulated: Summary,
    /// Drag multiplier that makes the simulated apogee match, if one in
    /// 0.2–10 does. It also soaks up any shortfall in motor thrust.
    pub drag_factor: Option<f64>,
    /// Change in parachute drag over the nominal model that matches the
    /// main descent speed. The drag factor also acts under canopy, so the
    /// recovery multiplier in `calibrated_options` is this over it.
    pub recovery_factor: Option<f64>,
    /// Options with both factors applied, and the flight they give.
    pub calibrated_options: SimOptions,
    pub calibrated: Summary,
    pub notes: Vec<String>,
}

/// Compares a log with the simulation of `design` under `opts` and fits
/// the drag and recovery-drag factors. Barometric heights are first
/// corrected for the launch-site weather (see [`FlightLog::corrected`]).
pub fn compare(design: &Design, opts: &SimOptions, log: &FlightLog) -> Result<Comparison, String> {
    compare_corrected(design, opts, &log.corrected(opts))
}

/// [`compare`] for a log whose heights are already true metres.
pub fn compare_corrected(
    design: &Design,
    opts: &SimOptions,
    log: &FlightLog,
) -> Result<Comparison, String> {
    let measured = log.summary();
    let sim = simulate(design, opts)?;
    let simulated = sim.summary();
    let mut notes = log.notes.clone();
    let apogee_with = |f: f64| -> Result<f64, String> {
        let mut o = opts.clone();
        o.variation.drag = opts.variation.drag * f;
        Ok(simulate(design, &o)?.apogee())
    };
    // Apogee falls as drag rises: bisect on the log of the factor.
    let target = measured.apogee;
    let (mut lo, mut hi) = (0.2f64, 10.0f64);
    let drag_factor = if target > 1.0 && apogee_with(lo)? >= target && apogee_with(hi)? <= target {
        for _ in 0..30 {
            let mid = (lo * hi).sqrt();
            if apogee_with(mid)? > target {
                lo = mid;
            } else {
                hi = mid;
            }
            if hi / lo < 1.001 {
                break;
            }
        }
        Some((lo * hi).sqrt())
    } else {
        notes.push(format!(
            "no drag factor between 0.2 and 10 matches the logged apogee of {target:.0} m; \
             check the motor, the mass and the launch settings"
        ));
        None
    };
    // Terminal speed goes as 1/√(C_D): one step, then confirm.
    let mut calibrated_options = opts.clone();
    if let Some(f) = drag_factor {
        calibrated_options.variation.drag *= f;
    }
    let after_drag = simulate(design, &calibrated_options)?.summary();
    let extra =
        (measured.descent.is_finite() && after_drag.descent.is_finite() && measured.descent > 0.5)
            .then(|| (after_drag.descent / measured.descent).powi(2));
    if let Some(r) = extra {
        calibrated_options.variation.recovery_drag *= r;
    }
    let recovery_factor = extra.map(|r| r * drag_factor.unwrap_or(1.0));
    let calibrated = simulate(design, &calibrated_options)?.summary();
    if (calibrated.time_to_apogee - measured.time_to_apogee).abs() > 0.15 * measured.time_to_apogee
    {
        notes.push(format!(
            "time to apogee still differs ({:.1} s simulated, {:.1} s logged): \
             thrust or mass is off as well as drag",
            calibrated.time_to_apogee, measured.time_to_apogee
        ));
    }
    Ok(Comparison {
        measured,
        simulated,
        drag_factor,
        recovery_factor,
        calibrated_options,
        calibrated,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_common_headers() {
        let c = |h| classify(h).unwrap();
        assert_eq!(c("Time (s)").0, Kind::Time);
        assert_eq!(c("time_ms"), (Kind::Time, 1e-3));
        assert_eq!(c("Tiempo(s)").0, Kind::Time);
        assert_eq!(c("Baro Altitude AGL (feet)"), (Kind::Height, FT));
        assert_eq!(c("Altura(m)"), (Kind::Height, 1.0));
        assert_eq!(c("altitude").0, Kind::Altitude);
        assert_eq!(c("Alt"), (Kind::Altitude, 1.0));
        assert_eq!(c("Velocity Up (ft/s)"), (Kind::Velocity, FT));
        assert_eq!(c("Accel (G)"), (Kind::Acceleration, G0));
        assert_eq!(c("state_name").0, Kind::State);
        assert!(classify("Ang X(roll)").is_none());
    }

    /// A made-up baro flight: 2 s boost to 40 m/s, coast to apogee, then 5 m/s.
    fn synthetic(prefix: &str, feet: bool) -> String {
        let mut s = String::from(prefix);
        s.push_str(if feet {
            "Time (s),Altitude (ft),Other\n"
        } else {
            "time,state_name,height,speed\n"
        });
        let mut t: f64 = -1.0;
        while t < 60.0 {
            let (h, v, st) = if t < 0.0 {
                (0.0, 0.0, "pad")
            } else if t < 2.0 {
                (10.0 * t * t, 20.0 * t, "boost")
            } else {
                let tc = t - 2.0;
                let h = 40.0 + 40.0 * tc - 0.5 * G0 * tc * tc;
                let apex_t = 40.0 / G0;
                if tc < apex_t {
                    (h, 40.0 - G0 * tc, "coast")
                } else {
                    let top = 40.0 + 40.0 * apex_t - 0.5 * G0 * apex_t * apex_t;
                    let hd = (top - 5.0 * (tc - apex_t)).max(0.0);
                    (hd, if hd > 0.0 { -5.0 } else { 0.0 }, "main")
                }
            };
            if feet {
                s.push_str(&format!("{t:.2},{:.2},x\n", h / FT));
            } else {
                s.push_str(&format!("{t:.2},{st},{h:.3},{v:.3}\n"));
                if (t - 1.0).abs() < 1e-9 {
                    // A repeated row, as some exports have.
                    s.push_str(&format!("{t:.2},{st},{h:.3},{v:.3}\n"));
                }
            }
            t += 0.05;
        }
        s
    }

    #[test]
    fn reads_and_summarises_a_flight() {
        let top = 40.0 + 40.0 * 40.0 / G0 - 0.5 * 1600.0 / G0;
        for (text, feet) in [
            (synthetic("", false), false),
            (synthetic("Flight 3\nApogee 412 ft\n\n", true), true),
        ] {
            let log = parse(&text).unwrap();
            let s = log.summary();
            assert!((s.apogee - top).abs() < 0.3, "{feet}: {}", s.apogee);
            assert!((s.time_to_apogee - (2.0 + 40.0 / G0)).abs() < 0.1, "{s:?}");
            assert!((s.max_velocity - 40.0).abs() < 1.5, "{s:?}");
            assert!((s.descent - 5.0).abs() < 0.1, "{s:?}");
            assert!(s.drogue_descent.is_none());
            if !feet {
                assert!(log.notes.iter().any(|n| n.contains("repeated")));
                assert!(log.states.iter().any(|x| x.1 == "coast"));
            }
        }
    }

    #[test]
    fn hot_day_heights_are_corrected() {
        let log = parse(&synthetic("", true)).unwrap();
        let mut opts = SimOptions::default();
        assert_eq!(log.corrected(&opts), log);
        opts.launch_altitude = 1391.0;
        let air = crate::atmosphere::standard(1391.0, 0.0).unwrap();
        opts.atmosphere = Atmosphere::Launch {
            altitude: 1391.0,
            temperature: air.temperature * 1.1,
            pressure: air.pressure,
        };
        let (a, b) = (log.summary(), log.corrected(&opts).summary());
        assert!((b.apogee / a.apogee - 1.1).abs() < 0.002, "{b:?}");
        assert!((b.descent / a.descent - 1.1).abs() < 0.002, "{b:?}");
        assert!((b.max_velocity / a.max_velocity - 1.1).abs() < 0.002);
        let gps = synthetic("", true).replace("Altitude", "GPS altitude");
        let gps = parse(&gps).unwrap();
        assert!(gps.gps);
        assert_eq!(gps.corrected(&opts), gps);
    }

    #[test]
    fn transonic_pressure_dip_hides_the_top_speed() {
        // 100 m/s² for 6 s, then a coast; the reading drops 250 m near Mach 1.
        let mut text = String::from("Time (s),Altitude (m)\n");
        for i in 0..900 {
            let t = i as f64 * 0.05;
            let h = if t < 6.0 {
                50.0 * t * t
            } else {
                1800.0 + 600.0 * (t - 6.0) - 7.0 * (t - 6.0f64).powi(2)
            };
            let dip = if (3.3..3.8).contains(&t) { 250.0 } else { 0.0 };
            text.push_str(&format!("{t:.2},{:.1}\n", h - dip));
        }
        let log = parse(&text).unwrap();
        let (a, b) = log.upset.unwrap();
        assert!(
            (3.0..3.5).contains(&a) && (3.5..4.5).contains(&b),
            "{a} {b}"
        );
        assert!(log.summary().max_velocity.is_nan());
        assert!(log.notes.iter().any(|n| n.contains("near Mach 1")));
        let clean = parse(&synthetic("", false)).unwrap();
        assert!(clean.upset.is_none());
    }

    #[test]
    fn late_start_is_extrapolated() {
        let text = synthetic("", false);
        // Drop everything before t = 0.5 s (5 m up at 10 m/s... 2.5 m, 10 m/s).
        let kept: Vec<&str> = text
            .lines()
            .filter(|l| {
                l.split(',')
                    .next()
                    .and_then(|x| x.parse::<f64>().ok())
                    .is_none_or(|t| t >= 0.5)
            })
            .collect();
        let log = parse(&kept.join("\n")).unwrap();
        assert!(log.notes.iter().any(|n| n.contains("extrapolated")));
        assert!((log.summary().time_to_apogee - (2.0 + 40.0 / G0)).abs() < 0.05);
    }
}
