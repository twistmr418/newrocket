import { defineConfig, type Plugin } from "vite";

/**
 * `npm run preview:ui`: the same front end in a browser, with preview/mock.ts
 * standing in for the Rust backend (sample design, check and flight). The mock
 * is only added in this mode, and only to the dev server, never to a build.
 */
function uiPreview(): Plugin {
  return {
    name: "newrocket-ui-preview",
    apply: "serve",
    transformIndexHtml: {
      order: "pre",
      handler: (html) => {
        const main = '<script type="module" src="/src/main.ts"></script>';
        if (!html.includes(main)) throw new Error("ui-preview: index.html no longer loads /src/main.ts");
        // The mock goes first, so the backend is in place before the app starts.
        return html.replace(main, `<script type="module" src="/preview/mock.ts"></script>\n  ${main}`);
      },
    },
  };
}

// Tauri serves the dev page on a fixed port and expects build output in dist/.
export default defineConfig(({ mode }) => ({
  clearScreen: false,
  server: mode === "ui-preview" ? { port: 5174, open: "/" } : { port: 5173, strictPort: true },
  plugins: mode === "ui-preview" ? [uiPreview()] : [],
  // A desktop app loads its bundle from disk, so one 650 kB chunk (mostly
  // three.js) is fine.
  build: { target: "es2022", outDir: "dist", chunkSizeWarningLimit: 1200 },
}));
