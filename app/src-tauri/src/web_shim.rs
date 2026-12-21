//! Stand-ins for the parts of `tauri` and `ureq` the commands use, for the
//! browser build (WebAssembly). The commands are written once, against the
//! desktop names; here those names do the browser's job instead:
//!
//! - commands run straight away (there is one thread; the page runs the
//!   whole module in a Web Worker, so the window never freezes);
//! - events and web requests go out through two functions the page gives
//!   the module (`nr.emit` and `nr.http`).

use serde::Serialize;
use serde_json::Value;

/// Functions the page provides (app/web/worker.ts).
#[cfg(target_family = "wasm")]
mod host {
    #[link(wasm_import_module = "nr")]
    extern "C" {
        /// An event for the page: JSON `{event, payload}`.
        pub fn emit(ptr: *const u8, len: usize);
        /// A blocking web request: JSON in, and the reply is written with
        /// `nr_alloc` and returned as (ptr << 32 | len).
        pub fn http(ptr: *const u8, len: usize) -> u64;
    }
}

/// Sends an event to the page.
pub(crate) fn emit_event(event: &str, payload: Value) {
    let msg = serde_json::json!({ "event": event, "payload": payload }).to_string();
    #[cfg(target_family = "wasm")]
    unsafe {
        host::emit(msg.as_ptr(), msg.len());
    }
    #[cfg(not(target_family = "wasm"))]
    let _ = msg;
}

/// One web request through the page: `Ok(body)` for a 2xx reply.
pub(crate) fn http(method: &str, url: &str, body: Option<&Value>) -> Result<String, String> {
    let req = serde_json::json!({ "method": method, "url": url, "body": body }).to_string();
    #[cfg(target_family = "wasm")]
    {
        let packed = unsafe { host::http(req.as_ptr(), req.len()) };
        let (ptr, len) = ((packed >> 32) as usize, (packed & 0xffff_ffff) as usize);
        if ptr == 0 {
            return Err("no reply from the page".into());
        }
        // Written by the page into memory from `nr_alloc`.
        let bytes = unsafe { Vec::from_raw_parts(ptr as *mut u8, len, len) };
        let v: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if let Some(e) = v["error"].as_str() {
            return Err(e.to_string());
        }
        let status = v["status"].as_u64().unwrap_or(0);
        let text = v["body"].as_str().unwrap_or_default().to_string();
        if (200..300).contains(&status) {
            Ok(text)
        } else {
            Err(format!("{url}: status code {status}"))
        }
    }
    #[cfg(not(target_family = "wasm"))]
    {
        let _ = req;
        Err("no network in this build".into())
    }
}

pub mod tauri {
    use super::*;

    /// A command's state: the one `AppState`, borrowed.
    pub type State<'a, T> = &'a T;

    pub mod async_runtime {
        /// Runs `f` now and hands back its result as a ready future.
        pub fn spawn_blocking<F, R>(f: F) -> std::future::Ready<Result<R, JoinError>>
        where
            F: FnOnce() -> R,
        {
            std::future::ready(Ok(f()))
        }

        /// Never happens here: nothing runs on another thread.
        #[derive(Debug)]
        pub struct JoinError;

        impl std::fmt::Display for JoinError {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("task failed")
            }
        }
    }

    pub mod ipc {
        /// Bytes for the page (a decal image or a STEP file).
        pub struct Response(pub Vec<u8>);

        impl Response {
            pub fn new(bytes: Vec<u8>) -> Self {
                Self(bytes)
            }
        }
    }

    /// Where events go: the page.
    #[derive(Clone, Default)]
    pub struct AppHandle;

    pub trait Emitter {
        fn emit<S: Serialize>(&self, event: &str, payload: S) -> Result<(), String>;
    }

    impl Emitter for AppHandle {
        fn emit<S: Serialize>(&self, event: &str, payload: S) -> Result<(), String> {
            emit_event(
                event,
                serde_json::to_value(payload).map_err(|e| e.to_string())?,
            );
            Ok(())
        }
    }
}

pub mod ureq {
    //! The few calls `thrustcurve.rs` makes, over the page's `fetch`.
    use super::*;
    use std::time::Duration;

    #[derive(Debug)]
    pub struct Error(String);

    impl std::fmt::Display for Error {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(&self.0)
        }
    }

    pub struct AgentBuilder;

    impl AgentBuilder {
        pub fn new() -> Self {
            AgentBuilder
        }
        pub fn timeout_connect(self, _: Duration) -> Self {
            self
        }
        pub fn timeout(self, _: Duration) -> Self {
            self
        }
        pub fn user_agent(self, _: &str) -> Self {
            self
        }
        pub fn build(self) -> Agent {
            Agent
        }
    }

    #[derive(Clone)]
    pub struct Agent;

    impl Agent {
        pub fn get(&self, url: &str) -> Request {
            Request {
                method: "GET",
                url: url.to_string(),
                query: Vec::new(),
            }
        }
        pub fn post(&self, url: &str) -> Request {
            Request {
                method: "POST",
                url: url.to_string(),
                query: Vec::new(),
            }
        }
    }

    pub struct Request {
        method: &'static str,
        url: String,
        query: Vec<(String, String)>,
    }

    fn encode(s: &str) -> String {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect()
    }

    impl Request {
        pub fn query(mut self, k: &str, v: &str) -> Self {
            self.query.push((k.to_string(), v.to_string()));
            self
        }
        fn full_url(&self) -> String {
            if self.query.is_empty() {
                return self.url.clone();
            }
            let q: Vec<String> = self
                .query
                .iter()
                .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
                .collect();
            format!("{}?{}", self.url, q.join("&"))
        }
        pub fn call(self) -> Result<Response, Error> {
            http(self.method, &self.full_url(), None)
                .map(Response)
                .map_err(Error)
        }
        pub fn send_json(self, body: Value) -> Result<Response, Error> {
            http(self.method, &self.full_url(), Some(&body))
                .map(Response)
                .map_err(Error)
        }
    }

    pub struct Response(String);

    impl Response {
        pub fn into_json<T: serde::de::DeserializeOwned>(self) -> Result<T, std::io::Error> {
            serde_json::from_str(&self.0).map_err(std::io::Error::other)
        }
    }
}
