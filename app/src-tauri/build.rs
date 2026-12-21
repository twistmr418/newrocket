fn main() {
    // Only the desktop app is a Tauri app; the browser build skips this.
    #[cfg(feature = "desktop")]
    tauri_build::build()
}
