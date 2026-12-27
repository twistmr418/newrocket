/**
 * Browser preview: runs the real RocketCooker front end in a browser, with the
 * real backend too. The desktop app's Rust commands are compiled to
 * WebAssembly (web/nr_web.wasm, crate web-wasm) and run in a Web Worker
 * (web/worker.ts), so checks, flights and landings are fresh calculations.
 * This file stands in for Tauri's bridge: it passes each command to the
 * worker, and does in the browser what the desktop does natively (file
 * pickers, saving files, events). Loaded only by `npm run preview:ui`.
 *
 * What still needs the desktop app: finite-element models (CalculiX),
 * Python plugins, and reading OpenRocket's motors.db.
 */
type Json = unknown;
type Filter = { name: string; extensions: string[] };

const worker = new Worker(new URL("../web/worker.ts", import.meta.url), { type: "module" });
let nextId = 1;
const pending = new Map<number, { ok: (v: Json) => void; fail: (e: unknown) => void }>();
const listeners = new Map<number, { event: string; cb: (e: unknown) => void }>();
const callbacks = new Map<number, (e: unknown) => void>();
let ready: (v: boolean) => void;
const started = new Promise<boolean>((r) => (ready = r));

worker.onmessage = (e: MessageEvent) => {
  const m = e.data;
  if (m.ready) return ready(true);
  if (m.failed) {
    console.error("[preview] engine failed to start:", m.failed);
    note(`The physics engine didn't start: ${m.failed}. Reload the page to try again.`, 0);
    return ready(false);
  }
  if (m.crashed) return note("The physics engine hit an internal error and restarted. Open your design again.", 10000);
  if (m.download) return download(m.download.split("/").pop(), m.data);
  if (m.event) {
    for (const [id, l] of listeners) if (l.event === m.event) l.cb({ event: m.event, id, payload: m.payload });
    return;
  }
  const p = pending.get(m.id);
  if (!p) return;
  pending.delete(m.id);
  if ("err" in m) p.fail(m.err);
  else p.ok(m.ok);
};

function run(cmd: string, args: Record<string, unknown>): Promise<Json> {
  return started.then(
    (ok) =>
      new Promise((resolve, fail) => {
        if (!ok) return fail("The physics engine isn't running in this tab. Reload the page.");
        const id = nextId++;
        pending.set(id, { ok: resolve, fail });
        worker.postMessage({ id, cmd, args });
      }),
  );
}

// ---------- files: the browser's file picker in, downloads out ----------

/** The file picker; puts each picked file at /files/<name> for the backend. */
function pickFiles(filters: Filter[] = [], multiple = false): Promise<string[]> {
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.multiple = multiple;
    const ext = filters.flatMap((f) => f.extensions).filter((x) => x !== "*");
    if (ext.length) input.accept = [...new Set(ext.map((x) => `.${x.toLowerCase()}`))].join(",");
    input.addEventListener("cancel", () => resolve([]));
    input.addEventListener("change", async () => {
      const paths: string[] = [];
      for (const f of Array.from(input.files ?? [])) {
        const path = `/files/${f.name}`;
        worker.postMessage({ put: path, data: await f.arrayBuffer() });
        paths.push(path);
      }
      resolve(paths);
    });
    input.click();
  });
}

/** Pieces of a film on its way to a download. */
let media: Uint8Array[] = [];

/** Saves a file the app wrote to the browser's Downloads folder. */
function download(name: string, data: Uint8Array) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([data as BlobPart]));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 10000);
  note(`Saved ${name} to your Downloads folder.`, 5000);
}

// ---------- Tauri's bridge ----------

async function invoke(cmd: string, args: Record<string, unknown> = {}): Promise<Json> {
  const o = (args.options ?? {}) as { multiple?: boolean; filters?: Filter[]; defaultPath?: string };
  switch (cmd) {
    case "startup_file":
      return start === "welcome" ? null : "/samples/Dual parachute deployment.ork";
    case "plugin:dialog|open": {
      const paths = await pickFiles(o.filters, o.multiple);
      if (!paths.length) return null;
      return o.multiple ? paths : paths[0];
    }
    case "plugin:dialog|save": {
      // Files the app saves land in /out; the worker hands each one back to
      // be downloaded under this name.
      const name = (o.defaultPath ?? "RocketCooker file").split(/[\\/]/).pop();
      return `/out/${name}`;
    }
    case "save_media": {
      // Pictures and films never need the engine: join the pieces and download.
      const m = args as { path: string; data: string; more: boolean; last: boolean };
      if (!m.more) media = [];
      media.push(Uint8Array.from(atob(m.data), (c) => c.charCodeAt(0)));
      if (m.last) download(m.path.split("/").pop()!, new Uint8Array(await new Blob(media as BlobPart[]).arrayBuffer()));
      return null;
    }
    case "plugin:dialog|message":
      note(String(args.message ?? ""), 8000);
      return null;
    case "plugin:dialog|ask":
    case "plugin:dialog|confirm":
      return window.confirm(String(args.message ?? ""));
    case "plugin:event|listen": {
      const cb = callbacks.get(args.handler as number);
      if (cb) listeners.set(args.handler as number, { event: String(args.event), cb });
      return args.handler;
    }
    case "plugin:event|unlisten":
      listeners.delete(args.eventId as number);
      return null;
    case "plugins":
      // No plugins in the browser; the settings panel says why.
      return null;
    case "materials_dir":
      return "/user/materials";
    default:
      return run(cmd, args);
  }
}

let nextCallback = 1;
(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
  transformCallback: (cb: (e: unknown) => void) => {
    const id = nextCallback++;
    callbacks.set(id, cb);
    return id;
  },
  unregisterCallback: (id: number) => callbacks.delete(id),
  invoke,
  metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
};
(window as unknown as Record<string, unknown>).__TAURI_EVENT_PLUGIN_INTERNALS__ = {
  unregisterListener: (_event: string, id: number) => listeners.delete(id),
};
(window as unknown as Record<string, unknown>).__NR_PREVIEW = true;

// Where the preview opens: ?start=flight (default), check, model or welcome.
const start = new URLSearchParams(location.search).get("start") ?? "flight";

let noteTimer = 0;
function note(text: string, ms: number) {
  const t = document.getElementById("toast");
  if (!t) return;
  t.textContent = text;
  t.hidden = false;
  clearTimeout(noteTimer);
  if (ms) noteTimer = window.setTimeout(() => (t.hidden = true), ms);
}

// Land straight in the flight replay: open the sample, run its check and
// switch to Flight.
const later = (ms: number) => new Promise((r) => setTimeout(r, ms));
async function landInFlight() {
  const until = async (ok: () => boolean, ms = 60000) => {
    const t0 = performance.now();
    while (!ok()) {
      if (performance.now() - t0 > ms) return false;
      await later(100);
    }
    return true;
  };
  const runBtn = () => document.getElementById("run") as HTMLButtonElement | null;
  if (!(await until(() => !!runBtn() && !runBtn()!.disabled))) return;
  runBtn()!.click();
  const state = () => (window as unknown as { __state?: { check: unknown } }).__state;
  if (!(await until(() => !!state()?.check))) return;
  if (start === "flight") document.querySelector<HTMLButtonElement>("[data-mode=flight]")?.click();
}
if (start === "flight" || start === "check") addEventListener("load", () => void landInFlight());

// Say plainly that this is the browser preview.
addEventListener("DOMContentLoaded", () => {
  const b = document.createElement("div");
  b.id = "previewBadge";
  b.setAttribute("role", "note");
  b.title =
    "Browser preview. The checks, flights and landings are real calculations, by the same code as the desktop app. " +
    "Finite-element models and Python plugins need the desktop app. Opened files stay in this tab; saved files go to your Downloads folder.";
  b.innerHTML = "<strong>Browser preview</strong><span>live physics</span>";
  Object.assign(b.style, {
    display: "inline-flex", gap: "6px", alignItems: "baseline", flexShrink: "0", whiteSpace: "nowrap",
    padding: "4px 10px", borderRadius: "999px", font: "500 12px/1.3 'Mona Sans Variable', system-ui, sans-serif",
    color: "#1b1b1b", background: "#ffe3d6", border: "1px solid #f2551d", cursor: "help",
  } as Partial<CSSStyleDeclaration>);
  // Narrow windows: keep the first words, drop the rest (the tooltip still explains).
  const css = document.createElement("style");
  css.textContent = "@media (max-width: 1400px) { #previewBadge span { display: none; } }";
  document.head.append(css);
  const brand = document.querySelector(".bar .brand");
  if (brand) brand.after(b);
  else document.body.append(b);
  document.title = "RocketCooker · browser preview";
  // Settings that need programs only the desktop app can run.
  for (const [id, why] of [
    ["fea", "Finite-element models run the CalculiX program: they need the desktop app."],
    ["usePlugins", "Plugins run Python on your computer: they need the desktop app."],
  ]) {
    const box = document.getElementById(id) as HTMLInputElement | null;
    if (!box) continue;
    box.checked = false;
    box.disabled = true;
    const label = box.closest("label");
    if (label) {
      label.title = why;
      label.style.opacity = "0.5";
      const small = label.querySelector("small");
      if (small) small.textContent = why;
    }
  }
});
