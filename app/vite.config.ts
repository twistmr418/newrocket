import { defineConfig } from "vite";

// Tauri serves the dev page on a fixed port and expects build output in dist/.
export default defineConfig({
  clearScreen: false,
  server: { port: 5173, strictPort: true },
  // A desktop app loads its bundle from disk, so one 650 kB chunk (mostly
  // three.js) is fine.
  build: { target: "es2022", outDir: "dist", chunkSizeWarningLimit: 1200 },
});
