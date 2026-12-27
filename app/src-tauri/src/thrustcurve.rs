//! Thrust curves from ThrustCurve.org for motors a design names without
//! one (OpenRocket 23.09 and older save only the motor's name).
//!
//! Each curve fetched is saved as a RASP `.eng` file in the app's motor
//! folder, so it is fetched once and then works offline. The API is the
//! one ThrustCurve.org provides for simulators: `search.json` to find the
//! motor, `download.json` with `data: "samples"` for its thrust curve.

#[cfg(not(feature = "desktop"))]
use crate::web_shim::ureq;
use nr_core::design::{Design, MountedMotor};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

const API: &str = "https://www.thrustcurve.org/api/v1";

/// Where fetched curves are kept; set once at start-up.
pub static MOTOR_DIR: OnceLock<PathBuf> = OnceLock::new();

fn norm(s: &str) -> String {
    s.to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(4))
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("rocketcooker/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// Search results for one query.
fn search_by(a: &ureq::Agent, key: &str, value: &str) -> Result<Vec<Value>, String> {
    let r: Value = a
        .get(&format!("{API}/search.json"))
        .query(key, value)
        .call()
        .map_err(|e| e.to_string())?
        .into_json()
        .map_err(|e| e.to_string())?;
    Ok(r["results"].as_array().cloned().unwrap_or_default())
}

/// The ThrustCurve entry for a motor named in a design: same designation
/// (or common name) and maker.
fn find(a: &ureq::Agent, m: &MountedMotor) -> Result<Option<Value>, String> {
    let want = norm(&m.designation);
    let maker = norm(&m.manufacturer);
    let maker_ok = |v: &Value| {
        maker.is_empty()
            || [&v["manufacturer"], &v["manufacturerAbbrev"]]
                .iter()
                .filter_map(|x| x.as_str())
                .map(norm)
                .any(|n| {
                    n == maker
                        || (maker.len() >= 3 && (n.starts_with(&maker) || maker.starts_with(&n)))
                })
    };
    for key in ["designation", "commonName"] {
        let hits = search_by(a, key, &m.designation)?;
        if let Some(v) = hits.into_iter().find(|v| {
            maker_ok(v)
                && (norm(v["designation"].as_str().unwrap_or("")) == want
                    || norm(v["commonName"].as_str().unwrap_or("")) == want)
        }) {
            return Ok(Some(v));
        }
    }
    Ok(None)
}

/// The motor as a RASP `.eng` file, named as the design names it so the
/// motor database matches it.
pub fn to_eng(m: &MountedMotor, info: &Value, samples: &[(f64, f64)]) -> Option<String> {
    let num = |k: &str| info[k].as_f64();
    let diameter = num("diameter")?;
    let length = num("length")?;
    let total = num("totalWeightG")? / 1000.0;
    let prop = num("propWeightG")? / 1000.0;
    let delays: Vec<String> = info["delays"]
        .as_str()
        .unwrap_or("")
        .split(',')
        .map(|d| d.trim().to_string())
        .filter(|d| !d.is_empty())
        .collect();
    let delays = if delays.is_empty() {
        "P".to_string()
    } else {
        delays.join("-")
    };
    let token = |s: &str| s.split_whitespace().collect::<String>();
    let mut out = format!(
        "; {} {} from ThrustCurve.org ({})\n{} {diameter} {length} {delays} {prop:.4} {total:.4} {}\n",
        m.manufacturer,
        m.designation,
        info["motorId"].as_str().unwrap_or("?"),
        token(&m.designation),
        token(if m.manufacturer.is_empty() {
            info["manufacturerAbbrev"].as_str().unwrap_or("Unknown")
        } else {
            &m.manufacturer
        }),
    );
    for (t, f) in samples {
        out.push_str(&format!("{t:.4} {f:.3}\n"));
    }
    out.push_str(";\n");
    Some(out)
}

fn fetch(a: &ureq::Agent, m: &MountedMotor, dir: &Path) -> Result<PathBuf, String> {
    let info = find(a, m)?.ok_or_else(|| {
        format!(
            "{} {} is not on ThrustCurve.org",
            m.manufacturer, m.designation
        )
    })?;
    let id = info["motorId"].as_str().ok_or("no motor id")?;
    let r: Value = a
        .post(&format!("{API}/download.json"))
        .send_json(json!({ "motorIds": [id], "data": "samples" }))
        .map_err(|e| e.to_string())?
        .into_json()
        .map_err(|e| e.to_string())?;
    // Several data files per motor: certification data first.
    let rank = |v: &Value| match v["source"].as_str() {
        Some("cert") => 0,
        Some("mfr") => 1,
        _ => 2,
    };
    let mut results = r["results"].as_array().cloned().unwrap_or_default();
    results.sort_by_key(rank);
    let samples: Vec<(f64, f64)> = results
        .iter()
        .filter_map(|v| v["samples"].as_array())
        .map(|s| {
            s.iter()
                .filter_map(|p| Some((p["time"].as_f64()?, p["thrust"].as_f64()?)))
                .collect::<Vec<_>>()
        })
        .find(|s| s.len() >= 2)
        .ok_or("ThrustCurve.org has no thrust curve for it")?;
    let text = to_eng(m, &info, &samples).ok_or("ThrustCurve.org lists no size or mass for it")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!(
        "{}_{}.eng",
        norm(&m.manufacturer),
        norm(&m.designation)
    ));
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}

/// A motor the user can pick.
#[derive(serde::Serialize, Clone, Debug)]
pub struct MotorChoice {
    pub manufacturer: String,
    pub designation: String,
    pub common_name: Option<String>,
    /// m
    pub diameter: f64,
    /// m
    pub length: f64,
    /// N·s
    pub total_impulse: Option<f64>,
    /// N
    pub average_thrust: Option<f64>,
    /// s
    pub burn_time: Option<f64>,
    /// Ejection delays, s; empty for plugged.
    pub delays: Vec<f64>,
    /// "this computer" or "ThrustCurve.org".
    pub source: String,
}

fn parse_delays(s: &str) -> Vec<f64> {
    s.split([',', '-'])
        .filter_map(|d| d.trim().parse::<f64>().ok())
        .collect()
}

/// Motors matching `query`: a designation or common name ("I211",
/// "H128W"), or an impulse class ("H"), optionally only those that fit a
/// mount of `diameter` m. Motors on this computer come first; then
/// ThrustCurve.org's, when it can be reached.
pub fn find_motors(query: &str, diameter: Option<f64>, online: bool) -> MotorSearch {
    let q = query.trim();
    if q.is_empty() {
        return MotorSearch::default();
    }
    let nq = norm(q);
    let class = (q.len() == 1 && q.chars().all(|c| c.is_ascii_alphabetic()))
        .then(|| q.to_ascii_uppercase());
    let fits = |d: f64| diameter.is_none_or(|m| d <= m + 0.0005 && d >= m - 0.0125);
    let mut out: Vec<MotorChoice> = Vec::new();
    // On this computer: the app's motor folder, the user's sources, OpenRocket's.
    let extra: Vec<PathBuf> = MOTOR_DIR
        .get()
        .iter()
        .filter(|d| d.exists())
        .map(|d| d.to_path_buf())
        .collect();
    let db = nr_core::motordb::MotorDb::discover(&extra);
    for e in &db.entries {
        let m = &e.motor;
        let name_hit = norm(&m.designation).starts_with(&nq)
            || e.common_name
                .as_deref()
                .is_some_and(|c| norm(c).starts_with(&nq));
        let class_hit = class.as_deref().is_some_and(|c| {
            m.designation
                .to_ascii_uppercase()
                .trim_start_matches(|ch: char| ch.is_ascii_digit())
                .starts_with(c)
        });
        if (name_hit || class_hit) && fits(m.diameter) {
            out.push(MotorChoice {
                manufacturer: m.manufacturer.clone(),
                designation: m.designation.clone(),
                common_name: e.common_name.clone(),
                diameter: m.diameter,
                length: m.length,
                total_impulse: Some(m.total_impulse()),
                average_thrust: (m.burn_time() > 0.0).then(|| m.total_impulse() / m.burn_time()),
                burn_time: Some(m.burn_time()),
                delays: m.delays.iter().cloned().filter(|d| d.is_finite()).collect(),
                source: "this computer".into(),
            });
        }
    }
    let by_impulse = |out: &mut Vec<MotorChoice>| {
        out.sort_by(|a, b| {
            a.total_impulse
                .unwrap_or(0.0)
                .total_cmp(&b.total_impulse.unwrap_or(0.0))
        })
    };
    if !online {
        by_impulse(&mut out);
        return MotorSearch {
            motors: out,
            offline: None,
        };
    }
    // ThrustCurve.org.
    let a = agent();
    let mut req = a
        .get(&format!("{API}/search.json"))
        .query("maxResults", "60");
    req = match &class {
        Some(c) => req.query("impulseClass", c),
        None => req.query("commonName", q),
    };
    if let Some(d) = diameter.filter(|_| class.is_some()) {
        req = req.query("diameter", &format!("{:.0}", d * 1000.0));
    }
    let first = req
        .call()
        .map_err(|e| e.to_string())
        .and_then(|r| r.into_json::<Value>().map_err(|e| e.to_string()));
    let offline = first.as_ref().err().cloned();
    let mut online = first.ok();
    if class.is_none()
        && offline.is_none()
        && online
            .as_ref()
            .is_none_or(|v| v["results"].as_array().is_none_or(|r| r.is_empty()))
    {
        online = a
            .get(&format!("{API}/search.json"))
            .query("designation", q)
            .query("maxResults", "60")
            .call()
            .ok()
            .and_then(|r| r.into_json::<Value>().ok());
    }
    for v in online
        .as_ref()
        .and_then(|v| v["results"].as_array())
        .into_iter()
        .flatten()
    {
        let (Some(d), Some(l)) = (v["diameter"].as_f64(), v["length"].as_f64()) else {
            continue;
        };
        let (d, l) = (d / 1000.0, l / 1000.0);
        if !fits(d) {
            continue;
        }
        let maker = v["manufacturerAbbrev"]
            .as_str()
            .or(v["manufacturer"].as_str())
            .unwrap_or("")
            .to_string();
        let designation = v["designation"].as_str().unwrap_or("").to_string();
        if out.iter().any(|o| {
            norm(&o.designation) == norm(&designation)
                && norm(&o.manufacturer).starts_with(&norm(&maker)[..norm(&maker).len().min(4)])
        }) {
            continue;
        }
        out.push(MotorChoice {
            manufacturer: maker,
            designation,
            common_name: v["commonName"].as_str().map(str::to_string),
            diameter: d,
            length: l,
            total_impulse: v["totImpulseNs"].as_f64(),
            average_thrust: v["avgThrustN"].as_f64(),
            burn_time: v["burnTimeS"].as_f64(),
            delays: parse_delays(v["delays"].as_str().unwrap_or("")),
            source: "ThrustCurve.org".into(),
        });
    }
    by_impulse(&mut out);
    MotorSearch {
        motors: out,
        offline,
    }
}

/// Motors found, and why ThrustCurve.org could not be searched, if it
/// could not.
#[derive(serde::Serialize, Default, Debug)]
pub struct MotorSearch {
    pub motors: Vec<MotorChoice>,
    pub offline: Option<String>,
}

/// Copies thrust-curve files the user picked into the app's motor folder.
pub fn add_files(paths: &[String]) -> Result<(), String> {
    let dir = MOTOR_DIR.get().ok_or("no app data folder")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    for p in paths {
        let p = Path::new(p);
        // Check it reads before keeping it.
        let mut db = nr_core::motordb::MotorDb::default();
        db.add_path(p)?;
        let name = p.file_name().ok_or("not a file")?;
        std::fs::copy(p, dir.join(name)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Gives every motor in the design a curve: from the app's motor folder,
/// the user's own sources and OpenRocket's database, then ThrustCurve.org
/// for any still missing. Notes on motors it could not find go in the
/// design's warnings, and are returned.
pub fn fill(design: &mut Design) -> Vec<String> {
    let notes = fill_inner(design);
    for n in &notes {
        if !design.warnings.contains(n) {
            design.warnings.push(n.clone());
        }
    }
    notes
}

fn fill_inner(design: &mut Design) -> Vec<String> {
    let dir = MOTOR_DIR.get().cloned();
    let extra: Vec<PathBuf> = dir.iter().filter(|d| d.exists()).cloned().collect();
    let mut notes = nr_core::motordb::fill_missing(design, &extra);
    let Some(dir) = dir else { return notes };
    let mut missing: Vec<MountedMotor> = Vec::new();
    for mm in design.motor_mounts.iter().flat_map(|m| m.motors.values()) {
        if design.motor_for(mm).is_none()
            && !missing.iter().any(|x| {
                norm(&x.designation) == norm(&mm.designation)
                    && norm(&x.manufacturer) == norm(&mm.manufacturer)
            })
        {
            missing.push(mm.clone());
        }
    }
    // Ask ThrustCurve.org once per motor per run, so an offline machine
    // doesn't wait on every edit.
    static TRIED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    if let Ok(mut tried) = TRIED.lock() {
        missing.retain(|m| {
            let key = format!("{}|{}", norm(&m.manufacturer), norm(&m.designation));
            if tried.contains(&key) {
                false
            } else {
                tried.push(key);
                true
            }
        });
    }
    if missing.is_empty() {
        return notes;
    }
    let a = agent();
    let mut got = false;
    for m in &missing {
        match fetch(&a, m, &dir) {
            Ok(_) => got = true,
            Err(e) => notes.push(format!(
                "no thrust curve for {} {}: {e}",
                m.manufacturer, m.designation
            )),
        }
        // ThrustCurve.org asks clients to stay under one request a second.
        std::thread::sleep(Duration::from_millis(1100));
    }
    if got {
        notes = nr_core::motordb::fill_missing(design, &[dir]);
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eng_file_reads_back_as_the_motor() {
        let m = MountedMotor {
            digest: None,
            manufacturer: "AeroTech".into(),
            designation: "I211W".into(),
            diameter: 0.038,
            length: 0.248,
            delay: Some(10.0),
            ignition: None,
        };
        // As ThrustCurve.org's search lists the motor (diameter and length
        // in mm, masses in g).
        let info = json!({
            "motorId": "5f4294d200023100000000b9", "designation": "I211W",
            "manufacturer": "AeroTech", "manufacturerAbbrev": "AeroTech",
            "diameter": 38, "length": 248, "delays": "6,8,10,12,14",
            "propWeightG": 251.3, "totalWeightG": 455
        });
        let samples = [(0.0, 0.0), (0.044, 257.3), (1.0, 250.0), (2.324, 0.0)];
        let text = to_eng(&m, &info, &samples).unwrap();
        let motors = nr_core::motor::parse_eng(&text).unwrap();
        assert_eq!(motors.len(), 1);
        let got = &motors[0];
        assert_eq!(got.designation, "I211W");
        assert!((got.diameter - 0.038).abs() < 1e-9);
        assert!((got.launch_mass() - 0.455).abs() < 1e-6);
        assert!(got.delays.contains(&10.0));
        // And the motor database matches it to the mounted motor.
        let dir = std::env::temp_dir().join(format!("nr-tc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("x.eng"), &text).unwrap();
        let db = nr_core::motordb::MotorDb::discover(std::slice::from_ref(&dir));
        assert!(db.find(&m).is_some());
        let _ = std::fs::remove_dir_all(dir);
    }
}
