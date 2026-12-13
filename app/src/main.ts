import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";

interface PartInfo {
  index: number;
  name: string;
  kind: string;
  depth: number;
  stage: number;
  material: string | null;
  library_id: string | null;
}

interface SimulationInfo {
  index: number;
  name: string;
  max_mach: number | null;
  apogee: number | null;
  has_data: boolean;
}

interface DesignInfo {
  path: string;
  name: string;
  designer: string | null;
  length: number;
  max_diameter: number;
  parts: PartInfo[];
  simulations: SimulationInfo[];
  warnings: string[];
}

interface MaterialInfo {
  id: string;
  name: string;
  category: string;
  description: string | null;
}

interface CheckReply {
  viewer: string;
  report: { status: string; design: string; simulation: string; max_mach: number };
  notes: string[];
}

/** Mirrors nr_core::check::CheckOptions (missing fields take their defaults). */
interface CheckOptions {
  sim: number | null;
  fea: boolean;
  conduction: boolean;
  fs: number;
  assign: [string, string][];
}

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const openBtn = $<HTMLButtonElement>("open");
const runBtn = $<HTMLButtonElement>("run");
const simSel = $<HTMLSelectElement>("sim");
const fea = $<HTMLInputElement>("fea");
const conduction = $<HTMLInputElement>("conduction");
const fs = $<HTMLInputElement>("fs");
const fileLabel = $<HTMLSpanElement>("file");
const partsPane = $<HTMLElement>("parts");
const viewer = $<HTMLIFrameElement>("viewer");
const empty = $<HTMLDivElement>("empty");
const status = $<HTMLElement>("status");

let design: DesignInfo | null = null;
let library: MaterialInfo[] = [];
/** Part name → library id chosen by the user. */
const assigned = new Map<string, string>();

function say(text: string, kind: "info" | "busy" | "error" = "info") {
  status.textContent = text;
  status.className = kind === "info" ? "" : kind;
}

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

function renderSimulations(d: DesignInfo) {
  simSel.innerHTML = "";
  const auto = document.createElement("option");
  auto.value = "";
  auto.textContent = "Fastest stored flight";
  simSel.append(auto);
  for (const s of d.simulations) {
    const o = document.createElement("option");
    o.value = String(s.index);
    const facts = [
      s.max_mach != null ? `Mach ${s.max_mach.toFixed(2)}` : null,
      s.apogee != null ? `${Math.round(s.apogee)} m` : null,
      s.has_data ? null : "we fly it",
    ].filter(Boolean);
    o.textContent = `${s.name}${facts.length ? ` (${facts.join(", ")})` : ""}`;
    simSel.append(o);
  }
  simSel.disabled = false;
}

function materialSelect(p: PartInfo): HTMLSelectElement {
  const sel = document.createElement("select");
  sel.setAttribute("aria-label", `Material for ${p.name}`);
  const keep = document.createElement("option");
  keep.value = "";
  keep.textContent = p.library_id
    ? `From design: ${p.material ?? "?"} → ${p.library_id}`
    : `From design: ${p.material ?? "none"} (not in library)`;
  sel.append(keep);
  const groups = new Map<string, HTMLOptGroupElement>();
  for (const m of library) {
    let g = groups.get(m.category);
    if (!g) {
      g = document.createElement("optgroup");
      g.label = m.category;
      groups.set(m.category, g);
      sel.append(g);
    }
    const o = document.createElement("option");
    o.value = m.id;
    o.textContent = m.name;
    if (m.description) o.title = m.description;
    g.append(o);
  }
  sel.value = assigned.get(p.name) ?? "";
  sel.addEventListener("change", () => {
    // Parts with the same name share an assignment, as in `nr check --assign`.
    if (sel.value) assigned.set(p.name, sel.value);
    else assigned.delete(p.name);
    for (const other of partsPane.querySelectorAll<HTMLSelectElement>("select[data-part]")) {
      if (other !== sel && other.dataset.part === p.name) other.value = sel.value;
    }
  });
  sel.dataset.part = p.name;
  return sel;
}

/** Parts that carry a material worth checking (not motors, mass items…). */
const CHECKED = /nose|tube|transition|fin|bulkhead|ring|coupler|parachute|streamer|shockcord|railbutton|launchlug/i;

function renderParts(d: DesignInfo) {
  partsPane.innerHTML = `<h2>Parts and materials</h2>
    <p class="sub">${esc(d.name)}${d.designer ? ` by ${esc(d.designer)}` : ""}: ${(d.length * 1000).toFixed(0)} mm long, ⌀${(d.max_diameter * 1000).toFixed(1)} mm.
    Pick a library material for a part to check it with that material.</p>`;
  for (const p of d.parts) {
    const row = document.createElement("div");
    row.className = "part";
    row.style.paddingLeft = `${p.depth * 12}px`;
    row.innerHTML = `<div class="name">${esc(p.name)}</div><div class="kind">${esc(p.kind)}</div>`;
    if (CHECKED.test(p.kind)) row.append(materialSelect(p));
    partsPane.append(row);
  }
}

async function openDesign() {
  const path = await open({
    multiple: false,
    directory: false,
    filters: [{ name: "OpenRocket design", extensions: ["ork"] }],
  });
  if (typeof path === "string") await loadDesign(path);
}

async function loadDesign(path: string) {
  say(`Opening ${path}`, "busy");
  try {
    design = await invoke<DesignInfo>("open_design", { path });
    assigned.clear();
    fileLabel.textContent = path.split(/[\\/]/).pop() ?? path;
    fileLabel.title = path;
    renderSimulations(design);
    renderParts(design);
    runBtn.disabled = false;
    say(
      design.warnings.length
        ? `Opened with ${design.warnings.length} warning(s): ${design.warnings[0]}`
        : `Opened ${design.name}: ${design.parts.length} parts, ${design.simulations.length} flights.`,
    );
  } catch (e) {
    say(String(e), "error");
  }
}

async function runCheck() {
  if (!design) return;
  const options: CheckOptions = {
    sim: simSel.value === "" ? null : Number(simSel.value),
    fea: fea.checked,
    conduction: conduction.checked,
    fs: Number(fs.value) || 1.5,
    assign: [...assigned.entries()],
  };
  runBtn.disabled = true;
  openBtn.disabled = true;
  const slow = options.fea || options.conduction ? " (FE models and conduction take up to a minute)" : "";
  say(`Checking ${design.name}${slow}`, "busy");
  const started = performance.now();
  try {
    const r = await invoke<CheckReply>("run_check", { path: design.path, options });
    viewer.srcdoc = r.viewer;
    viewer.hidden = false;
    empty.hidden = true;
    const secs = ((performance.now() - started) / 1000).toFixed(1);
    say(`${r.report.simulation}: overall ${r.report.status.toUpperCase()} (checked in ${secs} s). Engineering estimate, not a certification.`);
  } catch (e) {
    say(String(e), "error");
  } finally {
    runBtn.disabled = false;
    openBtn.disabled = false;
  }
}

openBtn.addEventListener("click", openDesign);
runBtn.addEventListener("click", runCheck);

async function start() {
  try {
    library = await invoke<MaterialInfo[]>("library");
    say(`Ready. ${library.length} library materials loaded.`);
  } catch (e) {
    say(`Materials library: ${e}`, "error");
    return;
  }
  const path = await invoke<string | null>("startup_file");
  if (path) await loadDesign(path);
}

start();
