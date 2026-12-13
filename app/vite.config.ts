import { defineConfig } from "vite";

// Tauri serves the dev page on a fixed port and expects build output in dist/.
export default defineConfig({
  clearScreen: false,
  server: { port: 5173, strictPort: true },
  build: { target: "es2022", outDir: "dist" },
});
