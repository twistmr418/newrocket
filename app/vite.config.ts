import { defineConfig, type Plugin } from "vite";

/**
 * `npm run preview:ui`: the same front end in a browser, with preview/backend.ts
 * standing in for Tauri: it runs the Rust backend, compiled to WebAssembly, in
 * a Web Worker. It is only added in this mode, and only to the dev server,
 * never to a build.
 */
function uiPreview(): Plugin {
  return {
    name: "rocketcooker-ui-preview",
    apply: "serve",
    transformIndexHtml: {
      order: "pre",
      handler: (html) => {
        const main = '<script type="module" src="/src/main.ts"></script>';
        if (!html.includes(main)) throw new Error("ui-preview: index.html no longer loads /src/main.ts");
        // The bridge goes first, so the backend is in place before the app starts.
        return html.replace(main, `<script type="module" src="/preview/backend.ts"></script>\n  ${main}`);
      },
    },
  };
}

/**
 * ThrustCurve.org may not allow requests from other sites' pages, so the
 * preview's server passes motor searches on. It forwards only to that site's
 * motor API. (NR_THRUSTCURVE: a stand-in for tests.)
 */
const thrustcurve = {
  "/thrustcurve/": {
    target: (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env.NR_THRUSTCURVE ?? "https://www.thrustcurve.org",
    changeOrigin: true,
    rewrite: (path: string) => path.replace(/^\/thrustcurve\//, "/api/v1/"),
  },
};

// Tauri serves the dev page on a fixed port and expects build output in dist/.
export default defineConfig(({ mode }) => ({
  clearScreen: false,
  // The preview also serves the sample design and the materials library from
  // the repository, one level up.
  server: mode === "ui-preview" ? { port: 5174, open: "/", fs: { allow: [".."] }, proxy: thrustcurve } : { port: 5173, strictPort: true },
  worker: { format: "es" },
  plugins: mode === "ui-preview" ? [uiPreview()] : [],
  // A desktop app loads its bundle from disk, so one 650 kB chunk (mostly
  // three.js) is fine.
  build: { target: "es2022", outDir: "dist", chunkSizeWarningLimit: 1200 },
}));
