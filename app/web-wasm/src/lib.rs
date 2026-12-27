//! The browser build of RocketCooker: the same commands as the desktop app,
//! compiled for `wasm32-wasip1` and driven by `app/web/worker.ts`.
//! Build with `npm run build:wasm` in `app/`.

pub use nr_app::web::{nr_alloc, nr_free, nr_init, nr_invoke};
