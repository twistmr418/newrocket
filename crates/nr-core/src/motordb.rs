//! Thrust curves for motors a design names but does not carry.
//!
//! OpenRocket 23.09 and older save only the motor's name in the `.ork`
//! file, so the curve has to come from a motor database. Sources, in
//! order:
//!
//! - files and folders given by the caller or in `NR_MOTORS` (separated
//!   like `PATH`): RASP `.eng`, RockSim `.rse`, or OpenRocket's SQLite
//!   `motors.db`;
//! - OpenRocket's own database if it is installed (`motors.db` in its
//!   library folder, which OpenRocket 24 and later keep up to date from
//!   ThrustCurve.org) and its user thrust-curve folder.
//!
//! No curves are bundled: most ThrustCurve.org curves carry no licence
//! statement, so they are read from the user's own copy.

use crate::design::{Design, MountedMotor};
use crate::motor::{self, Motor};
use std::path::{Path, PathBuf};

/// A curve with where it came from and how much to trust it.
#[derive(Debug, Clone)]
pub struct Entry {
    pub motor: Motor,
    /// Manufacturer's short name, when the source gives one.
    pub abbrev: Option<String>,
    /// Also known as (ThrustCurve common name).
    pub common_name: Option<String>,
    /// `cert`, `mfr`, `user` or empty.
    pub data_source: String,
    pub origin: String,
    /// 0 for sources the user named, 1 for OpenRocket's folders.
    pub priority: u8,
}

/// Every curve found in the given sources.
#[derive(Debug, Clone, Default)]
pub struct MotorDb {
    pub entries: Vec<Entry>,
    /// Sources that could not be read, with the reason.
    pub problems: Vec<String>,
}

/// OpenRocket's per-user folders that hold motors on this platform.
pub fn openrocket_paths() -> Vec<PathBuf> {
    let mut base = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        base.push(PathBuf::from(appdata).join("OpenRocket"));
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home = PathBuf::from(home);
        base.push(home.join(".openrocket"));
        base.push(home.join("Library/Application Support/OpenRocket"));
        base.push(home.join("OpenRocket"));
    }
    let mut out = Vec::new();
    for b in base {
        out.push(b.join("libraries/motors/motors.db"));
        out.push(b.join("ThrustCurves"));
    }
    out
}

/// `NR_MOTORS` entries.
pub fn env_paths() -> Vec<PathBuf> {
    std::env::var_os("NR_MOTORS")
        .map(|v| std::env::split_paths(&v).collect())
        .unwrap_or_default()
}

impl MotorDb {
    /// Reads `extra` sources, then `NR_MOTORS`, then OpenRocket's folders.
    /// Missing default folders are skipped quietly.
    pub fn discover(extra: &[PathBuf]) -> MotorDb {
        let mut db = MotorDb::default();
        for p in extra.iter().chain(env_paths().iter()) {
            if let Err(e) = db.add_path(p) {
                db.problems.push(format!("{}: {e}", p.display()));
            }
        }
        let named = db.entries.len();
        for p in openrocket_paths() {
            if p.exists() {
                if let Err(e) = db.add_path(&p) {
                    db.problems.push(format!("{}: {e}", p.display()));
                }
            }
        }
        for e in &mut db.entries[named..] {
            e.priority = 1;
        }
        db
    }

    /// Adds a `.eng`, `.rse` or `.db` file, or every such file in a folder.
    pub fn add_path(&mut self, p: &Path) -> Result<(), String> {
        if p.is_dir() {
            let mut files: Vec<PathBuf> = std::fs::read_dir(p)
                .map_err(|e| e.to_string())?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .collect();
            files.sort();
            for f in files {
                if f.is_dir() {
                    self.add_path(&f)?;
                } else if ext(&f).is_some() {
                    if let Err(e) = self.add_file(&f) {
                        self.problems.push(format!("{}: {e}", f.display()));
                    }
                }
            }
            return Ok(());
        }
        if !p.exists() {
            return Err("not found".into());
        }
        self.add_file(p)
    }

    fn add_file(&mut self, p: &Path) -> Result<(), String> {
        let origin = p.display().to_string();
        let plain = |motors: Vec<Motor>| -> Vec<Entry> {
            motors
                .into_iter()
                .map(|m| Entry {
                    motor: m,
                    abbrev: None,
                    common_name: None,
                    data_source: String::new(),
                    origin: origin.clone(),
                    priority: 0,
                })
                .collect()
        };
        match ext(p) {
            Some("eng") => {
                let t = read_text(p)?;
                self.entries.extend(plain(motor::parse_eng(&t)?));
            }
            Some("rse") => {
                let t = read_text(p)?;
                self.entries.extend(plain(motor::parse_rse(&t)?));
            }
            Some("db") => self.entries.extend(read_openrocket_db(p)?),
            _ => return Err("not a .eng, .rse or .db file".into()),
        }
        Ok(())
    }

    /// The best curve for a motor named in a design: same designation (or
    /// ThrustCurve common name) and maker, closest size; sources the user
    /// named first, then certification data before manufacturer data before
    /// user-submitted curves.
    pub fn find(&self, m: &MountedMotor) -> Option<&Entry> {
        let want = norm(&m.designation);
        let maker = norm(&m.manufacturer);
        let maker_ok = |e: &Entry| {
            maker.is_empty() || same_maker(&maker, &norm(&e.motor.manufacturer)) || {
                let name = norm(&e.motor.manufacturer);
                let abbrev = e.abbrev.as_deref().map(norm).unwrap_or_default();
                name == maker
                    || abbrev == maker
                    || (maker.len() >= 3 && (name.starts_with(&maker) || maker.starts_with(&name)))
            }
        };
        let size_ok = |e: &Entry| {
            (m.diameter <= 0.0 || (e.motor.diameter - m.diameter).abs() < 0.0015)
                && (m.length <= 0.0 || (e.motor.length - m.length).abs() < 0.2 * m.length)
        };
        let rank = |e: &Entry| match e.data_source.as_str() {
            "cert" => 0,
            "mfr" => 1,
            "user" => 2,
            _ => 3,
        };
        let by_name = |e: &&Entry| norm(&e.motor.designation) == want;
        let by_common = |e: &&Entry| e.common_name.as_deref().map(norm) == Some(want.clone());
        // Same maker, size, class and thrust under another spelling, as in
        // CTI's `4895L1395-P` and RASP's `L1395-BS`. Only with a known size.
        let core = class_and_thrust(&m.designation);
        let by_core = |e: &&Entry| {
            !maker.is_empty()
                && m.diameter > 0.0
                && m.length > 0.0
                && core.is_some()
                && class_and_thrust(&e.motor.designation) == core
        };
        for pick in [&by_name as &dyn Fn(&&Entry) -> bool, &by_common, &by_core] {
            let best = self
                .entries
                .iter()
                .filter(|e| pick(e) && maker_ok(e) && size_ok(e))
                .min_by(|a, b| {
                    (a.priority, rank(a)).cmp(&(b.priority, rank(b))).then(
                        (a.motor.length - m.length)
                            .abs()
                            .total_cmp(&(b.motor.length - m.length).abs()),
                    )
                });
            if best.is_some() {
                return best;
            }
        }
        None
    }
}

/// Motor files are often Latin-1; their numbers are ASCII either way.
fn read_text(p: &Path) -> Result<String, String> {
    let b = std::fs::read(p).map_err(|e| e.to_string())?;
    let b = b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b);
    Ok(String::from_utf8_lossy(b).into_owned())
}

fn ext(p: &Path) -> Option<&'static str> {
    let e = p.extension()?.to_str()?.to_ascii_lowercase();
    ["eng", "rse", "db"].into_iter().find(|x| *x == e)
}

/// RASP files name makers by the codes of the certification lists.
fn same_maker(a: &str, b: &str) -> bool {
    const CODES: [(&str, &str); 8] = [
        ("at", "aerotech"),
        ("cti", "cesaronitechnology"),
        ("amw", "animalmotorworks"),
        ("ctr", "contrailrockets"),
        ("hyp", "hypertek"),
        ("lr", "lokiresearch"),
        ("kba", "kosdonbyaerotech"),
        ("gr", "gorillarocketmotors"),
    ];
    let full = |s: &str| {
        CODES
            .iter()
            .find(|(code, _)| *code == s)
            .map_or(s.to_string(), |(_, name)| name.to_string())
    };
    full(a) == full(b)
}

/// Letter and average thrust: `L1395` from `4895L1395-P` or `L1395-BS`.
fn class_and_thrust(designation: &str) -> Option<String> {
    let d = designation.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits: String = d.chars().skip(1).take_while(char::is_ascii_digit).collect();
    let letter = d.chars().next().filter(char::is_ascii_uppercase)?;
    (!digits.is_empty()).then(|| format!("{letter}{digits}"))
}

fn norm(s: &str) -> String {
    s.to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

/// OpenRocket's `motors.db` (schema 2): needs SQLite, which this build left out.
#[cfg(not(feature = "sqlite"))]
pub fn read_openrocket_db(p: &Path) -> Result<Vec<Entry>, String> {
    Err(format!(
        "{}: OpenRocket motor databases can't be read in this build; use .eng or .rse files",
        p.display()
    ))
}

/// OpenRocket's `motors.db` (schema 2): every curve of every motor.
#[cfg(feature = "sqlite")]
pub fn read_openrocket_db(p: &Path) -> Result<Vec<Entry>, String> {
    use rusqlite::{Connection, OpenFlags};
    let c = Connection::open_with_flags(p, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| e.to_string())?;
    let mut q = c
        .prepare(
            "SELECT tc.id, mf.name, mf.abbrev, m.designation, m.common_name, m.diameter, \
             m.length, m.delays, m.total_weight, m.propellant_weight, tc.source \
             FROM thrust_curves tc JOIN motors m ON m.id = tc.motor_id \
             JOIN manufacturers mf ON mf.id = m.manufacturer_id ORDER BY tc.id",
        )
        .map_err(|e| format!("not an OpenRocket motor database: {e}"))?;
    let mut pts = c
        .prepare(
            "SELECT time_seconds, force_newtons FROM thrust_data WHERE curve_id = ?1 ORDER BY id",
        )
        .map_err(|e| e.to_string())?;
    let rows = q
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<f64>>(5)?,
                r.get::<_, Option<f64>>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<f64>>(8)?,
                r.get::<_, Option<f64>>(9)?,
                r.get::<_, Option<String>>(10)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let (id, maker, abbrev, desig, common, dia, len, delays, total, prop, src) =
            row.map_err(|e| e.to_string())?;
        let (Some(dia), Some(len), Some(total), Some(prop)) = (dia, len, total, prop) else {
            continue;
        };
        let data: Vec<(f64, f64)> = pts
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .collect();
        let (t, f): (Vec<f64>, Vec<f64>) = data.into_iter().unzip();
        let Ok(m) = motor::from_curve(
            &maker,
            &desig,
            dia / 1000.0,
            len / 1000.0,
            delays.as_deref().unwrap_or(""),
            t,
            f,
            total / 1000.0,
            prop / 1000.0,
        ) else {
            continue;
        };
        out.push(Entry {
            motor: m,
            abbrev,
            common_name: common,
            data_source: src.unwrap_or_default(),
            origin: format!("{} (curve {id})", p.display()),
            priority: 0,
        });
    }
    Ok(out)
}

/// Fills motors the design names without a curve from `extra`,
/// `NR_MOTORS` and OpenRocket's folders; reads them only when needed.
pub fn fill_missing(design: &mut Design, extra: &[PathBuf]) -> Vec<String> {
    let missing = design
        .motor_mounts
        .iter()
        .flat_map(|m| m.motors.values())
        .any(|mm| design.motor_for(mm).is_none());
    if !missing {
        return Vec::new();
    }
    let db = MotorDb::discover(extra);
    let mut notes = db.problems.clone();
    if db.entries.is_empty() {
        notes.push(
            "the design names motors without thrust curves and no motor database was found: \
             install OpenRocket 24 or later, or pass .eng/.rse files or OpenRocket's motors.db \
             with --motors"
                .into(),
        );
    }
    notes.extend(design.fill_motors(&db));
    notes
}

impl Design {
    /// Gives every motor the design names without a curve one from `db`.
    /// Returns a note per motor filled, and per motor still missing.
    pub fn fill_motors(&mut self, db: &MotorDb) -> Vec<String> {
        let mut notes = Vec::new();
        let mut done: Vec<String> = Vec::new();
        for mi in 0..self.motor_mounts.len() {
            let keys: Vec<String> = self.motor_mounts[mi].motors.keys().cloned().collect();
            for k in keys {
                let mm = self.motor_mounts[mi].motors[&k].clone();
                if self.motor_for(&mm).is_some() {
                    continue;
                }
                let label = format!("{} {}", mm.manufacturer, mm.designation);
                match db.find(&mm) {
                    Some(e) => {
                        // One file can hold many motors, so name the motor too.
                        let key = format!(
                            "db:{}#{} {} {:.1}x{:.1}",
                            e.origin,
                            e.motor.manufacturer,
                            e.motor.designation,
                            e.motor.diameter * 1000.0,
                            e.motor.length * 1000.0
                        );
                        self.motor_data
                            .entry(key.clone())
                            .or_insert_with(|| e.motor.clone());
                        self.motor_mounts[mi].motors.get_mut(&k).unwrap().digest = Some(key);
                        if !done.contains(&label) {
                            notes.push(format!(
                                "{label}: thrust curve from {}{}",
                                e.origin,
                                if e.data_source.is_empty() {
                                    String::new()
                                } else {
                                    format!(" ({} data)", e.data_source)
                                }
                            ));
                            done.push(label);
                        }
                    }
                    None => {
                        if !done.contains(&label) {
                            notes.push(format!("{label}: no thrust curve found"));
                            done.push(label);
                        }
                    }
                }
            }
        }
        notes
    }
}

#[cfg(all(test, feature = "sqlite"))]
mod tests {
    use super::*;

    fn db_file(dir: &Path) -> PathBuf {
        let p = dir.join("motors.db");
        let c = rusqlite::Connection::open(&p).unwrap();
        c.execute_batch(
            "CREATE TABLE manufacturers (id INTEGER PRIMARY KEY, name TEXT, abbrev TEXT);
             CREATE TABLE motors (id INTEGER PRIMARY KEY, manufacturer_id INTEGER, designation TEXT,
               common_name TEXT, diameter REAL, length REAL, delays TEXT, total_weight REAL,
               propellant_weight REAL);
             CREATE TABLE thrust_curves (id INTEGER PRIMARY KEY, motor_id INTEGER, source TEXT);
             CREATE TABLE thrust_data (id INTEGER PRIMARY KEY, curve_id INTEGER, time_seconds REAL,
               force_newtons REAL);
             INSERT INTO manufacturers VALUES (1, 'Estes Industries', 'Estes'), (2, 'AeroTech', 'AT');
             INSERT INTO motors VALUES (1, 1, 'C11', 'C11', 24, 70, '0,3,5,7', 35.3, 12.0),
               (2, 2, 'F52T', 'F52', 29, 124, '5,8,11', 121.4, 36.6);
             INSERT INTO thrust_curves VALUES (1, 1, 'user'), (2, 1, 'cert'), (3, 2, 'cert');
             INSERT INTO thrust_data (curve_id, time_seconds, force_newtons) VALUES
               (1, 0.1, 20), (1, 0.8, 0),
               (2, 0.05, 25), (2, 0.4, 10), (2, 0.85, 0),
               (3, 0.1, 70), (3, 1.5, 0);",
        )
        .unwrap();
        p
    }

    fn mounted(maker: &str, desig: &str, dia: f64) -> MountedMotor {
        MountedMotor {
            digest: None,
            manufacturer: maker.into(),
            designation: desig.into(),
            diameter: dia,
            length: 0.0,
            delay: None,
            ignition: None,
        }
    }

    #[test]
    fn same_motor_under_another_spelling() {
        assert_eq!(class_and_thrust("4895L1395-P").as_deref(), Some("L1395"));
        assert_eq!(class_and_thrust("L1395-BS").as_deref(), Some("L1395"));
        assert_eq!(class_and_thrust("I600R").as_deref(), Some("I600"));
        assert_eq!(class_and_thrust("P-5"), None);
        assert!(same_maker("cti", "cesaronitechnology"));
        assert!(!same_maker("at", "cti"));
        let curve = "L1395-BS 75 621 0 2.475 4.323 CTI\n0.02 100\n3.4 0\n";
        let mut db = MotorDb::default();
        db.entries.push(Entry {
            motor: motor::parse_eng(curve).unwrap().remove(0),
            abbrev: None,
            common_name: None,
            data_source: String::new(),
            origin: String::new(),
            priority: 0,
        });
        let mut m = mounted("Cesaroni Technology", "4895L1395-P", 0.075);
        m.length = 0.621;
        assert!(db.find(&m).is_some());
        m.diameter = 0.098;
        assert!(db.find(&m).is_none());
    }

    #[test]
    fn reads_openrocket_db_and_picks_the_certified_curve() {
        let dir = std::env::temp_dir().join(format!("nr-motordb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut db = MotorDb::default();
        db.add_path(&db_file(&dir)).unwrap();
        assert_eq!(db.entries.len(), 3);
        // OpenRocket files say "Estes" and "C11".
        let e = db.find(&mounted("Estes", "C11", 0.024)).unwrap();
        assert_eq!(e.data_source, "cert");
        let m = &e.motor;
        assert!((m.launch_mass() - 0.0353).abs() < 1e-9);
        assert!((m.burnout_mass() - (0.0353 - 0.012)).abs() < 1e-6);
        assert_eq!(m.delays, vec![0.0, 3.0, 5.0, 7.0]);
        // By common name, maker abbreviation, and size.
        assert!(db.find(&mounted("AT", "F52", 0.029)).is_some());
        assert!(db.find(&mounted("AeroTech", "F52", 0.038)).is_none());
        assert!(db.find(&mounted("Cesaroni", "F52", 0.029)).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }
}
