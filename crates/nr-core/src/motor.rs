//! Rocket motors: thrust curves with mass and centre of mass over time,
//! read from RockSim (`.rse`) and RASP (`.eng`) files the way OpenRocket
//! 23.09 reads them.

use std::f64::consts::PI;

/// One motor's thrust curve and mass history.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Motor {
    pub manufacturer: String,
    pub designation: String,
    /// Case diameter and length, m.
    pub diameter: f64,
    pub length: f64,
    /// Available ejection delays, s (`f64::INFINITY` for plugged).
    pub delays: Vec<f64>,
    /// Samples: time (s), thrust (N), total mass (kg), centre of mass from
    /// the motor's fore end (m).
    pub time: Vec<f64>,
    pub thrust: Vec<f64>,
    pub mass: Vec<f64>,
    pub cg: Vec<f64>,
}

impl Motor {
    /// Fractional index of motor time `t` in the samples.
    fn index(&self, t: f64) -> f64 {
        let n = self.time.len();
        if t <= self.time[0] {
            return 0.0;
        }
        if t >= self.time[n - 1] {
            return (n - 1) as f64;
        }
        let i = self.time.partition_point(|&x| x <= t) - 1;
        let (a, b) = (self.time[i], self.time[i + 1]);
        i as f64 + if b > a { (t - a) / (b - a) } else { 0.0 }
    }

    fn at(v: &[f64], idx: f64) -> f64 {
        let i = idx.floor() as usize;
        let f = idx - i as f64;
        if f < 1e-4 || i + 1 >= v.len() {
            v[i.min(v.len() - 1)]
        } else if 1.0 - f < 1e-4 {
            v[i + 1]
        } else {
            v[i] * (1.0 - f) + v[i + 1] * f
        }
    }

    /// Thrust at motor time `t` (0 before ignition and after burnout), N.
    pub fn thrust_at(&self, t: f64) -> f64 {
        if t < 0.0 || t > self.burn_time() {
            return 0.0;
        }
        Self::at(&self.thrust, self.index(t))
    }

    /// Mean thrust over `[t0, t1]` (exact for the piecewise-linear curve), N.
    pub fn average_thrust(&self, t0: f64, t1: f64) -> f64 {
        if t1 <= t0 {
            return self.thrust_at(t0);
        }
        // Integrate the linear segments between t0 and t1.
        let mut pts = vec![t0];
        pts.extend(self.time.iter().copied().filter(|&x| x > t0 && x < t1));
        pts.push(t1);
        let impulse: f64 = pts
            .windows(2)
            .map(|w| 0.5 * (self.thrust_at(w[0]) + self.thrust_at(w[1])) * (w[1] - w[0]))
            .sum();
        impulse / (t1 - t0)
    }

    /// Total mass at motor time `t`, kg.
    pub fn mass_at(&self, t: f64) -> f64 {
        Self::at(&self.mass, self.index(t.max(0.0)))
    }

    /// Centre of mass from the motor's fore end at motor time `t`, m.
    pub fn cg_at(&self, t: f64) -> f64 {
        // OpenRocket blends mass-weighted positions linearly.
        let idx = self.index(t.max(0.0));
        let i = idx.floor() as usize;
        let f = idx - i as f64;
        if f < 1e-4 || i + 1 >= self.time.len() {
            return self.cg[i.min(self.cg.len() - 1)];
        }
        let (m0, m1) = (self.mass[i] * (1.0 - f), self.mass[i + 1] * f);
        if m0 + m1 > 0.0 {
            (self.cg[i] * m0 + self.cg[i + 1] * m1) / (m0 + m1)
        } else {
            self.cg[i]
        }
    }

    pub fn burn_time(&self) -> f64 {
        *self.time.last().unwrap_or(&0.0)
    }

    pub fn launch_mass(&self) -> f64 {
        self.mass[0]
    }

    pub fn burnout_mass(&self) -> f64 {
        *self.mass.last().unwrap()
    }

    /// Total impulse, N·s.
    pub fn total_impulse(&self) -> f64 {
        self.time
            .windows(2)
            .zip(self.thrust.windows(2))
            .map(|(t, f)| 0.5 * (f[0] + f[1]) * (t[1] - t[0]))
            .sum()
    }

    /// Moments of inertia about the motor's own centre of mass at motor
    /// time `t`, treating it as a solid cylinder: (longitudinal, roll),
    /// kg·m².
    pub fn inertia_at(&self, t: f64) -> (f64, f64) {
        let m = self.mass_at(t);
        let r = 0.5 * self.diameter;
        let roll = 0.5 * m * r * r;
        (m * (3.0 * r * r + self.length * self.length) / 12.0, roll)
    }

    /// Cross-section area of the case, m².
    pub fn area(&self) -> f64 {
        PI * (0.5 * self.diameter).powi(2)
    }
}

/// Clean up a thrust curve as OpenRocket does: a zero point at t = 0, no
/// doubled start or end points, no repeated samples.
fn finalize(time: &mut Vec<f64>, thrust: &mut Vec<f64>, extra: &mut [&mut Vec<f64>]) {
    let eq = |a: f64, b: f64| (a - b).abs() < 1e-9;
    if time.is_empty() {
        return;
    }
    if !eq(time[0], 0.0) {
        time.insert(0, 0.0);
        thrust.insert(0, 0.0);
        for l in extra.iter_mut() {
            let v = l[0];
            l.insert(0, v);
        }
    }
    if time.len() > 1 && eq(time[0], 0.0) && eq(time[1], 0.0) {
        time.remove(0);
        thrust.remove(0);
        for l in extra.iter_mut() {
            l.remove(0);
        }
    }
    let mut i = 0;
    while i + 1 < time.len() {
        if eq(time[i], time[i + 1]) && eq(thrust[i], thrust[i + 1]) {
            time.remove(i);
            thrust.remove(i);
            for l in extra.iter_mut() {
                l.remove(i);
            }
        } else {
            i += 1;
        }
    }
    let n = time.len();
    if n >= 2 && eq(time[n - 2], time[n - 1]) {
        let k = if eq(thrust[n - 2], 0.0) {
            Some(n - 2)
        } else if eq(thrust[n - 1], 0.0) {
            Some(n - 1)
        } else {
            None
        };
        if let Some(k) = k {
            time.remove(k);
            thrust.remove(k);
            for l in extra.iter_mut() {
                l.remove(k);
            }
        }
    }
}

/// Mass over time when burning propellant in proportion to impulse.
fn mass_from_impulse(time: &[f64], thrust: &[f64], total: f64, prop: f64) -> Vec<f64> {
    let dm: Vec<f64> = time
        .windows(2)
        .zip(thrust.windows(2))
        .map(|(t, f)| 0.5 * (f[0] + f[1]) * (t[1] - t[0]))
        .collect();
    let sum: f64 = dm.iter().sum();
    let scale = if sum > 0.0 { prop / sum } else { 0.0 };
    let mut m = total;
    let mut out = vec![m];
    for d in dm {
        m = (m - d * scale).max(0.0);
        out.push(m);
    }
    out
}

fn parse_delays(s: &str) -> Vec<f64> {
    let mut v: Vec<f64> = s
        .split([',', '-'])
        .filter_map(|p| {
            let p = p.trim();
            if p.eq_ignore_ascii_case("p") || p.eq_ignore_ascii_case("plugged") {
                Some(f64::INFINITY)
            } else {
                p.parse::<f64>().ok().filter(|d| *d < 99.0)
            }
        })
        .collect();
    v.sort_by(f64::total_cmp);
    v.dedup();
    v
}

/// A motor from a thrust curve and its loaded and propellant masses (kg),
/// burning propellant in proportion to impulse, the centre of mass held
/// at mid-length (as OpenRocket does for RASP curves).
#[allow(clippy::too_many_arguments)]
pub fn from_curve(
    manufacturer: &str,
    designation: &str,
    diameter: f64,
    length: f64,
    delays: &str,
    mut time: Vec<f64>,
    mut thrust: Vec<f64>,
    total_mass: f64,
    propellant_mass: f64,
) -> Result<Motor, String> {
    if time.len() < 2 || time.len() != thrust.len() {
        return Err(format!(
            "{manufacturer} {designation}: thrust curve too short"
        ));
    }
    let mut idx: Vec<usize> = (0..time.len()).collect();
    idx.sort_by(|&i, &j| time[i].total_cmp(&time[j]));
    let (t0, f0) = (time.clone(), thrust.clone());
    time = idx.iter().map(|&i| t0[i]).collect();
    thrust = idx.iter().map(|&i| f0[i]).collect();
    finalize(&mut time, &mut thrust, &mut []);
    let mass = mass_from_impulse(&time, &thrust, total_mass, propellant_mass);
    Ok(Motor {
        manufacturer: manufacturer.into(),
        designation: designation.into(),
        diameter,
        length,
        delays: parse_delays(delays),
        cg: vec![length / 2.0; time.len()],
        time,
        thrust,
        mass,
    })
}

/// Parse a RockSim `.rse` engine file (one or more `<engine>`).
pub fn parse_rse(text: &str) -> Result<Vec<Motor>, String> {
    let doc = roxmltree::Document::parse(text).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for e in doc.descendants().filter(|n| n.has_tag_name("engine")) {
        let a = |k: &str| e.attribute(k);
        let num = |k: &str| -> Result<f64, String> {
            a(k).ok_or(format!("missing {k}"))?
                .trim()
                .parse::<f64>()
                .map_err(|_| format!("bad {k}"))
        };
        let length = num("len")? / 1000.0;
        let init = num("initWt")? / 1000.0;
        let prop = num("propWt")? / 1000.0;
        let off = |k: &str| matches!(a(k), Some(v) if v == "0" || v.eq_ignore_ascii_case("false"));
        let (mut calc_mass, mut calc_cg) = (!off("auto-calc-mass"), !off("auto-calc-cg"));
        let (mut t, mut f, mut m, mut g) = (vec![], vec![], vec![], vec![]);
        for d in e.descendants().filter(|n| n.has_tag_name("eng-data")) {
            let p = |k: &str| {
                d.attribute(k)
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .unwrap_or(f64::NAN)
            };
            t.push(p("t"));
            f.push(p("f"));
            m.push(p("m") / 1000.0);
            g.push(p("cg") / 1000.0);
        }
        // Sort by time.
        let mut idx: Vec<usize> = (0..t.len()).collect();
        idx.sort_by(|&i, &j| t[i].total_cmp(&t[j]));
        let pick = |v: &Vec<f64>| idx.iter().map(|&i| v[i]).collect::<Vec<_>>();
        let (mut t, mut f, mut m, mut g) = (pick(&t), pick(&f), pick(&m), pick(&g));
        if t.is_empty() {
            return Err("no thrust data".into());
        }
        finalize(&mut t, &mut f, &mut [&mut m, &mut g]);
        let bad = |v: &[f64]| v.iter().any(|x| !x.is_finite() || *x < 0.0);
        calc_mass |= bad(&m);
        calc_cg |= bad(&g);
        if calc_mass {
            m = mass_from_impulse(&t, &f, init, prop);
        }
        if calc_cg {
            g = vec![length / 2.0; t.len()];
        }
        out.push(Motor {
            manufacturer: a("mfg").unwrap_or("").into(),
            designation: a("code").unwrap_or("").into(),
            diameter: num("dia")? / 1000.0,
            length,
            delays: parse_delays(a("delays").unwrap_or("")),
            time: t,
            thrust: f,
            mass: m,
            cg: g,
        });
    }
    if out.is_empty() {
        return Err("no <engine> in file".into());
    }
    Ok(out)
}

/// Parse a RASP `.eng` file (one or more motors).
pub fn parse_eng(text: &str) -> Result<Vec<Motor>, String> {
    let mut out = Vec::new();
    let mut lines = text
        .lines()
        .map(|l| l.split(';').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .peekable();
    while let Some(header) = lines.next() {
        let h: Vec<&str> = header.split_whitespace().collect();
        if h.len() != 7 {
            return Err(format!("bad header line: {header}"));
        }
        let n = |i: usize| {
            h[i].parse::<f64>()
                .map_err(|_| format!("bad number {}", h[i]))
        };
        let (prop, total) = (n(4)?, n(5)?);
        let (mut t, mut f) = (vec![], vec![]);
        while let Some(l) = lines.peek() {
            let v: Vec<f64> = l
                .split_whitespace()
                .filter_map(|x| x.parse::<f64>().ok())
                .collect();
            if v.len() != 2 || l.split_whitespace().count() != 2 {
                break;
            }
            t.push(v[0]);
            f.push(v[1]);
            lines.next();
        }
        if t.len() < 2 {
            return Err("thrust curve too short".into());
        }
        let mut idx: Vec<usize> = (0..t.len()).collect();
        idx.sort_by(|&i, &j| t[i].total_cmp(&t[j]));
        let mut ts: Vec<f64> = idx.iter().map(|&i| t[i]).collect();
        let mut fs: Vec<f64> = idx.iter().map(|&i| f[i]).collect();
        finalize(&mut ts, &mut fs, &mut []);
        let length = n(2)? / 1000.0;
        let mass = mass_from_impulse(&ts, &fs, total, prop);
        out.push(Motor {
            manufacturer: h[6].into(),
            designation: h[0].into(),
            diameter: n(1)? / 1000.0,
            length,
            delays: if h[3].eq_ignore_ascii_case("none") {
                vec![]
            } else {
                parse_delays(h[3])
            },
            cg: vec![length / 2.0; ts.len()],
            time: ts,
            thrust: fs,
            mass,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENG: &str = "; test motor
C6 18 70 0-3-5-7 0.0108 0.0242 Estes
0.1 10
0.2 12
1.7 0
;
";

    #[test]
    fn eng_motor_reads_and_burns() {
        let m = &parse_eng(ENG).unwrap()[0];
        assert_eq!(m.designation, "C6");
        assert_eq!(m.time[0], 0.0); // zero point added
        assert!((m.total_impulse() - (0.5 + 1.1 + 9.0)).abs() < 1e-9);
        assert!((m.launch_mass() - 0.0242).abs() < 1e-12);
        assert!((m.burnout_mass() - 0.0134).abs() < 1e-9);
        assert!((m.thrust_at(0.15) - 11.0).abs() < 1e-9);
        assert_eq!(m.thrust_at(2.0), 0.0);
        assert_eq!(m.delays, vec![0.0, 3.0, 5.0, 7.0]);
        // Mean thrust over the whole burn is impulse / time.
        assert!((m.average_thrust(0.0, 1.7) - m.total_impulse() / 1.7).abs() < 1e-9);
    }

    #[test]
    fn rse_motor_keeps_its_mass_data() {
        let rse = r#"<engine-database><engine-list>
<engine mfg="X" code="H1" dia="38" len="152" initWt="252" propWt="96" delays="0,1000" auto-calc-mass="0" auto-calc-cg="0">
<data><eng-data t="0" f="0" m="252" cg="76"/><eng-data t="1" f="100" m="200" cg="80"/><eng-data t="2" f="0" m="156" cg="90"/></data>
</engine></engine-list></engine-database>"#;
        let m = &parse_rse(rse).unwrap()[0];
        assert!((m.mass_at(1.0) - 0.2).abs() < 1e-12);
        assert!((m.cg_at(2.0) - 0.09).abs() < 1e-12);
        assert_eq!(m.delays, vec![0.0]);
    }
}
