/**
 * UI preview: runs the real newrocket front end in a browser, with this file
 * standing in for the desktop app's Rust backend. Every command answers from
 * sample data in ./fixtures (the "Dual parachute deployment" example, its
 * check and its flight), so the screens are real but the numbers are not a
 * fresh calculation. Loaded only by `npm run preview:ui`; never in the app.
 */
type Json = unknown;

const urls = import.meta.glob("./fixtures/*.json", { query: "?url", import: "default", eager: true }) as Record<string, string>;
const cache = new Map<string, Promise<Json>>();
const fx = (name: string): Promise<Json> => {
  const url = urls[`./fixtures/${name}`];
  if (!url) return Promise.reject(new Error(`preview: no sample data ${name}`));
  if (!cache.has(name)) cache.set(name, fetch(url).then((r) => r.json()));
  // A fresh copy each time, as the backend would send.
  return cache.get(name)!.then((v) => structuredClone(v));
};
const later = <T>(ms: number, v: T) => new Promise<T>((r) => setTimeout(() => r(v), ms));

/** Commands that change the design answer with the sample design as it is: edits don't stick in the preview. */
const WORKSPACE = new Set([
  "open_design", "save_design", "undo", "redo", "edit_part", "rename_part", "set_part_material", "move_part", "place_part",
  "remove_part", "reset_size", "scale_design", "clear_property", "set_fin_points", "set_fin_tabs", "set_override_children",
  "set_rating", "set_appearance", "add_decal", "apply_preset", "apply_values", "apply_nose_fit", "set_launch_site",
  "add_flight", "rename_flight", "remove_flight", "import_flight_csv", "add_motor_files",
]);
const NEW = new Set(["new_design", "add_part", "add_step_part", "set_motor"]);

async function invoke(cmd: string, args: Record<string, unknown> = {}): Promise<Json> {
  if (WORKSPACE.has(cmd)) return fx("workspace.json");
  if (NEW.has(cmd)) return fx("new.json");
  switch (cmd) {
    case "startup_file":
      return start === "welcome" ? null : "/preview/Dual parachute deployment.ork";
    case "library":
      return fx("library.json");
    case "run_check":
      return later(600, await fx("check.json"));
    case "flight":
      return fx("flight.json");
    case "disperse":
      return later(500, await fx("landings.json"));
    case "load_log":
      return fx("log.json");
    case "material_detail":
      return fx("material.json");
    case "material_schema":
      return fx("schema.json");
    case "save_material":
    case "delete_material":
    case "import_material":
      return fx("library.json");
    case "materials_dir":
      return "/preview/materials";
    case "plugins":
      return { dir: "/preview/plugins", files: [], python: "python3" };
    case "search_motors":
      return later(300, {
        motors: [
          { manufacturer: "AeroTech", designation: "I211W-M", common_name: "I211", diameter: 0.038, length: 0.298, total_impulse: 438, average_thrust: 211, burn_time: 2.1, delays: [6, 8, 10, 14], source: "ThrustCurve.org" },
          { manufacturer: "Cesaroni", designation: "395I216-14A", common_name: "I216", diameter: 0.038, length: 0.249, total_impulse: 395, average_thrust: 216, burn_time: 1.8, delays: [14], source: "ThrustCurve.org" },
        ],
        offline: null,
      });
    // Native file dialogs: the browser has none, so "cancel" them.
    case "plugin:dialog|open":
    case "plugin:dialog|save":
    case "plugin:dialog|message":
    case "plugin:dialog|ask":
    case "plugin:dialog|confirm":
      previewNote("Files can't be opened or saved in the preview: that needs the desktop app.");
      return null;
    default:
      console.info("[preview] no sample answer for", cmd, args);
      return null;
  }
}

// Where the preview opens: ?start=flight (default), check, model or welcome.
const start = new URLSearchParams(location.search).get("start") ?? "flight";

let noteTimer = 0;
function previewNote(text: string) {
  const t = document.getElementById("toast");
  if (!t) return;
  t.textContent = text;
  t.hidden = false;
  clearTimeout(noteTimer);
  noteTimer = window.setTimeout(() => (t.hidden = true), 5000);
}

(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
  transformCallback: () => 0,
  unregisterCallback: () => {},
  invoke,
  metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
};
(window as unknown as Record<string, unknown>).__NR_PREVIEW = true;

// Land straight in the flight replay: open the sample, run its check and
// switch to Flight.
async function landInFlight() {
  const until = async (ok: () => boolean, ms = 15000) => {
    const t0 = performance.now();
    while (!ok()) {
      if (performance.now() - t0 > ms) return false;
      await later(100, 0);
    }
    return true;
  };
  const run = () => document.getElementById("run") as HTMLButtonElement | null;
  if (!(await until(() => !!run() && !run()!.disabled))) return;
  run()!.click();
  const state = () => (window as unknown as { __state?: { check: unknown } }).__state;
  if (!(await until(() => !!state()?.check))) return;
  if (start === "flight") document.querySelector<HTMLButtonElement>("[data-mode=flight]")?.click();
}
if (start === "flight" || start === "check") addEventListener("load", () => void landInFlight());

// Say plainly that this is the preview, so nobody takes the sample check for a real one.
addEventListener("DOMContentLoaded", () => {
  const b = document.createElement("div");
  b.id = "previewBadge";
  b.setAttribute("role", "note");
  b.title = "UI preview in a browser. The design, check and flight are saved sample data, not a fresh calculation. Edits, opening and saving files need the desktop app.";
  b.innerHTML = "<strong>UI preview</strong><span>sample data</span>";
  Object.assign(b.style, {
    display: "inline-flex", gap: "6px", alignItems: "baseline", flexShrink: "0", whiteSpace: "nowrap",
    padding: "4px 10px", borderRadius: "999px", font: "500 12px/1.3 Archivo, system-ui, sans-serif",
    color: "#1b1b1b", background: "#ffe3d6", border: "1px solid #f2551d", cursor: "help",
  } as Partial<CSSStyleDeclaration>);
  // Narrow windows: keep the "UI preview" word, drop the rest (the tooltip still explains).
  const css = document.createElement("style");
  css.textContent = "@media (max-width: 1400px) { #previewBadge span { display: none; } }";
  document.head.append(css);
  // In the top bar, next to the logo, where it is always in view.
  const brand = document.querySelector(".bar .brand");
  if (brand) brand.after(b);
  else document.body.append(b);
  document.title = "newrocket · UI preview";
});
