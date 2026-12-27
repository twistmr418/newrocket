//! Plugins: Python scripts that add checks to a survival check.
//!
//! A plugin is a `.py` file. After the built-in checks, each plugin runs as
//! its own process (`python3 plugin.py`, or the interpreter in
//! `NR_PYTHON`). It reads one JSON document on stdin:
//!
//! ```json
//! { "api": 1,
//!   "design": { "name": "...", "parts": [ { "index": 3, "name": "Body tube", "kind": "bodytube", ... } ],
//!               "geometry": { ... } },
//!   "results": { "report": { ... }, "recovery": { ... }, "heating": { ... }, ... } }
//! ```
//!
//! and writes one JSON document on stdout:
//!
//! ```json
//! { "checks": [ { "part": "Body tube", "name": "Paint", "status": "pass", "detail": "..." } ],
//!   "notes": [ "..." ] }
//! ```
//!
//! `part` is a part's name (it must name one part) or its index; `status`
//! is `pass`, `marginal`, `fail` or `no_data`. The Python module has a
//! helper, `rocketcooker.plugin.run(fn)`, that does the reading and writing.
//!
//! A plugin that fails, times out or writes something else never stops the
//! check: what went wrong is added to the report's warnings.

use crate::check::CheckOutput;
use crate::design::Design;
use crate::report::{Check, Status};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Protocol version sent to plugins.
pub const API: u32 = 1;

/// How long one plugin may run.
pub const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum PartRef {
    Index(usize),
    Name(String),
}

#[derive(Debug, Deserialize)]
struct PluginCheck {
    part: PartRef,
    name: String,
    status: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    time: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct Reply {
    #[serde(default)]
    checks: Vec<PluginCheck>,
    #[serde(default)]
    notes: Vec<String>,
}

/// What one plugin did.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PluginRun {
    pub name: String,
    pub path: PathBuf,
    /// Checks it added.
    pub checks: usize,
    pub notes: Vec<String>,
    /// Why it failed, when it did.
    pub error: Option<String>,
}

/// The `.py` files a path names: the file itself, or every `.py` file in a
/// folder (not recursive), sorted by name so runs are repeatable.
pub fn discover(path: &Path) -> Vec<PathBuf> {
    if path.is_dir() {
        let mut v: Vec<PathBuf> = std::fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "py"))
            .filter(|p| !p.file_name().unwrap().to_string_lossy().starts_with('_'))
            .collect();
        v.sort();
        v
    } else {
        vec![path.to_path_buf()]
    }
}

/// The Python interpreter to run plugins with.
pub fn python() -> String {
    if let Ok(p) = std::env::var("NR_PYTHON") {
        if !p.is_empty() {
            return p;
        }
    }
    if cfg!(windows) {
        "python".into()
    } else {
        "python3".into()
    }
}

/// What plugins receive on stdin.
pub fn context(design: &Design, out: &CheckOutput) -> Value {
    let parts: Vec<Value> = design
        .components
        .iter()
        .enumerate()
        .map(|(i, c)| {
            json!({
                "index": i,
                "name": c.name,
                "kind": c.kind,
                "parent": c.parent,
                "stage": c.stage,
                "x": c.x,
                "length": c.length,
                "mass": c.mass,
                "material": c.material.as_ref().map(|m| &m.name),
                "external": c.is_external(),
            })
        })
        .collect();
    json!({
        "api": API,
        "design": {
            "name": design.name,
            "parts": parts,
            "geometry": crate::viewer::geometry(design, None),
        },
        "results": out.to_json(),
    })
}

/// Run each plugin on the check's results and add what they report.
pub fn run_all(plugins: &[PathBuf], design: &Design, out: &mut CheckOutput) -> Vec<PluginRun> {
    if plugins.is_empty() {
        return Vec::new();
    }
    let input = context(design, out).to_string();
    let mut runs = Vec::new();
    for path in plugins {
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "plugin".into());
        let mut run = PluginRun {
            name: name.clone(),
            path: path.clone(),
            checks: 0,
            notes: Vec::new(),
            error: None,
        };
        match exec(path, &input).and_then(|s| apply(&s, &name, design, out)) {
            Ok((n, notes)) => {
                run.checks = n;
                run.notes = notes;
            }
            Err(e) => {
                out.report
                    .warnings
                    .push(format!("Plugin {name} did not run: {e}"));
                run.error = Some(e);
            }
        }
        for n in &run.notes {
            out.report.assumptions.push(format!("{name}: {n}"));
        }
        runs.push(run);
    }
    runs
}

fn exec(path: &Path, input: &str) -> Result<String, String> {
    let py = python();
    let mut child = Command::new(&py)
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("PYTHONIOENCODING", "utf-8")
        .spawn()
        .map_err(|e| format!("could not start {py} ({e}); set NR_PYTHON to your Python"))?;
    // Feed stdin and drain stdout/stderr on threads so a chatty plugin
    // cannot block on a full pipe.
    let mut stdin = child.stdin.take().unwrap();
    let data = input.to_owned();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(data.as_bytes());
    });
    let mut so = child.stdout.take().unwrap();
    let mut se = child.stderr.take().unwrap();
    let out_t = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = so.read_to_string(&mut s);
        s
    });
    let err_t = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = se.read_to_string(&mut s);
        s
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(s) => break s,
            None if start.elapsed() > TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("stopped after {} s", TIMEOUT.as_secs()));
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    let _ = writer.join();
    let stdout = out_t.join().unwrap_or_default();
    let stderr = err_t.join().unwrap_or_default();
    if !status.success() {
        let last = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("no message");
        return Err(format!("exited with {status}: {last}"));
    }
    Ok(stdout)
}

fn status(s: &str) -> Result<Status, String> {
    Ok(
        match s.to_ascii_lowercase().replace([' ', '-'], "_").as_str() {
            "pass" => Status::Pass,
            "marginal" => Status::Marginal,
            "fail" => Status::Fail,
            "no_data" | "nodata" => Status::NoData,
            other => {
                return Err(format!(
                    "unknown status '{other}' (use pass, marginal, fail or no_data)"
                ))
            }
        },
    )
}

/// Parse a plugin's reply and add its checks. Returns how many were added
/// and the plugin's notes.
fn apply(
    stdout: &str,
    plugin: &str,
    design: &Design,
    out: &mut CheckOutput,
) -> Result<(usize, Vec<String>), String> {
    let text = stdout.trim();
    if text.is_empty() {
        return Err("wrote nothing on stdout".into());
    }
    let reply: Reply = serde_json::from_str(text)
        .map_err(|e| format!("reply is not valid JSON for the plugin API ({e})"))?;
    // Check everything before adding anything, so a bad reply adds nothing.
    let mut adds = Vec::new();
    for c in reply.checks {
        let part = match &c.part {
            PartRef::Index(i) if *i < design.components.len() => *i,
            PartRef::Index(i) => return Err(format!("no part with index {i}")),
            PartRef::Name(n) => {
                let hits: Vec<usize> = design
                    .components
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.name == *n)
                    .map(|(i, _)| i)
                    .collect();
                match hits.as_slice() {
                    [i] => *i,
                    [] => return Err(format!("no part named '{n}'")),
                    _ => {
                        return Err(format!(
                            "{} parts are named '{n}'; give the part's index instead",
                            hits.len()
                        ))
                    }
                }
            }
        };
        let check = Check {
            name: format!("{} ({plugin})", c.name),
            status: status(&c.status)?,
            detail: c.detail,
            time: c.time,
        };
        adds.push((part, check));
    }
    let n = adds.len();
    for (part, check) in adds {
        let lib = out
            .report
            .parts
            .iter()
            .find(|p| p.component == part)
            .and_then(|p| p.library_id.clone());
        out.report
            .add_checks(design, part, lib.as_deref(), &[check]);
    }
    Ok((n, reply.notes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::{self, CheckOptions};
    use crate::materials::{Aliases, Library};

    fn output() -> (Design, CheckOutput) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let lib = Library::load_dir(&root.join("materials/library")).unwrap();
        let aliases = Aliases::load(&root.join("materials/aliases.toml")).unwrap();
        let mut d = crate::ork::read_file(
            &root.join("validation/openrocket/or2309/Dual_parachute_deployment.ork"),
        )
        .unwrap();
        let out = check::run(
            &mut d,
            &lib,
            &aliases,
            &CheckOptions {
                sim: Some(2),
                ..Default::default()
            },
        )
        .unwrap();
        (d, out)
    }

    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, body).unwrap();
        p
    }

    fn has_python() -> bool {
        Command::new(python())
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    }

    #[test]
    fn a_plugin_adds_checks_and_a_broken_one_only_warns() {
        if !has_python() {
            eprintln!("no Python; skipped");
            return;
        }
        let dir = std::env::temp_dir().join(format!("nr-plugins-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Fails any fin set whose root chord is under 1 m (all of them), by name.
        script(
            &dir,
            "a_fins.py",
            r#"
import json, sys
ctx = json.load(sys.stdin)
assert ctx["api"] == 1
checks = [{"part": p["index"], "name": "Root chord", "status": "fail",
           "detail": "root chord %.0f mm" % (p["length"] * 1000)}
          for p in ctx["design"]["parts"] if p["kind"] == "trapezoidfinset"]
print(json.dumps({"checks": checks, "notes": ["club rule 4.2"]}))
"#,
        );
        script(&dir, "b_broken.py", "raise SystemExit('boom')\n");
        script(&dir, "c_bad_part.py", "print('{\"checks\": [{\"part\": \"Nope\", \"name\": \"x\", \"status\": \"pass\"}]}')\n");
        script(
            &dir,
            "_helper.py",
            "raise SystemExit('helpers are not plugins')\n",
        );
        let found = discover(&dir);
        assert_eq!(found.len(), 3);

        let (d, mut out) = output();
        let before = out.report.status;
        let runs = run_all(&found, &d, &mut out);
        assert_eq!(runs[0].checks, 1);
        assert!(runs[0].error.is_none());
        assert!(
            runs[1].error.as_deref().unwrap().contains("boom"),
            "{:?}",
            runs[1].error
        );
        assert!(runs[2]
            .error
            .as_deref()
            .unwrap()
            .contains("no part named 'Nope'"));
        let fins = out
            .report
            .parts
            .iter()
            .find(|p| p.kind == "trapezoidfinset")
            .unwrap();
        let c = fins
            .checks
            .iter()
            .find(|c| c.name == "Root chord (a_fins)")
            .unwrap();
        assert_eq!(c.status, Status::Fail);
        assert_eq!(fins.status, Status::Fail);
        assert_eq!(out.report.status, Status::Fail);
        assert_ne!(before, Status::Fail);
        assert!(out
            .report
            .assumptions
            .iter()
            .any(|a| a == "a_fins: club rule 4.2"));
        assert_eq!(
            out.report
                .warnings
                .iter()
                .filter(|w| w.starts_with("Plugin "))
                .count(),
            2
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn replies_are_checked_before_anything_is_added() {
        let (d, mut out) = output();
        let n = out
            .report
            .parts
            .iter()
            .map(|p| p.checks.len())
            .sum::<usize>();
        let bad = r#"{"checks": [{"part": 1, "name": "ok", "status": "pass"}, {"part": 1, "name": "x", "status": "great"}]}"#;
        assert!(apply(bad, "p", &d, &mut out)
            .unwrap_err()
            .contains("unknown status 'great'"));
        assert_eq!(
            out.report
                .parts
                .iter()
                .map(|p| p.checks.len())
                .sum::<usize>(),
            n
        );
        assert!(apply("not json", "p", &d, &mut out).is_err());
        assert!(apply("", "p", &d, &mut out)
            .unwrap_err()
            .contains("nothing"));
    }
}
