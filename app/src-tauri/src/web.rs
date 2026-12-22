//! The browser build's entry points (WebAssembly, wasm32-wasip1).
//!
//! The page runs this module in a Web Worker with an in-memory file system
//! (app/web/worker.ts) and calls `nr_invoke` with the same command names and
//! arguments as Tauri's `invoke`, so the window code is the same for the
//! desktop app and the browser. Generated from the command list; see
//! `invoke` below.

use super::*;
use crate::web_shim::tauri;
use serde::de::DeserializeOwned;
use std::sync::OnceLock;

static STATE: OnceLock<AppState> = OnceLock::new();

fn arg<T: DeserializeOwned>(a: &Value, key: &str) -> Result<T, String> {
    serde_json::from_value(a.get(key).cloned().unwrap_or(Value::Null))
        .map_err(|e| format!("argument {key}: {e}"))
}

fn to_json<T: Serialize>(v: T) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

/// Bytes for the page, which turns them back into an ArrayBuffer.
fn bytes(r: tauri::ipc::Response) -> Result<Value, String> {
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(r.0.len() * 4 / 3 + 4);
    for c in r.0.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                s.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    Ok(serde_json::json!({ "$bytes": s }))
}

/// The commands are `async` only for Tauri; here every future is ready.
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match f.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(v) => v,
        std::task::Poll::Pending => {
            panic!("a command waited on something that never comes in the browser build")
        }
    }
}

/// Sets up the materials library and folders. `config`: JSON with
/// `materials` (the bundled library's folder) and `user` (the user's own
/// folder: materials and motor curves, kept by the page between visits).
pub fn init(config: &Value) -> Result<(), String> {
    std::panic::set_hook(Box::new(|p| {
        web_shim::emit_event("panic", Value::String(p.to_string()));
    }));
    let dir = PathBuf::from(config["materials"].as_str().unwrap_or("/materials"));
    let user = config["user"].as_str().map(PathBuf::from);
    if let Some(u) = &user {
        let _ = std::fs::create_dir_all(u.join("materials"));
        let _ = std::fs::create_dir_all(u.join("motors"));
        let _ = thrustcurve::MOTOR_DIR.set(u.join("motors"));
    }
    let m = Materials::load(dir, user.map(|u| u.join("materials")))?;
    STATE
        .set(AppState {
            materials: std::sync::RwLock::new(Arc::new(m)),
            session: Mutex::new(None),
            plugin_dir: None,
            stop_optimizer: Arc::default(),
        })
        .map_err(|_| "already started".to_string())
}

/// Runs one command, as Tauri's `invoke(cmd, args)` would.
pub fn invoke(cmd: &str, a: Value) -> Result<Value, String> {
    let st: St = STATE.get().ok_or("not started")?;
    match cmd {
        "add_motor_files" => {
            let paths: Vec<String> = arg(&a, "paths")?;
            to_json(block_on(add_motor_files(paths, st))?)
        }
        "import_flight_csv" => {
            let path: String = arg(&a, "path")?;
            to_json(block_on(import_flight_csv(path, st))?)
        }
        "open_design" => {
            let path: String = arg(&a, "path")?;
            to_json(block_on(open_design(path, st))?)
        }
        "new_design" => {
            let name: Option<String> = arg(&a, "name")?;
            to_json(block_on(new_design(name, st))?)
        }
        "decal_image" => {
            let name: String = arg(&a, "name")?;
            bytes(decal_image(name, st)?)
        }
        "set_appearance" => {
            let id: String = arg(&a, "id")?;
            let appearance: Option<nr_core::design::Appearance> = arg(&a, "appearance")?;
            to_json(block_on(set_appearance(id, appearance, st))?)
        }
        "add_decal" => {
            let id: String = arg(&a, "id")?;
            let path: String = arg(&a, "path")?;
            to_json(block_on(add_decal(id, path, st))?)
        }
        "read_step" => {
            let path: String = arg(&a, "path")?;
            bytes(read_step(path)?)
        }
        "add_step_part" => {
            let parent: String = arg(&a, "parent")?;
            let name: String = arg(&a, "name")?;
            let part: nr_core::orkbuild::StepPart = arg(&a, "part")?;
            to_json(block_on(add_step_part(parent, name, part, st))?)
        }
        "add_part" => {
            let parent: String = arg(&a, "parent")?;
            let kind: String = arg(&a, "kind")?;
            let label: Option<String> = arg(&a, "label")?;
            to_json(block_on(add_part(parent, kind, label, st))?)
        }
        "remove_part" => {
            let id: String = arg(&a, "id")?;
            to_json(block_on(remove_part(id, st))?)
        }
        "move_part" => {
            let id: String = arg(&a, "id")?;
            let dir: i32 = arg(&a, "dir")?;
            to_json(block_on(move_part(id, dir, st))?)
        }
        "reset_size" => {
            let id: String = arg(&a, "id")?;
            to_json(block_on(reset_size(id, st))?)
        }
        "set_fin_tabs" => {
            let id: String = arg(&a, "id")?;
            let on: bool = arg(&a, "on")?;
            to_json(block_on(set_fin_tabs(id, on, st))?)
        }
        "place_part" => {
            let id: String = arg(&a, "id")?;
            let method: String = arg(&a, "method")?;
            let offset: f64 = arg(&a, "offset")?;
            to_json(block_on(place_part(id, method, offset, st))?)
        }
        "set_motor" => {
            let mount: String = arg(&a, "mount")?;
            let manufacturer: String = arg(&a, "manufacturer")?;
            let designation: String = arg(&a, "designation")?;
            let diameter: f64 = arg(&a, "diameter")?;
            let length: f64 = arg(&a, "length")?;
            let delay: Option<f64> = arg(&a, "delay")?;
            let config: Option<String> = arg(&a, "config")?;
            let best_of: Option<Vec<f64>> = arg(&a, "bestOf")?;
            to_json(block_on(set_motor(
                mount,
                manufacturer,
                designation,
                diameter,
                length,
                delay,
                config,
                best_of,
                st,
            ))?)
        }
        "search_motors" => {
            let query: String = arg(&a, "query")?;
            let diameter: Option<f64> = arg(&a, "diameter")?;
            let online: Option<bool> = arg(&a, "online")?;
            to_json(block_on(search_motors(query, diameter, online))?)
        }
        "catalogue" => {
            let id: String = arg(&a, "id")?;
            let query: String = arg(&a, "query")?;
            to_json(block_on(catalogue(id, query, st))?)
        }
        "apply_preset" => {
            let id: String = arg(&a, "id")?;
            let index: usize = arg(&a, "index")?;
            to_json(block_on(apply_preset(id, index, st))?)
        }
        "set_fin_points" => {
            let id: String = arg(&a, "id")?;
            let points: Vec<[f64; 2]> = arg(&a, "points")?;
            to_json(block_on(set_fin_points(id, points, st))?)
        }
        "add_flight" => {
            let name: String = arg(&a, "name")?;
            let from: usize = arg(&a, "from")?;
            to_json(block_on(add_flight(name, from, st))?)
        }
        "set_flight_control" => {
            let index = arg(&a, "index")?;
            let extensions = arg(&a, "extensions")?;
            to_json(block_on(set_flight_control(index, extensions, st))?)
        }
        "rename_flight" => {
            let index: usize = arg(&a, "index")?;
            let name: String = arg(&a, "name")?;
            to_json(block_on(rename_flight(index, name, st))?)
        }
        "remove_flight" => {
            let index: usize = arg(&a, "index")?;
            to_json(block_on(remove_flight(index, st))?)
        }
        "edit_part" => {
            let id: String = arg(&a, "id")?;
            let property: String = arg(&a, "property")?;
            let value: String = arg(&a, "value")?;
            to_json(block_on(edit_part(id, property, value, st))?)
        }
        "component_analysis" => {
            let mach: f64 = arg(&a, "mach")?;
            let max_mach: Option<f64> = arg(&a, "maxMach")?;
            to_json(block_on(component_analysis(mach, max_mach, st))?)
        }
        "tunables" => to_json(tunables(st)?),
        "optimize" => {
            let options: nr_core::optimize::Options = arg(&a, "options")?;
            to_json(block_on(optimize(options, tauri::AppHandle, st))?)
        }
        "stop_optimize" => {
            stop_optimize(st);
            Ok(Value::Null)
        }
        "apply_values" => {
            let variables: Vec<nr_core::optimize::Variable> = arg(&a, "variables")?;
            let values: Vec<f64> = arg(&a, "values")?;
            to_json(block_on(apply_values(variables, values, st))?)
        }
        "scale_design" => {
            let factor: f64 = arg(&a, "factor")?;
            to_json(block_on(scale_design(factor, st))?)
        }
        "clear_property" => {
            let id: String = arg(&a, "id")?;
            let property: String = arg(&a, "property")?;
            to_json(block_on(clear_property(id, property, st))?)
        }
        "set_override_children" => {
            let id: String = arg(&a, "id")?;
            let property: String = arg(&a, "property")?;
            let on: bool = arg(&a, "on")?;
            to_json(block_on(set_override_children(id, property, on, st))?)
        }
        "set_launch_site" => {
            let site: nr_core::orkedit::LaunchSite = arg(&a, "site")?;
            to_json(block_on(set_launch_site(site, st))?)
        }
        "set_rating" => {
            let id: String = arg(&a, "id")?;
            let library_id: Option<String> = arg(&a, "libraryId")?;
            let rating_lb: Option<f64> = arg(&a, "ratingLb")?;
            to_json(block_on(set_rating(id, library_id, rating_lb, st))?)
        }
        "rename_part" => {
            let id: String = arg(&a, "id")?;
            let name: String = arg(&a, "name")?;
            to_json(block_on(rename_part(id, name, st))?)
        }
        "set_part_material" => {
            let id: String = arg(&a, "id")?;
            let library_id: String = arg(&a, "libraryId")?;
            to_json(block_on(set_part_material(id, library_id, st))?)
        }
        "undo" => to_json(block_on(undo(st))?),
        "redo" => to_json(block_on(redo(st))?),
        "save_design" => {
            let path: Option<String> = arg(&a, "path")?;
            to_json(block_on(save_design(path, st))?)
        }
        "library" => to_json(library(st)),
        "materials_dir" => to_json(materials_dir(st)),
        "startup_file" => to_json(startup_file()),
        "flight" => {
            let sim: usize = arg(&a, "sim")?;
            to_json(block_on(flight(sim, st))?)
        }
        "flight_data" => {
            let sim: usize = arg(&a, "sim")?;
            let imperial: bool = arg(&a, "imperial")?;
            to_json(block_on(flight_data(sim, imperial, st))?)
        }
        "export_flight_csv" => {
            let sim: usize = arg(&a, "sim")?;
            let branch: usize = arg(&a, "branch")?;
            let keys: Vec<String> = arg(&a, "keys")?;
            let imperial: bool = arg(&a, "imperial")?;
            let path: String = arg(&a, "path")?;
            to_json(block_on(export_flight_csv(
                sim, branch, keys, imperial, path, st,
            ))?)
        }
        "load_log" => {
            let path: String = arg(&a, "path")?;
            let sim: usize = arg(&a, "sim")?;
            to_json(block_on(load_log(path, sim, st))?)
        }
        "disperse" => {
            let sim: usize = arg(&a, "sim")?;
            let runs: Option<usize> = arg(&a, "runs")?;
            to_json(block_on(disperse(sim, runs, st))?)
        }
        "plugins" => to_json(plugins(st)),
        "run_check" => {
            let options: CheckOptions = arg(&a, "options")?;
            let use_plugins: Option<bool> = arg(&a, "usePlugins")?;
            to_json(block_on(run_check(options, use_plugins, st))?)
        }
        "fit_nose" => {
            let profile: Vec<[f64; 2]> = arg(&a, "profile")?;
            to_json(fit_nose(profile)?)
        }
        "apply_nose_fit" => {
            let id: String = arg(&a, "id")?;
            let shape: String = arg(&a, "shape")?;
            let parameter: f64 = arg(&a, "parameter")?;
            let length: f64 = arg(&a, "length")?;
            let radius: f64 = arg(&a, "radius")?;
            let shoulder: Option<[f64; 2]> = arg(&a, "shoulder")?;
            to_json(block_on(apply_nose_fit(
                id, shape, parameter, length, radius, shoulder, st,
            ))?)
        }
        "export_step" => {
            let path: String = arg(&a, "path")?;
            to_json(block_on(export_step(path, st))?)
        }
        "export_templates" => {
            let path: String = arg(&a, "path")?;
            to_json(block_on(export_templates(path, st))?)
        }
        "export_datasheet" => {
            let path: String = arg(&a, "path")?;
            to_json(block_on(export_datasheet(path, st))?)
        }
        "save_svg" => {
            let path: String = arg(&a, "path")?;
            let svg: String = arg(&a, "svg")?;
            to_json(block_on(save_svg(path, svg))?)
        }
        "save_media" => {
            let path: String = arg(&a, "path")?;
            let data: String = arg(&a, "data")?;
            to_json(block_on(save_media(path, data))?)
        }
        "material_detail" => {
            let id: String = arg(&a, "id")?;
            to_json(matlib::material_detail(id, st)?)
        }
        "material_schema" => to_json(matlib::material_schema(st)),
        "save_material" => {
            let material: nr_core::materials::Material = arg(&a, "material")?;
            let replace: bool = arg(&a, "replace")?;
            to_json(matlib::save_material(material, replace, st)?)
        }
        "delete_material" => {
            let id: String = arg(&a, "id")?;
            to_json(matlib::delete_material(id, st)?)
        }
        "import_material" => {
            let path: String = arg(&a, "path")?;
            to_json(matlib::import_material(path, st)?)
        }
        "export_material" => {
            let id: String = arg(&a, "id")?;
            let path: String = arg(&a, "path")?;
            to_json(matlib::export_material(id, path, st)?)
        }
        _ => Err(format!("{cmd} isn't available in the browser")),
    }
}

// ---------- the module's exports (C ABI, called from the worker) ----------

/// Room for `len` bytes, for the page to write a request into.
#[no_mangle]
pub extern "C" fn nr_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// Gives back what `nr_alloc` or a reply took.
///
/// # Safety
/// `ptr` and `len` must come from `nr_alloc` or a reply of this module.
#[no_mangle]
pub unsafe extern "C" fn nr_free(ptr: *mut u8, len: usize) {
    drop(Vec::from_raw_parts(ptr, 0, len.max(1)));
}

/// Reads a request the page wrote with `nr_alloc`.
unsafe fn take(ptr: *mut u8, len: usize) -> Value {
    let v = Vec::from_raw_parts(ptr, len, len.max(1));
    serde_json::from_slice(&v).unwrap_or(Value::Null)
}

/// A reply for the page: (ptr << 32 | len), freed with `nr_free`.
fn reply(r: Result<Value, String>) -> u64 {
    let v = match r {
        Ok(v) => serde_json::json!({ "ok": v }),
        Err(e) => serde_json::json!({ "err": e }),
    };
    let mut b = serde_json::to_vec(&v)
        .unwrap_or_default()
        .into_boxed_slice();
    let (p, n) = (b.as_mut_ptr() as u64, b.len() as u64);
    std::mem::forget(b);
    (p << 32) | n
}

/// Starts the backend; see `init`.
///
/// # Safety
/// The request must have been written with `nr_alloc`.
#[no_mangle]
pub unsafe extern "C" fn nr_init(ptr: *mut u8, len: usize) -> u64 {
    reply(init(&take(ptr, len)).map(|_| Value::Null))
}

/// Runs a command: request JSON `{cmd, args}`, reply `{ok}` or `{err}`.
///
/// # Safety
/// The request must have been written with `nr_alloc`.
#[no_mangle]
pub unsafe extern "C" fn nr_invoke(ptr: *mut u8, len: usize) -> u64 {
    let req = take(ptr, len);
    let cmd = req["cmd"].as_str().unwrap_or_default().to_string();
    reply(invoke(&cmd, req["args"].clone()))
}
