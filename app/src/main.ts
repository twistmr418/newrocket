import "@fontsource-variable/mona-sans/wdth.css";
import "./style.css";
import * as THREE from "three";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { Stage, BODY_COLOURS, type CamMode } from "./stage";
import { adoptFields } from "./fields";
import { Results, type MapKind } from "./results";
import { ViewBar } from "./viewbar";
import { PartNames } from "./labels";
import { partIcon } from "./icons";
import { canFilm, film, highlights, type FilmPlan } from "./film";
import { drawWords, filmFont, filmUnit } from "./filmhud";
import { TIERS, type QualityChoice } from "./gfx/quality";
import { Timeline } from "./timeline";
import { Replay, windProfile, type Telemetry } from "./flight";
import { STATUS } from "./ramps";
import { FlightPlots, type PlotSpan } from "./plots";
import { MaterialsSheet } from "./materials";
import type { FlightLog } from "./types";
import { guideFor } from "./guide";
import type { Frame } from "./gfx/shots";
import { dayOfYear, editLaunchSite, loadClock, saveClock, sunAngles } from "./launch";
import { manageFlights } from "./flights";
import { openFlightData, type DataBranch } from "./explore";
import { editFinShape } from "./finedit";
import { CATALOGUE_KINDS, openCatalogue, type CatalogueReply } from "./catalogue";
import { openOptimizer } from "./optimize";
import { paintSection, wirePaint } from "./paint";
import type { DecalLoader } from "./rocket";
import { renderAnalysis, type Analysis } from "./analysis";
import { dist, len, massText, pressure, setUnitSystem, smallMass, speed, temp, unitSystem, type UnitSystem } from "./units";
import { openDrawing } from "./drawing";
import { AXES, longestAxis, measure, radiusProfile, readStep, type Axis, type CadPart, type RawMesh } from "./step";
import type { CheckReply, Flight, Landings, MaterialInfo, MotorChoice, MotorSearch, MotorSet, PartInfo, SceneData, ScenePart, Status, Workspace } from "./types";

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const esc = (s: string) => s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

type Mode = "model" | "xray" | "flight" | "landings";

const state = {
  ws: null as Workspace | null,
  library: [] as MaterialInfo[],
  selected: null as number | null,
  check: null as CheckReply | null,
  /** The design changed after the check ran. */
  stale: false,
  mode: "model" as Mode,
  flight: null as Flight | null,
  replay: null as Replay | null,
  plots: null as FlightPlots | null,
  log: null as FlightLog | null,
  playing: false,
  clock: 0,
  /** What the rocket is coloured by, once checked. */
  map: "look" as MapKind,
  /** The moment the director camera slows down and stops at, if any. */
  pauseAt: null as Moment | null,
  /** Stopped at that moment (the user looks around, then resumes). */
  held: false,
  /** Wall time (ms) of lift-off in the replay, for the director's move. */
  liftWall: 0,
  /** Speed the director is fast-forwarding the descent at, or 0. */
  fastForward: 0,
  rate: 3,
  /** Seconds into the film while the cinematic camera shows one of its shots, else null. */
  film: null as number | null,
  /** What the rocket was coloured by before the film took over the colours; null once the user picks for themselves. */
  filmMap: null as MapKind | null,
  lastFrame: 0,
};

const stage = new Stage($("stage"));
const timeline = new Timeline($("track"));
// For scripts/preview.cjs, which inspects the scene in UI checks.
(window as unknown as { __stage: Stage }).__stage = stage;
// For the end-to-end tests.
(window as unknown as { __state: unknown }).__state = state;
(window as unknown as { __seek: unknown }).__seek = (t: number) => seek(t);
(window as unknown as { __film: unknown }).__film = (s: number) => seek(state.replay!.reel.at(s).time, s);
(window as unknown as { __words: unknown }).__words = (ctx: CanvasRenderingContext2D, w: number, h: number) => { filmPaced = true; filmReadings(ctx, w, h); };
(window as unknown as { __shoot: unknown }).__shoot = (plan: FilmPlan, cam: CamMode, paced = false) => shoot(plan, cam, paced);

// The paint's lettering is drawn with these, so have them here before the first flight.
for (const f of [filmFont(100), filmFont(100, 500), filmFont(100, 400, true)]) void document.fonts.load(f);

// ---------- helpers ----------

let toastTimer = 0;
function toast(text: string, kind: "info" | "error" = "info", ms = 4200) {
  const t = $("toast");
  t.textContent = text;
  t.className = `toast ${kind === "error" ? "error" : ""}`;
  t.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => (t.hidden = true), ms);
}

// Surface unexpected errors instead of failing silently.
window.addEventListener("error", (e) => toast(`Something went wrong: ${e.message}`, "error", 12000));
window.addEventListener("unhandledrejection", (e) => toast(`Something went wrong: ${String(e.reason)}`, "error", 12000));

const fmt = {
  /** A part size in the shown unit, number only. */
  mm: (m: number) => len.num(m),
  /** A part size with its unit, as text and as a readout. */
  len: (m: number) => `${len.num(m)} ${len.unit()}`,
  lenH: (m: number) => `${len.num(m)}<small>${len.unit()}</small>`,
  kg: (k: number) => massText(k),
  c: (k: number) => `${temp.num(k)} ${temp.unit()}`,
  cH: (k: number) => `${temp.num(k)}<small>${temp.unit()}</small>`,
  m: (m: number) => `${dist.num(m)} ${dist.unit()}`,
  mH: (m: number) => `${dist.num(m)}<small>${dist.unit()}</small>`,
  ms: (v: number, d = 1) => `${speed.num(v, d)} ${speed.unit()}`,
};

const STATUS_LABEL: Record<string, string> = { pass: "Pass", marginal: "Marginal", fail: "Fail", no_data: "No data" };

/** OpenRocket property names in the words a builder uses. */
const PROPS: Record<string, { label: string; unit: "mm" | "" | "count" | "g" | "m" }> = {
  length: { label: "Length", unit: "mm" },
  thickness: { label: "Wall thickness", unit: "mm" },
  radius: { label: "Outer radius", unit: "mm" },
  outerradius: { label: "Outer radius", unit: "mm" },
  innerradius: { label: "Inner radius", unit: "mm" },
  foreradius: { label: "Fore radius", unit: "mm" },
  aftradius: { label: "Aft radius", unit: "mm" },
  rootchord: { label: "Root chord", unit: "mm" },
  tipchord: { label: "Tip chord", unit: "mm" },
  height: { label: "Span", unit: "mm" },
  sweeplength: { label: "Sweep", unit: "mm" },
  fincount: { label: "Number of fins", unit: "count" },
  diameter: { label: "Diameter", unit: "mm" },
  cd: { label: "Drag coefficient", unit: "" },
  mass: { label: "Mass", unit: "g" },
  packedlength: { label: "Packed length", unit: "mm" },
  cordlength: { label: "Cord length", unit: "m" },
  tabheight: { label: "Tab height", unit: "mm" },
  tablength: { label: "Tab length", unit: "mm" },
  aftshoulderlength: { label: "Shoulder length", unit: "mm" },
  aftshoulderradius: { label: "Shoulder radius", unit: "mm" },
  aftshoulderthickness: { label: "Shoulder wall", unit: "mm" },
  foreshoulderlength: { label: "Fore shoulder length", unit: "mm" },
  foreshoulderradius: { label: "Fore shoulder radius", unit: "mm" },
  foreshoulderthickness: { label: "Fore shoulder wall", unit: "mm" },
};

/** Nose and transition profiles, with what their shape parameter does. */
const SHAPES: Record<string, { label: string; param?: [number, number, string] }> = {
  conical: { label: "Conical" },
  ogive: { label: "Ogive", param: [0, 1, "1 is a tangent ogive; smaller values blend towards a cone."] },
  ellipsoid: { label: "Ellipsoid" },
  power: { label: "Power series", param: [0, 1, "0.5 is a ½-power nose; 1 is a cone."] },
  parabolic: { label: "Parabolic series", param: [0, 1, "1 is a full parabola; 0 is a cone."] },
  haack: { label: "Haack series", param: [0, 1 / 3, "0 is Von Kármán (least drag for its length and base); 0.333 is LV-Haack."] },
};

const KIND: Record<string, string> = {
  nosecone: "Nose cone", bodytube: "Body tube", transition: "Transition", innertube: "Inner tube",
  tubecoupler: "Coupler", centeringring: "Centering ring", bulkhead: "Bulkhead", engineblock: "Engine block",
  trapezoidfinset: "Fins", ellipticalfinset: "Fins", freeformfinset: "Fins", tubefinset: "Tube fins",
  launchlug: "Launch lug", railbutton: "Rail button", parachute: "Parachute", streamer: "Streamer",
  shockcord: "Shock cord", masscomponent: "Mass", stage: "Stage", podset: "Pods", parallelstage: "Booster",
};

const EXTERNAL = new Set(["nosecone", "bodytube", "transition", "trapezoidfinset", "ellipticalfinset", "freeformfinset", "tubefinset", "launchlug", "railbutton"]);
const MATERIAL_KINDS = new Set(["nosecone", "bodytube", "transition", "trapezoidfinset", "ellipticalfinset", "freeformfinset", "tubecoupler", "innertube", "centeringring", "bulkhead", "engineblock", "tubefinset", "launchlug"]);

// ---------- design loading and editing ----------

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T | null> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    toast(String(e), "error", 7000);
    return null;
  }
}

function setWorkspace(ws: Workspace, fresh: boolean) {
  const first = state.ws == null;
  // Keep the same part selected through edits that renumber parts.
  const selId = state.selected != null ? state.ws?.parts[state.selected]?.id : undefined;
  state.ws = ws;
  applySky(ws.path);
  if (!fresh && selId != null) {
    const i = ws.parts.findIndex((q) => q.id === selId);
    state.selected = i >= 0 ? i : null;
  }
  stage.invalidate(1200);
  if (fresh) {
    state.check = null;
    state.stale = false;
    state.selected = null;
    state.flight = null;
    $("verdict").hidden = true;
    setMap("look");
  } else {
    // An edit changes the flight: fly it again when asked.
    state.flight = null;
  }
  if (state.replay) {
    state.replay.reset();
    state.replay = null;
    stage.stopFollow();
    state.playing = false;
  }
  placeRocket(ws, fresh || first);
  $("welcome").hidden = true;
  for (const id of ["tree", "inspector", "dock", "file", "edgeLeft", "edgeRight", "viewbar"]) $(id).hidden = false;
  $("fileName").textContent = ws.file_name;
  $("fileName").title = ws.path;
  $("dirty").hidden = !ws.dirty;
  for (const id of ["save", "saveAs", "run", "sheetBtn", "stepBtn", "tplBtn", "drawBtn"]) $<HTMLButtonElement>(id).disabled = false;
  $<HTMLButtonElement>("rktBtn").disabled = !ws.editable;
  $<HTMLButtonElement>("save").disabled = !ws.editable;
  $<HTMLButtonElement>("launchBtn").disabled = !ws.editable;
  $("launchBtn").title = launchTitle(ws);
  $<HTMLButtonElement>("undo").disabled = !ws.can_undo;
  $<HTMLButtonElement>("redo").disabled = !ws.can_redo;
  renderFlights(ws, fresh);
  renderTree();
  renderInspector();
  stage.rocket?.select(state.selected);
  applyMode(fresh || state.mode === "flight" ? "model" : state.mode);
  loadCad(ws);
}

/** A part name as shown: without a trailing "[library-id]" tag, which
 * only tells the check which rated library entry the part is. */
const shown = (name: string) => name.replace(/\s*\[[a-z0-9._-]+\]\s*$/i, "");

/** A warning that a motor has no thrust curve (not the note saying where one came from). */
const missingCurve = (w: string) => /no thrust curve|without thrust curves/i.test(w);

async function openPath(path: string) {
  const ws = await call<Workspace>("open_design", { path });
  if (ws) {
    setWorkspace(ws, true);
    const motor = ws.warnings.find((w) => missingCurve(w));
    if (motor) toast(`${motor}. Add the motor's .eng or .rse file under Settings, Add motor thrust curves, to fly it here.`, "error", 12000);
    else if (ws.warnings.length) toast(`Opened with a warning: ${ws.warnings[0]}`);
  }
}

async function addMotors() {
  const picked = await open({ multiple: true, directory: false, filters: [{ name: "Thrust curve", extensions: ["eng", "rse", "db"] }] });
  const paths = Array.isArray(picked) ? picked : typeof picked === "string" ? [picked] : [];
  if (!paths.length) return;
  const ws = await call<Workspace>("add_motor_files", { paths });
  if (!ws) return;
  if (state.check) state.stale = true;
  setWorkspace(ws, false);
  const still = ws.warnings.find((w) => missingCurve(w));
  toast(still ? `Added. Still missing: ${still}` : `Added ${paths.length} thrust curve${paths.length === 1 ? "" : "s"}.`, still ? "error" : "info");
}
$("addMotors").addEventListener("click", addMotors);

/** A flight exported as CSV becomes one more flight to check along. */
async function importFlightCsv() {
  if (!state.ws) return;
  const path = await open({ multiple: false, directory: false, filters: [{ name: "Flight data (CSV)", extensions: ["csv", "txt"] }] });
  if (typeof path !== "string") return;
  const ws = await call<Workspace>("import_flight_csv", { path });
  if (!ws) return;
  setWorkspace(ws, false);
  const added = ws.simulations[ws.simulations.length - 1];
  const sel = $<HTMLSelectElement>("sim");
  sel.value = String(added.index);
  sel.dispatchEvent(new Event("change"));
  if (state.check) state.stale = true;
  toast(`${added.name} added. Run the check to follow this flight.`);
}

async function openDialog() {
  const path = await open({
    multiple: false,
    directory: false,
    filters: [
      { name: "Rocket design", extensions: ["ork", "toml", "rkt"] },
      { name: "OpenRocket design", extensions: ["ork"] },
      { name: "RockSim design", extensions: ["rkt"] },
      { name: "RocketCooker design", extensions: ["toml"] },
    ],
  });
  if (typeof path === "string") await openPath(path);
}

async function applyEdit(cmd: string, args: Record<string, unknown>) {
  if (!state.ws) return;
  const ws = await call<Workspace>(cmd, args);
  if (!ws) return;
  if (state.check) state.stale = true;
  setWorkspace(ws, false);
}

async function saveDesign(as: boolean) {
  if (!state.ws) return;
  let path: string | null = null;
  // A RockSim file is saved as a .ork the first time, so nothing RocketCooker
  // or OpenRocket adds is lost; Export writes RockSim copies.
  const fromRocksim = /\.rkt$/i.test(state.ws.path);
  if (as || state.ws.untitled || fromRocksim) {
    const base = state.ws.untitled ? state.ws.name : state.ws.path.replace(/(\.nr)?\.(ork|toml|rkt)$/i, "");
    const filters = [
      { name: "OpenRocket design", extensions: ["ork"] },
      { name: "RocketCooker design (text, for version control)", extensions: ["toml"] },
    ];
    path = await save({ defaultPath: state.ws.editable ? `${base}.ork` : `${base}.nr.toml`, filters: state.ws.editable ? filters : [filters[1]] });
    if (!path) return;
    if (/\.toml$/i.test(path) && !/\.nr\.toml$/i.test(path)) path = path.replace(/\.toml$/i, ".nr.toml");
  }
  const ws = await call<Workspace>("save_design", { path });
  if (ws) {
    const text = path && /\.toml$/i.test(path);
    state.ws = ws;
    $("dirty").hidden = !ws.dirty;
    $("fileName").textContent = ws.file_name;
    toast(text ? `Wrote ${path!.split(/[\\/]/).pop()}: the design as text, one block per part. Flights are flown again when it is checked.` : `Saved ${ws.file_name}. It opens in OpenRocket as before.`);
  }
}

// ---------- check ----------

async function runCheck() {
  if (!state.ws) return;
  const run = $<HTMLButtonElement>("run");
  if (run.disabled) return;
  run.classList.add("busy");
  run.disabled = true;
  const sim = $<HTMLSelectElement>("sim").value;
  const options = {
    sim: sim === "" ? null : Number(sim),
    fea: $<HTMLInputElement>("fea").checked,
    conduction: $<HTMLInputElement>("conduction").checked,
    fs: Number($<HTMLInputElement>("fs").value) || 1.5,
    // Body heating at 9 angles from windward to leeward, for the heat map
    // all the way round.
    around: 9,
  };
  const started = performance.now();
  if (options.fea || options.conduction) toast("Running the finite-element and conduction models. This takes up to a minute.", "info", 60000);
  const r = await call<CheckReply>("run_check", { options, usePlugins: $<HTMLInputElement>("usePlugins").checked });
  run.classList.remove("busy");
  run.disabled = false;
  if (!r) return;
  adoptFields(r.scene);
  state.check = r;
  results.clearProbes();
  state.stale = false;
  state.flight = r.flight;
  const secs = ((performance.now() - started) / 1000).toFixed(1);
  const failed = r.plugins.filter((p) => p.error);
  const added = r.plugins.reduce((n, p) => n + p.checks, 0);
  if (failed.length) {
    toast(`${failed.map((p) => `Plugin ${p.name} did not run: ${p.error}`).join(" ")}`, "error", 9000);
  } else {
    const extra = r.plugins.length ? ` Plugins added ${added} check${added === 1 ? "" : "s"}.` : "";
    toast(`Checked along ${r.report.simulation} in ${secs} s.${extra} An engineering estimate, not a certification.`);
  }
  const v = $("verdict");
  v.hidden = false;
  v.textContent = STATUS_LABEL[r.report.status];
  v.style.setProperty("--c", STATUS[r.report.status]);
  for (const b of document.querySelectorAll<HTMLButtonElement>(".modes button[data-mode]")) b.disabled = false;
  if (state.mode === "flight") {
    state.replay?.reset();
    state.replay = null;
    stage.stopFollow();
  }
  state.clock = 0;
  renderTree();
  renderInspector();
  const flying = state.mode === "flight";
  if (flying) await startFlight();
  setMap("heat");
  stage.invalidate(1200);
}

// ---------- panels ----------

function renderFlights(ws: Workspace, fresh: boolean) {
  const sel = $<HTMLSelectElement>("sim");
  const keep = sel.value;
  sel.innerHTML = "";
  sel.append(new Option("Fastest flight", ""));
  for (const s of ws.simulations) {
    const facts = [s.max_mach != null ? `Mach ${s.max_mach.toFixed(2)}` : null, s.apogee != null ? fmt.m(s.apogee) : null].filter(Boolean);
    sel.append(new Option(`${s.name}${facts.length ? `, ${facts.join(", ")}` : ""}`, String(s.index)));
  }
  sel.append(new Option("Import a flight CSV…", "import"));
  sel.append(new Option("Manage flights…", "manage"));
  sel.disabled = false;
  if (!fresh) sel.value = keep;
}

function partResult(index: number) {
  return state.check?.scene.parts.find((p) => p.component === index) ?? null;
}

function renderTree() {
  const ws = state.ws;
  if (!ws) return;
  const list = $("partList");
  list.innerHTML = "";
  $("partCount").textContent = `${ws.parts.length}`;
  for (const p of ws.parts) {
    const li = document.createElement("li");
    li.setAttribute("role", "treeitem");
    const b = document.createElement("button");
    b.className = `part-row${EXTERNAL.has(p.kind) ? "" : " inside"}`;
    b.style.paddingLeft = `${8 + p.depth * 14}px`;
    b.setAttribute("aria-selected", String(p.index === state.selected));
    const r = partResult(p.index);
    const kind = p.step ? "3D print" : KIND[p.kind] ?? p.kind;
    // The kind says nothing new when the part is simply named after it.
    const plain = shown(p.name).toLowerCase().includes(kind.toLowerCase().replace(/s$/, ""));
    b.innerHTML = `${partIcon(p.kind, !!p.step)}<span class="nm">${esc(shown(p.name))}</span><span class="kd${plain ? " same" : ""}">${esc(kind)}</span>${r ? `<span class="dot" style="--c:${STATUS[r.status]}" title="${STATUS_LABEL[r.status]}"></span>` : ""}`;
    b.addEventListener("click", () => select(p.index === state.selected ? null : p.index, true));
    // Rest the pointer (or keyboard focus) on a part for a moment to read
    // what it is, what it does and where it goes.
    b.setAttribute("aria-describedby", "partGuide");
    const show = () => scheduleGuide(p, b);
    b.addEventListener("pointerenter", show);
    b.addEventListener("focus", show);
    b.addEventListener("pointerleave", hideGuide);
    b.addEventListener("blur", hideGuide);
    b.addEventListener("pointerdown", hideGuide);
    li.append(b);
    list.append(li);
  }
}

// ---------- part guide (hover help in the tree) ----------

const GUIDE_DELAY_MS = 2000;
let guideTimer = 0;

function scheduleGuide(p: PartInfo, row: HTMLElement) {
  window.clearTimeout(guideTimer);
  guideTimer = window.setTimeout(() => showGuide(p, row), GUIDE_DELAY_MS);
}

function hideGuide() {
  window.clearTimeout(guideTimer);
  $("partGuide").hidden = true;
}

function showGuide(p: PartInfo, row: HTMLElement) {
  const g = guideFor(p.kind, p.name);
  const box = $("partGuide");
  const geo = state.ws?.geometry.parts.find((q) => q.index === p.index);
  const parent = geo?.parent != null ? state.ws?.parts.find((q) => q.index === geo.parent) : null;
  const facts = [
    p.material ? `Material: ${esc(p.material)}` : "",
    p.mass > 0 ? `Mass: ${fmt.kg(p.mass)}` : "",
    geo ? `${fmt.len(geo.x)} from the nose tip${parent ? `, in ${esc(parent.name)}` : ""}` : "",
  ].filter(Boolean);
  box.innerHTML = `<h4>${esc(shown(p.name))}<small>${esc(KIND[p.kind] ?? p.kind)}</small></h4>
    ${g ? `<dl><dt>What it is</dt><dd>${esc(g.what)}</dd><dt>What it does</dt><dd>${esc(g.does)}</dd><dt>Where it goes</dt><dd>${esc(g.where)}</dd></dl>` : ""}
    ${facts.length ? `<p class="facts">${facts.join("<br>")}</p>` : ""}`;
  box.hidden = false;
  // Beside the parts panel, level with the row, kept on screen.
  const r = row.getBoundingClientRect();
  const panel = row.closest("aside, nav, section")?.getBoundingClientRect() ?? r;
  const h = box.offsetHeight;
  box.style.left = `${panel.right + 10}px`;
  box.style.top = `${Math.max(12, Math.min(window.innerHeight - h - 12, r.top + r.height / 2 - h / 2))}px`;
}

function silhouette(ws: Workspace): string {
  // Side view of the airframe with CG and CP marks.
  const W = 300;
  const H = 54;
  const L = ws.length || 1;
  const R = ws.geometry.max_radius || 1;
  const sx = (x: number) => 6 + (x / L) * (W - 12);
  const sy = (r: number) => (r / R) * (H / 2 - 12);
  const pts: [number, number][] = [];
  for (const p of ws.geometry.parts) {
    if (p.shape === "body" && p.profile) for (const q of p.profile) pts.push(q);
  }
  pts.sort((a, b) => a[0] - b[0]);
  const top = pts.map(([x, r], i) => `${i ? "L" : "M"}${sx(x).toFixed(1)},${(H / 2 - sy(r)).toFixed(1)}`).join("");
  const bottom = pts.map(([x, r], i) => `${i ? "L" : "M"}${sx(x).toFixed(1)},${(H / 2 + sy(r)).toFixed(1)}`).join("");
  const cg = sx(ws.stability.cg);
  const cp = sx(ws.stability.cp);
  return `<svg class="silhouette" viewBox="0 0 ${W} ${H}" role="img" aria-label="Side view with the centre of gravity and the centre of pressure">
    <path d="${top}" fill="none" stroke="#5d6270" stroke-width="1.2"/>
    <path d="${bottom}" fill="none" stroke="#5d6270" stroke-width="1.2"/>
    <line x1="${cg}" x2="${cp}" y1="${H / 2}" y2="${H / 2}" stroke="#f2551d" stroke-width="2"/>
    <circle cx="${cg}" cy="${H / 2}" r="5" fill="#16181d"/><circle cx="${cg}" cy="${H / 2}" r="2.2" fill="#ffffff"/>
    <circle cx="${cp}" cy="${H / 2}" r="5" fill="#ffffff" stroke="#f2551d" stroke-width="2"/>
    <text x="${cg}" y="9" fill="#16181d" font-size="10" text-anchor="middle">CG</text>
    <text x="${cp}" y="9" fill="#c4400f" font-size="10" text-anchor="middle">CP</text>
  </svg>`;
}

function renderInspector() {
  const ws = state.ws;
  if (!ws) return;
  const part = ws.parts.find((p) => p.index === state.selected) ?? null;
  if (state.mode === "flight" && state.flight && !part) {
    renderFlightPanel();
    return;
  }
  $("inspector").innerHTML = part ? partPanel(part) : designPanel(ws);
  for (const b of document.querySelectorAll<HTMLButtonElement>("#inspector .part-jump")) {
    b.addEventListener("click", () => select(Number(b.dataset.index), true));
  }
  if (part) wirePartPanel(part);
  else {
    document.getElementById("anOpen")?.addEventListener("click", () => openAnalysis(0.3));
    document.getElementById("dwOpen")?.addEventListener("click", showDrawing);
    document.getElementById("opOpen")?.addEventListener("click", () => {
      const v = $<HTMLSelectElement>("sim").value;
      const sim = v === "" ? (ws.simulations.find((s) => s.config === ws.default_config)?.index ?? 0) : Number(v);
      void openOptimizer($<HTMLDialogElement>("optimizeDialog"), ws, sim, async (variables, values) => {
        await applyEdit("apply_values", { variables, values });
        toast("Applied the optimized sizes. Undo puts them back; run the check to see the full results.");
      });
    });
  }
  for (const sel of document.querySelectorAll<HTMLSelectElement>("#inspector .sep-event")) {
    sel.addEventListener("change", () => applyEdit("edit_part", { id: sel.dataset.stage, property: "separationevent", value: sel.value }));
  }
  for (const inp of document.querySelectorAll<HTMLInputElement>("#inspector .sep-delay")) {
    inp.addEventListener("change", () => {
      if (Number(inp.value) >= 0) void applyEdit("edit_part", { id: inp.dataset.stage, property: "separationdelay", value: String(Number(inp.value)) });
    });
  }
    document.getElementById("scaleGo")?.addEventListener("click", () => {
      const pct = Number($<HTMLInputElement>("scalePct").value);
      if (!(pct >= 5 && pct <= 2000) || pct === 100) return;
      void applyEdit("scale_design", { factor: pct / 100 }).then(() => toast(`Scaled to ${pct} %. Undo puts it back.`));
    });
    document.getElementById("addSection")?.addEventListener("change", (e) => {
      const k = (e.target as HTMLSelectElement).value;
      if (k && ws.stages.length) addPart(ws.stages[ws.stages.length - 1].id, k);
    });
}

/** The flight in numbers and plots, beside the 3D replay. */
/** Which part of the flight the plots show; the ascent unless picked. */
function plotSpan(): PlotSpan {
  const v = localStorage.getItem("nr.plotSpan");
  return v === "all" || v === "descent" ? v : "ascent";
}

function renderFlightPanel() {
  const f = state.flight;
  if (!f) return;
  const sm = f.summary;
  const n = (k: string, d = 0) => (Number.isFinite(sm[k]) ? sm[k].toFixed(d) : "–");
  const log = state.log;
  let compare = "";
  if (log?.measured && log.simulated) {
    const diff = (log.simulated.apogee / log.measured.apogee - 1) * 100;
    compare = `<h3>Against the flight log</h3>
      <p class="sub">Apogee ${fmt.m(log.measured.apogee)} logged, ${fmt.m(log.simulated.apogee)} in our simulation of this flight (${diff >= 0 ? "+" : ""}${diff.toFixed(1)} %).
      ${log.drag_factor ? ` The log fits with drag ×${log.drag_factor.toFixed(2)}` : ""}${log.recovery_factor ? ` and parachute drag ×${log.recovery_factor.toFixed(2)}` : ""}${log.drag_factor ? "." : ""}</p>`;
  }
  const notes = log ? [...new Set([...log.notes, ...log.comparison_notes])] : [];
  $("inspector").innerHTML = `<h2>${esc(f.name ?? "Flight")}</h2>
    <p class="sub">Click a plot to jump the replay to that moment.</p>
    <div class="readouts">
      <div class="readout"><b>${Number.isFinite(sm.maxaltitude) ? grouped(fmt.mH(sm.maxaltitude)) : "–"}</b><span>Apogee</span></div>
      <div class="readout"><b>${Number.isFinite(sm.maxvelocity) ? `${speed.num(sm.maxvelocity)}<small>${speed.unit()}</small>` : "–"}</b><span>Top speed</span></div>
      <div class="readout"><b>${n("maxmach", 2)}</b><span>Top Mach</span></div>
      <div class="readout"><b>${(Number.isFinite(sm.flighttime) ? sm.flighttime : f.branches[0]?.columns.time?.at(-1) ?? NaN).toFixed(1).replace("NaN", "–")}<small>s</small></b><span>Flight time</span></div>
    </div>
    <div class="modes plot-span" role="radiogroup" aria-label="Part of the flight to plot">
      ${(["ascent", "all", "descent"] as PlotSpan[]).map((k) => `<button role="radio" data-span="${k}" aria-checked="${k === plotSpan()}">${{ ascent: "Ascent", all: "Whole flight", descent: "Descent" }[k]}</button>`).join("")}
    </div>
    <div id="plots" class="plots"></div>
    ${compare}
    ${notes.length ? `<p class="land-note">${notes.map(esc).join(" ")}</p>` : ""}
    <p class="sub small">The path, attitude, speeds, temperatures and stresses come from the simulation. Smoke, flame, cloth and the swinging of loose parts are drawn to look right, not solved.</p>
    <div class="row-actions">
      <button id="flightData" class="ghost">Plot any variable or export CSV</button>
      <button id="loadLog" class="ghost">${log ? "Compare another flight log" : "Compare with a flight log"}</button>
      ${log ? '<button id="clearLog" class="ghost">Remove the log</button>' : ""}
    </div>`;
  const plotsHost = $("plots");
  // Skin temperature in °C, once a check has run.
  const skin = state.check
    ? (t: number) => {
        const k = hottestK(t);
        return k == null ? null : k - 273.15;
      }
    : null;
  state.plots = new FlightPlots(f, log, skin, (t) => {
    state.playing = false;
    updatePlayIcon();
    seek(t);
  });
  state.plots.span(plotSpan());
  plotsHost.innerHTML = state.plots.html();
  state.plots.wire(plotsHost);
  for (const b of document.querySelectorAll<HTMLButtonElement>("#inspector .plot-span button")) {
    b.addEventListener("click", () => {
      localStorage.setItem("nr.plotSpan", b.dataset.span!);
      renderFlightPanel();
    });
  }
  state.plots.cursor(state.clock);
  $("loadLog").addEventListener("click", loadLog);
  $("flightData").addEventListener("click", showFlightData);
  document.getElementById("clearLog")?.addEventListener("click", () => {
    state.log = null;
    renderFlightPanel();
  });
}

async function loadLog() {
  const path = await open({ multiple: false, directory: false, filters: [{ name: "Altimeter log", extensions: ["csv", "txt", "tsv"] }] });
  if (typeof path !== "string") return;
  const sim = $<HTMLSelectElement>("sim").value;
  const index = sim === "" ? fastestSim() : Number(sim);
  const log = await call<FlightLog>("load_log", { path, sim: index ?? 0 });
  if (!log) return;
  state.log = log;
  renderFlightPanel();
  toast(`Flight log read: ${log.time.length} samples.`);
}

/** The one check that decided a part's verdict, in a short phrase. */
function reason(p: ScenePart, status: Status): string {
  const k = p.checks.find((c) => c.status === status) ?? p.checks[0];
  if (!k) return "";
  // Details read "<what> — <numbers>; <why>": keep the check's name and
  // the first clause after the dash.
  const after = k.detail.includes(" — ") ? k.detail.split(" — ").slice(1).join(" — ") : k.detail;
  let why = status === "no_data" ? (after.split("; ").slice(-1)[0] ?? after) : after.split("; ")[0];
  if (why.length > 110) why = why.slice(0, 107).replace(/\s+\S*$/, "") + "…";
  return `${k.name}: ${why}`;
}

/** One sentence on the whole rocket, before the lists. */
function verdictHeadline(parts: ScenePart[]): string {
  const n = (s: Status) => parts.filter((p) => p.status === s).length;
  const [f, m, d] = [n("fail"), n("marginal"), n("no_data")];
  const plural = (k: number, w: string) => `${k} ${w}${k === 1 ? "" : "s"}`;
  let text: string;
  if (f) text = `${plural(f, "part")} would fail on this flight. Fix ${f === 1 ? "it" : "them"} before flying.`;
  else if (m) text = `Nothing found that fails, but ${plural(m, "part")} ${m === 1 ? "is" : "are"} close to ${m === 1 ? "its" : "their"} limit.`;
  else if (d) text = `Nothing found that fails, but this is not a pass: ${plural(d, "part")} could not be checked fully. Open ${d === 1 ? "it" : "them"} to see what is missing.`;
  else text = "Every part passes on this flight, with the factor of safety.";
  return `<p class="verdict-line">${text}</p>`;
}

function designPanel(ws: Workspace): string {
  const s = ws.stability;
  const words = s.margin_calibers < 1 ? "Under one caliber: likely unstable." : s.margin_calibers > 4 ? "Very stable; may turn into the wind." : "Stable.";
  let out = `<h2>${esc(ws.name)}</h2>
    <p class="sub">${ws.designer ? `By ${esc(ws.designer)}. ` : ""}${fmt.len(ws.length)} long, ${fmt.len(ws.max_diameter)} across.</p>
    <h3>Stability on the pad</h3>
    <div class="hero-margin"><b>${s.margin_calibers.toFixed(2)}</b><span>calibers. ${words}</span></div>
    ${silhouette(ws)}
    <div class="readouts">
      <div class="readout"><b>${fmt.kg(s.mass)}</b><span>Lift-off mass</span></div>
      <div class="readout"><b>${fmt.kg(s.structure_mass)}</b><span>Without motors</span></div>
      <div class="readout"><b>${fmt.lenH(s.cg)}</b><span>CG from the tip</span></div>
      <div class="readout"><b>${fmt.lenH(s.cp)}</b><span>CP from the tip</span></div>
    </div>
    <p class="sub small">${s.motors.length ? `Motor: ${esc(s.motors.join(", "))}.` : "No motor in the default configuration."} CP at Mach 0.3.</p>`;
  const c = state.check;
  if (c) {
    const counts: Record<string, number> = {};
    for (const p of c.scene.parts) counts[p.status] = (counts[p.status] ?? 0) + 1;
    out += `<h3>Check along ${esc(c.scene.simulation)}</h3>
      ${verdictHeadline(c.scene.parts)}
      <ul class="checks verdicts">${(["fail", "marginal", "no_data", "pass"] as const)
        .filter((k) => counts[k])
        .map((k) => {
          const parts = c.scene.parts.filter((p) => p.status === k);
          // Problems open by default; the passing list stays folded.
          return `<li style="--c:${STATUS[k]}"><details${k === "pass" ? "" : " open"}><summary class="h"><span>${counts[k]} ${counts[k] === 1 ? "part" : "parts"}</span><em>${STATUS_LABEL[k]}</em></summary>
            <ol>${parts.map((p) => `<li><button class="link part-jump" data-index="${p.component}">${esc(shown(p.name))}</button><span>${esc(reason(p, k))}</span></li>`).join("")}</ol></details></li>`;
        })
        .join("")}</ul>
      ${state.stale ? `<p class="note">You changed the design after this check. Run it again to update the results.</p>` : ""}
      <p class="sub small">Pick a part here or on the rocket to see all its checks.</p>
      <details class="assume"><summary>Assumptions (${c.scene.assumptions.length})</summary><ul>${c.scene.assumptions.map((a) => `<li>${esc(a)}</li>`).join("")}</ul></details>`;
  } else {
    out += `<p class="note">Run the check to see every part's heating, stress and flutter margin.</p>`;
  }
  if (ws.editable && ws.stages.length) {
    out += `<h3>Build</h3><div class="build-row"><select id="addSection" aria-label="Add an outside part">
      <option value="">Add to the airframe…</option>
      <option value="nosecone">Nose cone</option><option value="bodytube">Body tube</option><option value="transition">Transition</option></select></div>
      <p class="sub small">New sections go at the back. Pick a part to add fins, rings, chutes and hardware inside it.</p>
      ${stagesSection(ws)}
      <h3>Design tools</h3>
      <button id="anOpen" class="tool-row"><b>Component analysis</b><span>Each part's lift and where it acts, and drag across Mach</span></button>
      <button id="opOpen" class="tool-row"><b>Optimize the design</b><span>Sizes fins, tubes and ballast for an apogee or stability goal, keeping every part passing the check</span></button>
      <button id="dwOpen" class="tool-row"><b>2D drawing</b><span>Views with dimensions, to print or save</span></button>
      <h3>Scale</h3><div class="build-row scale-row"><div class="unit-input"><input id="scalePct" type="number" min="5" max="2000" step="1" value="100" aria-label="Scale"><span>%</span></div><button id="scaleGo" class="ghost">Scale the rocket</button></div>
      <p class="sub small">Every size and position, for an upscale or a mini. Motors keep their size, so check the motor still fits; weighed masses stay as typed.</p>`;
  }
  return out;
}

function propValue(raw: string, unit: string): { value: string; auto: boolean } {
  const auto = raw.startsWith("auto");
  const rest = auto ? raw.replace("auto", "").trim() : raw;
  const num = Number(rest);
  if (rest === "" || !Number.isFinite(num)) return { value: "", auto };
  if (unit === "mm") return { value: String(len.input(num)), auto };
  if (unit === "g") return { value: String(smallMass.input(num)), auto };
  if (unit === "m") return { value: String(dist.input(num)), auto };
  return { value: String(num), auto };
}

function partPanel(p: PartInfo): string {
  const r = partResult(p.index);
  const mats = MATERIAL_KINDS.has(p.kind) ? materialSelect(p) : null;
  const order = Object.keys(PROPS);
  const fields = p.properties
    .filter(([k]) => PROPS[k] && !(p.kind === "tubefinset" && k === "radius"))
    .sort(([a], [b]) => order.indexOf(a) - order.indexOf(b))
    .map(([k, raw]) => {
      const meta = k === "thickness" && /finset$/.test(p.kind) && p.kind !== "tubefinset" ? { ...PROPS[k], label: "Thickness" } : k === "fincount" && p.kind === "tubefinset" ? { ...PROPS[k], label: "Number of tubes" } : PROPS[k];
      const v = propValue(raw, meta.unit);
      const step = meta.unit === "count" ? "1" : meta.unit === "mm" ? len.step() : "0.01";
      const shownUnit = meta.unit === "mm" ? len.unit() : meta.unit === "g" ? smallMass.unit() : meta.unit === "m" ? dist.unit() : meta.unit;
      return `<label for="f-${k}">${meta.label}</label>
        <div class="unit-input"><input id="f-${k}" data-prop="${k}" data-unit="${meta.unit}" type="number" step="${step}" min="0" value="${v.value}" ${v.auto ? 'title="Automatic: matches the part next to it"' : ""}>${meta.unit && meta.unit !== "count" ? `<span>${shownUnit}</span>` : ""}</div>`;
    })
    .join("");
  let out = `<input class="title-input" id="pname" value="${esc(shown(p.name))}" aria-label="Part name" ${state.ws?.editable ? "" : "readonly"}>
    <p class="sub">${esc(KIND[p.kind] ?? p.kind)}${p.mass > 0 ? `, ${fmt.kg(p.mass)}` : ""}${r ? `. <span style="color:${STATUS[r.status]}">${STATUS_LABEL[r.status]}</span>` : ""}</p>`;
  if (r) {
    const peak = r.peak_temperature != null ? `Peak skin ${fmt.c(r.peak_temperature)}. ` : "";
    const util = r.utilisation != null ? `Uses ${Math.min(999, r.utilisation * 100).toFixed(0)} % of its strength, with the factor of safety.` : "";
    out += `<h3>Checks</h3><p class="sub small">${peak}${util}</p>
      <ul class="checks">${r.checks
        .map((c) => `<li style="--c:${STATUS[c.status]}"><div class="h"><span>${esc(c.name[0].toUpperCase() + c.name.slice(1))}</span><em>${STATUS_LABEL[c.status]}</em></div><p>${esc(c.detail)}</p></li>`)
        .join("")}</ul>`;
    if (state.stale) out += `<p class="note">Changed since the check. Run it again to update.</p>`;
  }
  if (mats) {
    const lib = state.library.find((m) => m.id === p.library_id);
    out += `<h3>Material</h3><div class="material">${mats}
      <p>${p.library_id ? `Checked as ${esc(lib?.name ?? p.library_id)}${lib?.density ? `, ${lib.density.toFixed(0)} kg/m³` : ""}. <button class="link" id="pmatInfo">See its data</button>` : "Not in the materials library, so its strength can't be checked. Pick a library material, or <button class=\"link\" id=\"pmatAdd\">add yours</button>."}</p></div>`;
  }
  if (ratedKind(p)) out += ratingSection(p);
  if (p.step) {
    const cad = cadCache.get(cadKey(p.step));
    out += `<p class="sub small">3D-printed part from <b>${esc(p.step[0].split(/[\\/]/).pop() ?? "")}</b>${cad ? `, ${fmt.len(cad.length)} long, centre of mass ${fmt.len(cad.cg)} from its front` : cad === null ? ". The file can't be read, so it is drawn as a plain mass" : ""}.</p>`;
  }
  if (fields) {
    const resettable = state.ws?.editable && p.kind !== "masscomponent" && p.kind !== "stage";
    out += `<h3>${p.kind === "masscomponent" || p.kind === "shockcord" ? "Size and mass" : "Dimensions"}</h3><div class="fields">${fields}</div>`;
    if (state.ws?.editable && CATALOGUE_KINDS.has(p.kind)) out += `<div class="build-row"><span class="sub small">Use a maker's part: Estes, LOC, Blue Tube, Fruity Chutes and more.</span><button id="pickPreset" class="ghost">Parts catalogue…</button></div>`;
    if (resettable) out += `<div class="build-row"><button id="resetSize" class="ghost" title="${p.kind === "parachute" ? "Size the canopy for about 5 m/s descent with the rocket's dry mass" : "Back to the size this part gets when added, for the tube it sits in"}">Reset to recommended size</button></div>`;
  }
  if (state.ws?.editable && (p.kind === "parachute" || p.kind === "streamer")) out += deploymentSection(p);
  if (state.ws?.editable && p.kind !== "stage") out += overrideSection(p);
  if (state.ws?.editable && (p.kind === "nosecone" || p.kind === "transition")) {
    const shape = p.properties.find(([k]) => k === "shape")?.[1] ?? "ogive";
    const param = Number(p.properties.find(([k]) => k === "shapeparameter")?.[1] ?? 1);
    const meta = SHAPES[shape];
    out += `<h3>Shape</h3><div class="fields">
      <label for="pShape">Profile</label><select id="pShape">${Object.entries(SHAPES).map(([k, v]) => `<option value="${k}" ${k === shape ? "selected" : ""}>${v.label}</option>`).join("")}</select>
      ${meta?.param ? `<label for="pParam">Shape parameter</label><div class="unit-input"><input id="pParam" type="number" min="${meta.param[0]}" max="${meta.param[1].toFixed(3)}" step="0.01" value="${Number.isFinite(param) ? Number(param.toFixed(3)) : 1}"></div>` : ""}
    </div>${meta?.param ? `<p class="sub small">${meta.param[2]}</p>` : ""}`;
    if (p.kind === "nosecone") out += `<div class="build-row"><button id="matchCad" class="ghost" title="Read a nose cone from a STEP file and set this nose to the closest shape, length and diameter">Match a CAD nose (STEP)…</button></div>`;
  }
  if (state.ws?.editable && p.kind === "tubefinset") {
    const touching = (prop(p, "radius") ?? "auto").startsWith("auto");
    const g = state.ws.geometry.parts.find((x) => x.index === p.index);
    out += `<h3>Tube size and angle</h3><label class="switch"><input type="checkbox" id="tfTouch" ${touching ? "checked" : ""}><span>Size the tubes so they touch</span><small>They then follow the body tube and the number of tubes.</small></label>
    <div class="fields">
      <label for="tfRadius">Outer radius</label><div class="unit-input"><input id="tfRadius" type="number" min="0" step="${len.step()}" value="${len.input(g?.outer_radius ?? 0)}" ${touching ? "disabled" : ""}><span>${len.unit()}</span></div>
      <label for="tfAngle">Rotation</label><div class="unit-input"><input id="tfAngle" type="number" min="-360" max="360" step="1" value="${Number(Number(prop(p, "angleoffset") ?? 0).toFixed(2))}"><span>°</span></div>
    </div><p class="sub small">Rotation turns the whole set round the body, to clear a launch lug or rail button.</p>`;
  }
  if (state.ws?.editable && /finset$/.test(p.kind) && p.kind !== "tubefinset") {
    const tabs = Number(p.properties.find(([k]) => k === "tabheight")?.[1] ?? 0) > 0;
    const cs = prop(p, "crosssection") ?? "square";
    const cant = Number(prop(p, "cant") ?? 0);
    const fillet = Number(prop(p, "filletradius") ?? 0);
    out += `<h3>Fin details</h3><div class="fields">
      <label for="fCs">Edges</label><select id="fCs">${[["square", "Square"], ["rounded", "Rounded"], ["airfoil", "Airfoil"]].map(([k, v]) => `<option value="${k}" ${k === cs ? "selected" : ""}>${v}</option>`).join("")}</select>
      <label for="fCant">Cant</label><div class="unit-input"><input id="fCant" type="number" min="-15" max="15" step="0.1" value="${cant}"><span>°</span></div>
      <label for="fFillet">Fillet radius</label><div class="unit-input"><input id="fFillet" type="number" min="0" step="${len.step()}" value="${len.input(fillet)}"><span>${len.unit()}</span></div>
    </div><p class="sub small">Edges set the fins' drag: rounded and airfoil fins are slipperier. Cant spins the rocket. Fillets add glue mass and stiffen the root.</p>`;
    if (p.fin_points) {
      out += `<h3>Fin shape</h3><div class="build-row"><span class="sub small">${p.kind === "freeformfinset" ? `Freeform, ${p.fin_points.length} points.` : "Drawing your own outline turns these into freeform fins."}</span><button id="finShape" class="ghost">Draw fin shape…</button></div>`;
    }
    out += `<h3>Fin tabs</h3><div class="build-row tab-row">
      <label class="switch"><input type="checkbox" id="finTabs" ${tabs ? "checked" : ""}><span>Through the wall to the motor mount</span><small>Tabs run from the body tube down to the motor tube and are glued to it, as on most mid- and high-power kits.</small></label></div>`;
  }
  if (state.ws?.editable) out += paintSection(p, appearanceOf(p));
  if (state.ws?.editable) out += buildSection(p);
  if (state.ws && !state.ws.editable) out += `<p class="note">This is a RocketCooker design file, so parts are edited in a text editor and checked here. Open the .ork to edit them in the app.</p>`;
  return out;
}

const DEPLOY: Record<string, string> = {
  ejection: "The motor's ejection charge",
  apogee: "Apogee",
  altitude: "An altitude on the way down",
  lowerstageseparation: "Separation of the stage below",
  launch: "Launch",
  never: "Never",
};

const prop = (p: PartInfo, k: string) => p.properties.find(([key]) => key === k)?.[1];

function deploymentSection(p: PartInfo): string {
  const ev = prop(p, "deployevent") ?? "ejection";
  const alt = Number(prop(p, "deployaltitude") ?? 200);
  const delay = Number(prop(p, "deploydelay") ?? 0);
  return `<h3>Deployment</h3><div class="fields">
    <label for="dEvent">Opens at</label><select id="dEvent">${Object.entries(DEPLOY).map(([k, v]) => `<option value="${k}" ${k === ev ? "selected" : ""}>${v}</option>`).join("")}</select>
    ${ev === "altitude" ? `<label for="dAlt">Altitude</label><div class="unit-input"><input id="dAlt" type="number" min="0" step="10" value="${Math.round(dist.input(alt))}"><span>${dist.unit()}</span></div>` : ""}
    <label for="dDelay">Then wait</label><div class="unit-input"><input id="dDelay" type="number" min="0" step="0.5" value="${delay}"><span>s</span></div>
  </div><p class="sub small">${ev === "ejection" ? "Opens when the motor's ejection charge fires: set the charge's delay when you choose the motor." : ev === "altitude" ? "Opens on the way down as the rocket passes this height above the pad, as with a dual-deploy altimeter's main." : ev === "apogee" ? "Opens at the top of the flight, as an altimeter's drogue does." : "When this device opens in the flight."}</p>`;
}

function overrideSection(p: PartInfo): string {
  const m = prop(p, "overridemass");
  const cg = prop(p, "overridecg");
  const cd = prop(p, "overridecd");
  const any = m != null || cg != null || cd != null;
  return `<details class="overrides" ${any ? "open" : ""}><summary>Override mass, CG or drag${any ? " (set)" : ""}</summary>
    <div class="fields">
      <label for="oMass">Mass</label><div class="unit-input"><input id="oMass" type="number" min="0" step="0.1" placeholder="computed" value="${m != null ? smallMass.input(Number(m)) : ""}"><span>${smallMass.unit()}</span></div>
      <label for="oCg">CG from its front</label><div class="unit-input"><input id="oCg" type="number" min="0" step="${len.step()}" placeholder="computed" value="${cg != null ? len.input(Number(cg)) : ""}"><span>${len.unit()}</span></div>
      <label for="oCd">Drag coefficient</label><div class="unit-input"><input id="oCd" type="number" min="0" step="0.01" placeholder="computed" value="${cd ?? ""}"></div>
    </div>
    <label class="switch"><input type="checkbox" id="oMassIn" ${p.mass_covers_inside ? "checked" : ""} ${m == null ? "disabled" : ""}><span>The mass includes the parts inside</span><small>For a weighed section: the parts inside then add nothing.</small></label>
    <p class="sub small">Leave a field blank to use the computed value. Weighed parts give the best stability margin.</p></details>`;
}

function wireDeployOverrides(p: PartInfo) {
  document.getElementById("dEvent")?.addEventListener("change", (e) => applyEdit("edit_part", { id: p.id, property: "deployevent", value: (e.target as HTMLSelectElement).value }));
  const num = (id: string, prop_: string, toSi: (v: number) => number) => {
    const el = document.getElementById(id) as HTMLInputElement | null;
    el?.addEventListener("change", () => {
      if (el.value.trim() === "") return void applyEdit("clear_property", { id: p.id, property: prop_ });
      const v = Number(el.value);
      if (Number.isFinite(v) && v >= 0) applyEdit("edit_part", { id: p.id, property: prop_, value: String(+toSi(v).toPrecision(10)) });
    });
    el?.addEventListener("keydown", (e) => e.key === "Enter" && el.blur());
  };
  num("dAlt", "deployaltitude", dist.fromInput);
  num("dDelay", "deploydelay", (v) => v);
  num("oMass", "overridemass", smallMass.fromInput);
  num("oCg", "overridecg", len.fromInput);
  num("oCd", "overridecd", (v) => v);
  num("fFillet", "filletradius", len.fromInput);
  num("tfRadius", "radius", len.fromInput);
  document.getElementById("tfTouch")?.addEventListener("change", (e) => {
    const now = state.ws?.geometry.parts.find((x) => x.index === p.index)?.outer_radius ?? 0;
    applyEdit("edit_part", { id: p.id, property: "radius", value: (e.target as HTMLInputElement).checked ? "auto" : String(now) });
  });
  const turn = document.getElementById("tfAngle") as HTMLInputElement | null;
  turn?.addEventListener("change", () => {
    const v = Number(turn.value);
    if (turn.value !== "" && Number.isFinite(v) && Math.abs(v) <= 360) applyEdit("edit_part", { id: p.id, property: "angleoffset", value: String(v) });
    else toast("Rotation is between −360° and 360°.", "error");
  });
  turn?.addEventListener("keydown", (e) => e.key === "Enter" && turn.blur());
  document.getElementById("finShape")?.addEventListener("click", async () => {
    if (!p.fin_points) return;
    const pts = await editFinShape($<HTMLDialogElement>("finDialog"), p.name, p.fin_points, p.fin_body_radius);
    if (pts) {
      await applyEdit("set_fin_points", { id: p.id, points: pts });
      toast(`${p.name}: new fin shape. Run the check to fly it.`);
    }
  });
  document.getElementById("fCs")?.addEventListener("change", (e) => applyEdit("edit_part", { id: p.id, property: "crosssection", value: (e.target as HTMLSelectElement).value }));
  const cant = document.getElementById("fCant") as HTMLInputElement | null;
  cant?.addEventListener("change", () => {
    const v = Number(cant.value);
    if (Number.isFinite(v) && Math.abs(v) <= 15) applyEdit("edit_part", { id: p.id, property: "cant", value: String(v) });
    else toast("Cant is between −15° and 15°.", "error");
  });
  document.getElementById("oMassIn")?.addEventListener("change", (e) => applyEdit("set_override_children", { id: p.id, property: "overridemass", on: (e.target as HTMLInputElement).checked }));
}

function materialSelect(p: PartInfo): string {
  const groups = new Map<string, MaterialInfo[]>();
  for (const m of state.library) {
    groups.set(m.category, [...(groups.get(m.category) ?? []), m]);
  }
  const opts = [...groups.entries()]
    .map(([g, ms]) => `<optgroup label="${esc(g[0].toUpperCase() + g.slice(1))}">${ms.map((m) => `<option value="${m.id}" ${m.id === p.library_id ? "selected" : ""}>${esc(m.name)}</option>`).join("")}</optgroup>`)
    .join("");
  const current = p.library_id ? "" : `<option value="" selected>${esc(p.material ?? "No material")} (from the file)</option>`;
  return `<select id="pmat" aria-label="Material" ${state.ws?.editable ? "" : "disabled"}>${current}${opts}</select>`;
}

function appearanceOf(p: PartInfo) {
  return state.ws?.geometry.parts.find((g) => g.index === p.index)?.appearance;
}

/** Decal images from the open design file, kept while it stays open. */
const decalCache = new Map<string, Promise<ImageBitmap | null>>();
const loadDecal: DecalLoader = (name) => {
  const key = `${state.ws?.path ?? ""}|${name}`;
  let hit = decalCache.get(key);
  if (!hit) {
    hit = invoke<ArrayBuffer>("decal_image", { name })
      .then((b) => createImageBitmap(new Blob([b])))
      .catch(() => null);
    decalCache.set(key, hit);
  }
  return hit;
};

async function addDecal(p: PartInfo) {
  const path = await open({ multiple: false, directory: false, filters: [{ name: "Image", extensions: ["png", "jpg", "jpeg", "gif", "webp", "bmp"] }] });
  if (typeof path !== "string") return;
  decalCache.clear();
  await applyEdit("add_decal", { id: p.id, path });
}

function wirePartPanel(p: PartInfo) {
  if (state.ws?.editable)
    wirePaint(p, appearanceOf(p), (appearance) => void applyEdit("set_appearance", { id: p.id, appearance }), () => void addDecal(p));
  const name = $<HTMLInputElement>("pname");
  name.addEventListener("change", () => {
    const v = name.value.trim();
    if (v && v !== shown(p.name)) applyEdit("rename_part", { id: p.id, name: v });
  });
  name.addEventListener("keydown", (e) => e.key === "Enter" && name.blur());
  document.getElementById("pmatInfo")?.addEventListener("click", () => materials.open(state.library, p.library_id ?? undefined));
  document.getElementById("pmatAdd")?.addEventListener("click", () => materials.open(state.library));
  document.getElementById("pmat")?.addEventListener("change", (e) => {
    const id = (e.target as HTMLSelectElement).value;
    if (id) applyEdit("set_part_material", { id: p.id, libraryId: id });
  });
  for (const input of document.querySelectorAll<HTMLInputElement>("#inspector input[data-prop]")) {
    input.addEventListener("change", () => {
      const v = Number(input.value);
      if (input.value === "" || !Number.isFinite(v)) return;
      const unit = input.dataset.unit;
      const si = unit === "mm" ? len.fromInput(v) : unit === "g" ? smallMass.fromInput(v) : unit === "m" ? dist.fromInput(v) : v;
      const value = unit === "count" ? String(Math.round(v)) : String(+si.toPrecision(10));
      applyEdit("edit_part", { id: p.id, property: input.dataset.prop, value });
    });
    input.addEventListener("keydown", (e) => e.key === "Enter" && input.blur());
  }
  if (state.ws?.editable) {
    wireBuildSection(p);
    wireDeployOverrides(p);
  }
  wireRating(p);
}

// ---------- rated strength (cords, shroud lines, recovery hardware) ----------

const ANCHOR = /eye ?bolt|u-?bolt|quick ?link|swivel|screw ?eye|eye ?nut/i;
const LB = 4.4482216152605;

/** Which rated part this is: its cord, its shroud lines or its anchor hardware. */
function ratedKind(p: PartInfo): "cord" | "lines" | "anchor" | "nose" | null {
  if (p.kind === "shockcord") return "cord";
  if (p.kind === "nosecone") return "nose";
  if (p.kind === "parachute") return "lines";
  if (p.kind === "masscomponent" && ANCHOR.test(p.name)) return "anchor";
  return null;
}

/** Where the rating is written: the cord's material, the lines' material or the hardware's name. */
function ratingSource(p: PartInfo): string {
  const k = ratedKind(p);
  return (k === "cord" ? p.material : k === "lines" ? p.line_material : p.name) ?? "";
}

function currentRating(p: PartInfo): { lib: MaterialInfo | null; newtons: number | null } {
  const src = ratingSource(p);
  if (p.kind === "nosecone") {
    const held = /held (\d+(?:\.\d+)?)\s*lb\s*$/i.exec(src)?.[1];
    return { lib: null, newtons: held ? Number(held) * LB : null };
  }
  const tag = /\[([a-z0-9._-]+)\]\s*$/i.exec(src)?.[1];
  const lib = tag ? state.library.find((m) => m.id === tag) ?? null : null;
  if (lib?.breaking_load) return { lib, newtons: lib.breaking_load };
  const lb = /(\d+(?:\.\d+)?)\s*(?:lb|lbs|lbf)\b/i.exec(src)?.[1];
  return { lib: null, newtons: lb ? Number(lb) * LB : null };
}

function ratingSection(p: PartInfo): string {
  const k = ratedKind(p)!;
  const { lib, newtons } = currentRating(p);
  if (k === "nose") {
    return `<h3>Nose cone joint</h3>
    <div class="material"><div class="build-row rate-row"><span>Pull it takes to come off</span><div class="unit-input"><input id="rateLb" type="number" min="1" step="1" value="${newtons ? (newtons / LB).toFixed(0) : ""}" aria-label="Pull the nose cone joint holds" ${state.ws?.editable ? "" : "disabled"}><span>lb</span></div></div>
    <p>${newtons ? "The check compares this with the pull as the rocket slows down." : "Drag slows the rocket and can pull the nose cone off. Enter what the shear pins or the fit hold; until then the check assumes a fit that just lifts the rocket."}</p></div>`;
  }
  const cat = k === "anchor" ? "hardware" : "line";
  const opts = state.library
    .filter((m) => m.category === cat && m.breaking_load)
    .sort((a, b) => a.name.localeCompare(b.name))
    .map((m) => `<option value="${m.id}" ${lib?.id === m.id ? "selected" : ""}>${esc(m.name)}, ${(m.breaking_load! / LB).toFixed(0)} lb</option>`)
    .join("");
  const what = k === "cord" ? "The shock cord" : k === "lines" ? "Each shroud line" : "This part";
  const now = newtons
    ? `${what} is rated ${(newtons / LB).toFixed(0)} lb (${(newtons / 1000).toFixed(2)} kN)${lib ? `: ${esc(lib.name)}` : ", as you entered it"}.`
    : `${what} has no rated strength yet, so it can't be checked. Pick it from the library or type the breaking load on its label.`;
  const ed = state.ws?.editable ? "" : "disabled";
  return `<h3>Rated strength</h3>
    <div class="material"><select id="rateLib" aria-label="Rated part from the library" ${ed}><option value="">${lib ? "Rated from the library" : "Pick a rated part…"}</option>${opts}</select>
    <div class="build-row rate-row"><span>Or its label says</span><div class="unit-input"><input id="rateLb" type="number" min="1" step="1" value="${!lib && newtons ? (newtons / LB).toFixed(0) : ""}" aria-label="Breaking load" ${ed}><span>lb</span></div></div>
    <p>${now}</p></div>`;
}

function wireRating(p: PartInfo) {
  document.getElementById("rateLib")?.addEventListener("change", (e) => {
    const id = (e.target as HTMLSelectElement).value;
    if (id) applyEdit("set_rating", { id: p.id, libraryId: id, ratingLb: null });
  });
  const lb = document.getElementById("rateLb") as HTMLInputElement | null;
  lb?.addEventListener("change", () => {
    const v = Number(lb.value);
    if (v > 0) applyEdit("set_rating", { id: p.id, libraryId: null, ratingLb: v });
  });
  lb?.addEventListener("keydown", (e) => e.key === "Enter" && lb.blur());
}

// ---------- building from scratch ----------

/** Parts that go inside a tube, in the order a builder thinks of them. */
const INSIDE: [string, string][] = [
  ["trapezoidfinset", "Fins (trapezoidal)"],
  ["ellipticalfinset", "Fins (elliptical)"],
  ["tubefinset", "Tube fins"],
  ["innertube", "Motor mount tube"],
  ["centeringring", "Centering ring"],
  ["tubecoupler", "Coupler"],
  ["bulkhead", "Bulkhead"],
  ["engineblock", "Engine block"],
  ["parachute", "Parachute"],
  ["streamer", "Streamer"],
  ["shockcord", "Shock cord"],
  ["railbutton", "Rail button"],
  ["launchlug", "Launch lug"],
  ["masscomponent", "Mass"],
];
const HOLDS_PARTS = new Set(["nosecone", "bodytube", "transition", "innertube", "tubecoupler"]);
const MOTOR_KINDS = new Set(["innertube", "bodytube"]);
const PLACE_METHODS: [string, string][] = [
  ["top", "from its parent's top"],
  ["middle", "from its parent's middle"],
  ["bottom", "from its parent's bottom"],
  ["after", "after the part above"],
];

/** The flight picked in the toolbar and the motor configuration it flies. */
function pickedFlight(): { name: string; config: string | null } {
  const ws = state.ws;
  const v = $<HTMLSelectElement>("sim").value;
  const s = ws && /^\d+$/.test(v) ? ws.simulations[Number(v)] : undefined;
  if (s) return { name: s.name, config: s.config ?? ws?.default_config ?? null };
  const d = ws?.default_config ?? null;
  const named = ws?.simulations.find((x) => x.config === d);
  return { name: named?.name ?? "the default flight", config: d };
}

const SEPARATION: [string, string][] = [
  ["upperignition", "Stage above lights"],
  ["ignition", "Its motor lights"],
  ["burnout", "Its motor burns out"],
  ["ejection", "Its ejection charge"],
  ["launch", "At launch"],
  ["never", "Never"],
];

/** Staging: when each lower stage or booster set drops away. */
function stagesSection(ws: Workspace): string {
  const lower = ws.stages.map((s, i) => ({ s, i })).filter(({ s, i }) => i > 0 || s.parallel);
  if (!lower.length) return "";
  return `<h3>Staging</h3><div class="stage-list">${lower
    .map(({ s, i }) => {
      const [ev, delay] = s.separation ?? ["upperignition", 0];
      return `<div class="stage-sep"><label for="sep${i}">${esc(s.name)}${s.parallel ? " <small>boosters</small>" : ""} drops away</label>
        <div class="stage-sep-row"><select id="sep${i}" data-stage="${esc(s.id)}" class="sep-event">${SEPARATION.map(([k, v]) => `<option value="${k}" ${k === ev ? "selected" : ""}>${v}</option>`).join("")}</select>
        <span>plus</span><div class="unit-input"><input id="sepd${i}" data-stage="${esc(s.id)}" class="sep-delay" type="number" min="0" step="0.1" value="${delay}" aria-label="Delay"><span>s</span></div></div></div>`;
    })
    .join("")}</div><p class="sub small">When each lower stage or booster set drops away. Every flight uses this; the simulation flies the dropped stage down on its own.</p>`;
}

function buildSection(p: PartInfo): string {
  let out = "";
  if (MOTOR_KINDS.has(p.kind)) {
    const f = pickedFlight();
    const motor = f.config != null ? (p.motors[f.config] ?? null) : p.motor;
    const many = (state.ws?.simulations.length ?? 0) > 1;
    out += `<h3>Motor${many ? ` <small>for ${esc(f.name)}</small>` : ""}</h3><div class="build-row motor-row">
      <span>${motor ? esc(motor) : "No motor"}</span>
      <button id="pickMotor" class="${motor ? "ghost" : "primary"}">${motor ? "Change motor" : "Choose a motor"}</button></div>${many ? `<p class="sub small">Each flight has its own motors. Pick another flight in the toolbar to set its motor.</p>` : ""}`;
  }
  const stacked = ["nosecone", "bodytube", "transition"].includes(p.kind) && !p.position;
  if (stacked) {
    out += `<h3>Position</h3><div class="build-row order-row">
      <span class="sub small">Nose cones, body tubes and transitions follow each other in order.</span>
      <button id="moveFwd" class="ghost" title="Swap with the part in front">Move forward</button><button id="moveAft" class="ghost" title="Swap with the part behind">Move aft</button></div>`;
  } else if (p.kind !== "stage") {
    const [method, offset] = p.position ?? ["top", 0];
    const known = PLACE_METHODS.some(([m]) => m === method);
    const opts = (known ? PLACE_METHODS : [...PLACE_METHODS, [method, method] as [string, string]])
      .map(([m, label]) => `<option value="${m}" ${m === method ? "selected" : ""}>${label}</option>`)
      .join("");
    out += `<h3>Position</h3><div class="build-row place-row">
      <div class="unit-input"><input id="placeOff" type="number" step="${len.step()}" value="${len.input(offset)}" aria-label="Offset"><span>${len.unit()}</span></div>
      <select id="placeMethod" aria-label="Measured">${opts}</select></div>`;
  }
  const holds = HOLDS_PARTS.has(p.kind);
  if (holds || p.kind !== "stage") {
    out += `<h3>Build</h3><div class="build-row">`;
    if (holds) {
      const hw = (state.ws?.hardware ?? [])
        .map(([name, kg]) => `<option value="hw:${esc(name)}">${esc(name)}, ${fmt.kg(kg)}</option>`)
        .join("");
      out += `<select id="addInside" aria-label="Add a part inside"><option value="">Add inside…</option>
        <optgroup label="Parts">${INSIDE.map(([k, l]) => `<option value="${k}">${l}</option>`).join("")}</optgroup>
        <optgroup label="Hardware and mass">${hw}</optgroup>
        <optgroup label="From CAD"><option value="step">3D-printed part (.step file)…</option></optgroup></select>`;
    }
    out += `<button id="removePart" class="ghost danger">Remove this part</button></div>`;
  }
  return out;
}

function wireBuildSection(p: PartInfo) {
  document.getElementById("pickMotor")?.addEventListener("click", () => openMotorPicker(p));
  document.getElementById("moveFwd")?.addEventListener("click", () => applyEdit("move_part", { id: p.id, dir: -1 }));
  document.getElementById("moveAft")?.addEventListener("click", () => applyEdit("move_part", { id: p.id, dir: 1 }));
  document.getElementById("pickPreset")?.addEventListener("click", () =>
    openCatalogue(
      $<HTMLDialogElement>("catDialog"),
      p.name,
      (query) => call<CatalogueReply>("catalogue", { id: p.id, query }),
      async (it) => {
        await applyEdit("apply_preset", { id: p.id, index: it.index });
        toast(`${p.name} is now ${it.manufacturer} ${it.part_number}.`);
      },
    ),
  );
  document.getElementById("resetSize")?.addEventListener("click", () => applyEdit("reset_size", { id: p.id }));
  document.getElementById("pShape")?.addEventListener("change", (e) => {
    const shape = (e.target as HTMLSelectElement).value;
    void applyEdit("edit_part", { id: p.id, property: "shape", value: shape }).then(() => {
      // Each shape's own default: a tangent ogive, a ½-power, a full parabola, Von Kármán.
      const d: Record<string, string> = { ogive: "1", power: "0.5", parabolic: "1", haack: "0" };
      if (d[shape]) return applyEdit("edit_part", { id: p.id, property: "shapeparameter", value: d[shape] });
    });
  });
  const param = document.getElementById("pParam") as HTMLInputElement | null;
  param?.addEventListener("change", () => {
    const v = Math.min(Number(param.max), Math.max(0, Number(param.value)));
    if (Number.isFinite(v)) applyEdit("edit_part", { id: p.id, property: "shapeparameter", value: String(v) });
  });
  document.getElementById("matchCad")?.addEventListener("click", () => matchCadNose(p));
  document.getElementById("finTabs")?.addEventListener("change", (e) => void applyEdit("set_fin_tabs", { id: p.id, on: (e.target as HTMLInputElement).checked }).then(renderInspector));
  const off = document.getElementById("placeOff") as HTMLInputElement | null;
  const method = document.getElementById("placeMethod") as HTMLSelectElement | null;
  const place = () => {
    const v = Number(off!.value);
    if (off!.value === "" || !Number.isFinite(v)) return;
    applyEdit("place_part", { id: p.id, method: method!.value, offset: len.fromInput(v) });
  };
  off?.addEventListener("change", place);
  off?.addEventListener("keydown", (e) => e.key === "Enter" && off.blur());
  method?.addEventListener("change", place);
  document.getElementById("addInside")?.addEventListener("change", (e) => {
    const v = (e.target as HTMLSelectElement).value;
    if (!v) return;
    (e.target as HTMLSelectElement).value = "";
    if (v === "step") importStep(p);
    else if (v.startsWith("hw:")) addPart(p.id, "masscomponent", v.slice(3));
    else addPart(p.id, v);
  });
  document.getElementById("removePart")?.addEventListener("click", async () => {
    await applyEdit("remove_part", { id: p.id });
    select(null);
  });
}

async function addPart(parent: string, kind: string, label?: string) {
  if (!state.ws) return;
  const before = new Set(state.ws.parts.map((q) => q.id));
  await applyEdit("add_part", { parent, kind, label: label ?? null });
  const added = state.ws?.parts.find((q) => !before.has(q.id));
  if (added) {
    select(added.index, false);
    const what = MATERIAL_KINDS.has(added.kind) ? "size, material and position" : added.kind === "masscomponent" ? "mass and position" : "size and position";
    toast(`Added ${shown(added.name)}. Set its ${what} on the right.`);
  }
}

async function newDesign() {
  const ws = await call<Workspace>("new_design", { name: "New rocket" });
  if (!ws) return;
  setWorkspace(ws, true);
  const mount = ws.parts.find((q) => q.kind === "innertube");
  if (mount) select(mount.index, false);
  toast("A starter rocket: 66 mm airframe, 38 mm motor mount, three fins and a parachute. Choose a motor, then change any part.", "info", 9000);
}

// ---------- parts from CAD (STEP) ----------

/** Measured CAD parts by "file|axis"; null when the file can't be read. */
const cadCache = new Map<string, CadPart | null>();
const cadKey = (s: [string, string]) => `${s[0]}|${s[1]}`;

function cadFor(ws: Workspace): Map<number, CadPart> {
  const out = new Map<number, CadPart>();
  for (const p of ws.parts) {
    const c = p.step && cadCache.get(cadKey(p.step));
    if (c) out.set(p.index, c);
  }
  return out;
}

/** Mesh the STEP files of a design's CAD parts, then redraw the rocket. */
async function loadCad(ws: Workspace) {
  const todo = ws.parts.filter((p) => p.step && !cadCache.has(cadKey(p.step)));
  if (!todo.length) return;
  for (const p of todo) {
    const [path, axis] = p.step!;
    try {
      const bytes = await invoke<ArrayBuffer>("read_step", { path });
      cadCache.set(cadKey(p.step!), measure(await readStep(new Uint8Array(bytes)), axis as Axis));
    } catch (e) {
      cadCache.set(cadKey(p.step!), null);
      toast(`${p.name}: can't read ${path.split(/[\\/]/).pop()} (${String(e)}). It is drawn as a plain mass until the file is back.`, "error", 9000);
    }
  }
  if (state.ws !== ws || state.replay) return;
  placeRocket(ws, false);
  stage.rocket?.select(state.selected);
  applyMode(state.mode);
}

interface NoseFit {
  shape: string;
  parameter: number;
  length: number;
  radius: number;
  rms: number;
  max_error: number;
  shoulder: [number, number] | null;
  others: [string, number, number][];
  curve: [number, number][];
}

/** The measured part with its narrow end forward, along its longest axis. */
function noseAlong(meshes: RawMesh[]): CadPart {
  const a = longestAxis(meshes).replace("-", "");
  const ends = (part: CadPart) => {
    const prof = radiusProfile(part);
    const n = Math.max(1, Math.floor(prof.length / 10));
    const avg = (q: [number, number][]) => q.reduce((s, x) => s + x[1], 0) / q.length;
    return avg(prof.slice(0, n)) - avg(prof.slice(-n));
  };
  const fwd = measure(meshes, a as Axis);
  const back = measure(meshes, `-${a}` as Axis);
  return ends(fwd) <= ends(back) ? fwd : back;
}

function fitChart(profile: [number, number][], fit: NoseFit): string {
  const L = Math.max(fit.length + (fit.shoulder?.[0] ?? 0), ...profile.map((q) => q[0]));
  const R = fit.radius * 1.15;
  const W = 520, H = Math.max(90, Math.min(220, (W * R) / L + 20));
  const x = (v: number) => 10 + (v / L) * (W - 20);
  const y = (v: number) => H - 10 - (v / R) * (H - 20);
  const dots = profile.map(([a, b]) => `<circle cx="${x(a).toFixed(1)}" cy="${y(b).toFixed(1)}" r="2.2"/>`).join("");
  const line = fit.curve.map(([a, b], i) => `${i ? "L" : "M"}${x(a).toFixed(1)},${y(b).toFixed(1)}`).join("");
  const sh = fit.shoulder ? `<path class="fit-sh" d="M${x(fit.length).toFixed(1)},${y(fit.shoulder[1]).toFixed(1)}H${x(fit.length + fit.shoulder[0]).toFixed(1)}"/>` : "";
  return `<svg class="fit-chart" viewBox="0 0 ${W} ${H}" role="img" aria-label="Measured profile and the matched shape">
    <path class="fit-axis" d="M10,${H - 10}H${W - 10}"/>${dots}<path class="fit-line" d="${line}"/>${sh}</svg>
    <div class="fit-key"><span class="k-dot"></span>Your CAD model <span class="k-line"></span>Matched shape</div>`;
}

async function matchCadNose(p: PartInfo) {
  const path = await open({ multiple: false, directory: false, filters: [{ name: "STEP CAD file", extensions: ["step", "stp", "STEP", "STP"] }] });
  if (typeof path !== "string") return;
  const file = path.split(/[\\/]/).pop() ?? path;
  toast(`Reading ${file}…`, "info", 20000);
  let part: CadPart;
  try {
    const bytes = await invoke<ArrayBuffer>("read_step", { path });
    part = noseAlong(await readStep(new Uint8Array(bytes)));
  } catch (e) {
    toast(`Can't read ${file}: ${String(e)}`, "error", 9000);
    return;
  }
  const profile = radiusProfile(part);
  const fit = await call<NoseFit>("fit_nose", { profile });
  $("toast").hidden = true;
  if (!fit) return;
  const d = $<HTMLDialogElement>("stepDialog");
  const name = (s: string, q: number) => `${SHAPES[s]?.label ?? s}${SHAPES[s]?.param ? `, parameter ${q.toFixed(2)}` : ""}`;
  const good = fit.max_error < 0.02 * fit.radius;
  d.innerHTML = `<form method="dialog" class="mp-head">
      <h2>Match a CAD nose</h2>
      <p class="sub small">${esc(file)}: the closest of OpenRocket's nose shapes, for the aerodynamics, heating and stress checks.</p>
    </form>
    <div class="step-body">
      ${fitChart(profile, fit)}
      <div class="readouts">
        <div class="readout"><b>${esc(SHAPES[fit.shape]?.label ?? fit.shape)}</b><span>${SHAPES[fit.shape]?.param ? `Parameter ${fit.parameter.toFixed(2)}` : "Shape"}</span></div>
        <div class="readout"><b>${fmt.lenH(fit.length)}</b><span>Long, tip to base</span></div>
        <div class="readout"><b>${fmt.lenH(fit.radius * 2)}</b><span>Base diameter</span></div>
        <div class="readout"><b>${unitSystem() === "imperial" ? (fit.max_error * 39.37).toFixed(3) : (fit.max_error * 1000).toFixed(2)}<small>${len.unit()}</small></b><span>Largest difference</span></div>
      </div>
      <p class="sub small">${good ? "A close match." : "Not a close match: the checks will use the nearest shape, so treat heating and drag near the tip as approximate."} ${fit.shoulder ? `Shoulder behind the base: ${fmt.len(fit.shoulder[0])} long, ${fmt.len(fit.shoulder[1] * 2)} across. ` : ""}Next closest: ${fit.others.slice(0, 2).map(([s, q, e]) => `${name(s, q)} (${(e * 1000).toFixed(2)} mm RMS)`).join("; ")}.</p>
    </div>
    <div class="step-actions"><button class="ghost" id="fitCancel">Cancel</button><button class="primary" id="fitUse">Use this shape</button></div>`;
  d.showModal();
  $("fitCancel").addEventListener("click", () => d.close());
  $("fitUse").addEventListener("click", async () => {
    await applyEdit("apply_nose_fit", { id: p.id, shape: fit.shape, parameter: fit.parameter, length: fit.length, radius: fit.radius, shoulder: fit.shoulder });
    d.close();
    toast(`${p.name}: ${name(fit.shape, fit.parameter)}, ${fmt.len(fit.length)} long, ${fmt.len(fit.radius * 2)} across.`);
  });
}

async function openAnalysis(mach: number) {
  const a = await call<Analysis>("component_analysis", { mach, maxMach: 2.0 });
  if (!a) return;
  const d = $<HTMLDialogElement>("analysisDialog");
  renderAnalysis(d, a, (m) => void openAnalysis(m));
  if (!d.open) d.showModal();
}

async function importStep(parent: PartInfo) {
  const path = await open({ multiple: false, directory: false, filters: [{ name: "STEP CAD file", extensions: ["step", "stp", "STEP", "STP"] }] });
  if (typeof path !== "string") return;
  const file = path.split(/[\\/]/).pop() ?? path;
  toast(`Reading ${file}…`, "info", 20000);
  let meshes: RawMesh[];
  try {
    const bytes = await invoke<ArrayBuffer>("read_step", { path });
    meshes = await readStep(new Uint8Array(bytes));
  } catch (e) {
    toast(`Can't read ${file}: ${String(e)}`, "error", 9000);
    return;
  }
  $("toast").hidden = true;
  openStepDialog(parent, path, file, meshes);
}

function openStepDialog(parent: PartInfo, path: string, file: string, meshes: RawMesh[]) {
  const d = $<HTMLDialogElement>("stepDialog");
  let axis: Axis = longestAxis(meshes);
  let part = measure(meshes, axis);
  const plastics = state.library.filter((m) => m.density != null && /plastic|polymer|print/i.test(`${m.category} ${m.name}`));
  const mats = plastics.length ? plastics : state.library.filter((m) => m.density != null);
  const pla = mats.find((m) => /\bPLA\b/i.test(m.name)) ?? mats[0];
  const axisLabel = (a: Axis) => `${a.startsWith("-") ? "−" : "+"}${a.replace("-", "").toUpperCase()} points to the nose`;
  d.innerHTML = `<form method="dialog" class="mp-head">
      <h2>Add a 3D-printed part</h2>
      <p class="sub small">${esc(file)}, inside ${esc(parent.name)}. Its mass, length and centre of mass go into the design; the app draws the CAD model in its place.</p>
    </form>
    <div class="step-body">
      <div class="step-fields">
        <label for="stName">Name</label><input id="stName" type="text" value="${esc(file.replace(/\.(step|stp)$/i, ""))}">
        <label for="stAxis">Rocket axis</label><select id="stAxis">${AXES.map((a) => `<option value="${a}" ${a === axis ? "selected" : ""}>${axisLabel(a)}</option>`).join("")}</select>
        <label for="stMat">Printed in</label><select id="stMat">${mats.map((m) => `<option value="${m.id}" ${m === pla ? "selected" : ""}>${esc(m.name)}, ${m.density!.toFixed(0)} kg/m³</option>`).join("")}</select>
        <label for="stFill">Solid fraction</label><div class="unit-input"><input id="stFill" type="number" min="1" max="100" step="1" value="100"><span>%</span></div>
        <label for="stMass">Mass</label><div class="unit-input"><input id="stMass" type="number" min="0" step="0.1"><span>g</span></div>
      </div>
      <div class="readouts" id="stRead"></div>
      <p class="sub small" id="stNote"></p>
    </div>
    <div class="step-actions"><button class="ghost" id="stCancel">Cancel</button><button class="primary" id="stAdd">Add part</button></div>`;
  d.showModal();
  const massInput = $<HTMLInputElement>("stMass");
  let massEdited = false;
  const density = () => state.library.find((m) => m.id === $<HTMLSelectElement>("stMat").value)?.density ?? 1240;
  const estimate = () => density() * part.volume * Math.min(1, Math.max(0.01, Number($<HTMLInputElement>("stFill").value) / 100));
  const update = () => {
    if (!massEdited) massInput.value = (estimate() * 1000).toFixed(1);
    $("stRead").innerHTML = `
      <div class="readout"><b>${fmt.lenH(part.length)}</b><span>Long</span></div>
      <div class="readout"><b>${fmt.lenH(part.radius * 2)}</b><span>Widest across</span></div>
      <div class="readout"><b>${(part.volume * 1e6).toFixed(1)}<small>cm³</small></b><span>Solid volume</span></div>
      <div class="readout"><b>${fmt.lenH(part.cg)}</b><span>CG from its front</span></div>`;
    $("stNote").textContent = `${part.open ? "The model has gaps, so its volume may be off: check the mass. " : ""}Mass is the material's density times the solid volume and the solid fraction. Your slicer's weight estimate (or a scale) is better: type it in. The centre of mass assumes the part is evenly filled.`;
  };
  update();
  $<HTMLSelectElement>("stAxis").addEventListener("change", (e) => {
    axis = (e.target as HTMLSelectElement).value as Axis;
    part = measure(meshes, axis);
    update();
  });
  $("stMat").addEventListener("change", update);
  $("stFill").addEventListener("input", update);
  massInput.addEventListener("input", () => (massEdited = true));
  $("stCancel").addEventListener("click", () => d.close());
  $("stAdd").addEventListener("click", async () => {
    const mass = Number(massInput.value) / 1000;
    if (!(mass > 0)) {
      toast("Give the part a mass.", "error");
      return;
    }
    const name = $<HTMLInputElement>("stName").value.trim() || file;
    cadCache.set(cadKey([path, axis]), part);
    const before = new Set(state.ws?.parts.map((q) => q.id));
    await applyEdit("add_step_part", { parent: parent.id, name, part: { path, axis, mass, length: part.length, radius: part.radius, cg: part.cg } });
    d.close();
    const added = state.ws?.parts.find((q) => !before.has(q.id));
    if (added) {
      select(added.index, false);
      toast(`Added ${added.name}, ${fmt.kg(mass)}. Place it with Position on the right.`);
    }
  });
}

// ---------- motor picker ----------

function motorDiameter(p: PartInfo): number | null {
  const num = (k: string) => {
    const raw = p.properties.find(([key]) => key === k)?.[1];
    const v = Number((raw ?? "").replace("auto", "").trim());
    return raw != null && Number.isFinite(v) && v > 0 ? v : null;
  };
  const outer = num("outerradius") ?? num("radius");
  const inner = num("innerradius") ?? (outer != null && num("thickness") != null ? outer - num("thickness")! : outer);
  return inner != null && inner > 0 ? inner * 2 : null;
}

function openMotorPicker(p: PartInfo) {
  const d = $<HTMLDialogElement>("motorPicker");
  const dia = motorDiameter(p);
  d.innerHTML = `<form method="dialog" class="mp-head">
      <h2>Choose a motor</h2>
      <p class="sub small">For ${esc(shown(p.name))}${dia ? `, about ${(dia * 1000).toFixed(0)} mm inside` : ""}. Type a motor like I211 or H128, or an impulse class like H.</p>
      <div class="mp-search"><input id="mpQuery" type="search" placeholder="I211, H, J350…" aria-label="Motor" autocomplete="off">
      <button id="mpGo" class="primary" type="button">Search</button><button class="ghost" value="close" aria-label="Close">Close</button></div>
    </form>
    <ul id="mpList" class="mp-list"><li class="mp-empty">Motors from this computer and ThrustCurve.org appear here.</li></ul>`;
  d.showModal();
  const q = $<HTMLInputElement>("mpQuery");
  q.focus();
  const go = () => searchMotors(p, q.value.trim(), dia);
  $("mpGo").addEventListener("click", go);
  q.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      go();
    }
  });
  d.addEventListener("click", (e) => e.target === d && d.close());
}

let motorSearch = 0;

/** Motors on this computer first (instant), then ThrustCurve.org's. */
async function searchMotors(p: PartInfo, query: string, dia: number | null) {
  if (!query) return;
  const run = ++motorSearch;
  const list = $("mpList");
  list.innerHTML = `<li class="mp-empty">Searching…</li>`;
  const args = { query, diameter: /^[a-o]$/i.test(query) && dia ? dia : null };
  const local = await call<MotorSearch>("search_motors", { ...args, online: false });
  if (run !== motorSearch) return;
  if (local?.motors.length) renderMotors(p, local.motors, dia, "Looking on ThrustCurve.org too…");
  const all = await call<MotorSearch>("search_motors", { ...args, online: true });
  if (run !== motorSearch || !$<HTMLDialogElement>("motorPicker").open) return;
  const found = all?.motors ?? local?.motors ?? [];
  const note = all?.offline ? `ThrustCurve.org can't be reached, so only motors on this computer are listed. Add a motor's .eng file under Settings.` : "";
  if (!found.length) {
    list.innerHTML = `<li class="mp-empty">${note || `No motor called ${esc(query)}. Try the designation printed on the motor, like I211W, or just its class, like I.`}</li>`;
    return;
  }
  renderMotors(p, found, dia, note);
}

function renderMotors(p: PartInfo, found: MotorChoice[], dia: number | null, note: string) {
  const list = $("mpList");
  list.innerHTML = (note ? `<li class="mp-empty mp-note">${esc(note)}</li>` : "") + found
    .map((m, i) => {
      const fits = dia == null || m.diameter <= dia + 0.0005;
      const delays = m.delays.length
        ? `<select data-delay="${i}" aria-label="Ejection delay" title="Best delay flies the rocket and picks the listed delay that fires nearest apogee"><option value="best" selected>Best delay</option>${m.delays.map((s) => `<option value="${s}">${s} s</option>`).join("")}<option value="">Plugged</option></select>`
        : `<span class="mp-plug">Plugged</span>`;
      const facts = [
        `${(m.diameter * 1000).toFixed(0)} × ${(m.length * 1000).toFixed(0)} mm`,
        m.total_impulse != null ? `${m.total_impulse.toFixed(0)} N·s` : null,
        m.average_thrust != null ? `${m.average_thrust.toFixed(0)} N average` : null,
        m.burn_time != null ? `${m.burn_time.toFixed(1)} s burn` : null,
      ].filter(Boolean).join(", ");
      return `<li class="${fits ? "" : "mp-wide"}">
        <div class="mp-name"><b>${esc(m.common_name ?? m.designation)}</b><span>${esc(m.manufacturer)} ${esc(m.designation)}</span></div>
        <p>${facts}. ${fits ? "" : "Too wide for this mount. "}<em>From ${esc(m.source)}.</em></p>
        <div class="mp-use">${delays}<button class="primary" data-use="${i}">Use</button></div></li>`;
    })
    .join("");
  for (const b of list.querySelectorAll<HTMLButtonElement>("button[data-use]")) {
    b.addEventListener("click", async () => {
      const i = Number(b.dataset.use);
      const m = found[i];
      const sel = list.querySelector<HTMLSelectElement>(`select[data-delay="${i}"]`);
      const best = sel?.value === "best";
      const delay = best ? m.delays[Math.floor((m.delays.length - 1) / 2)] ?? null : sel && sel.value !== "" ? Number(sel.value) : null;
      b.disabled = true;
      b.textContent = best ? "Flying it to find the best delay…" : "Getting its thrust curve…";
      const r = await call<MotorSet>("set_motor", {
        mount: p.id, manufacturer: m.manufacturer, designation: m.designation, diameter: m.diameter, length: m.length,
        delay, config: pickedFlight().config, bestOf: best ? m.delays : null,
      });
      $<HTMLDialogElement>("motorPicker").close();
      if (!r) return;
      if (state.check) state.stale = true;
      setWorkspace(r.workspace, false);
      const name = m.common_name ?? m.designation;
      const missing = state.ws?.warnings.find((w) => missingCurve(w));
      if (missing) toast(`${missing}. Add its .eng file under Settings to fly it.`, "error", 10000);
      else if (best && r.coast != null && r.delay != null)
        toast(`${name} loaded with a ${r.delay} s delay: it coasts ${r.coast.toFixed(1)} s from burnout to apogee, so that charge fires nearest the top.`, "info", 9000);
      else toast(`${name} loaded. Run the check to fly it.`);
    });
  }
}

// ---------- selection and hover ----------

function select(index: number | null, frame = false) {
  state.selected = index;
  stage.rocket?.select(index);
  results.selected = index;
  tools.select(index);
  if (results.readable) paint();
  renderTree();
  renderInspector();
  if (frame && state.mode !== "flight") stage.frame(index);
}

const canvas = stage.renderer.domElement;
const tip = $("tooltip");
let downAt: [number, number] | null = null;
// Drag the selected part along the rocket to move it (attached parts only;
// nose cones and body tubes are moved with Move forward/aft).
let drag: { part: PartInfo; from: number; family: number[]; dy: number } | null = null;
canvas.addEventListener(
  "pointerdown",
  (e) => {
    downAt = [e.clientX, e.clientY];
    if (e.button !== 0 || !state.ws?.editable || !["model", "xray"].includes(state.mode) || state.selected == null) return;
    const p = state.ws.parts[state.selected];
    if (!p || p.kind === "stage" || (["nosecone", "bodytube", "transition"].includes(p.kind) && !p.position)) return;
    const hit = stage.pick(e.clientX, e.clientY);
    const at = stage.axisCoord(e.clientX, e.clientY);
    if (!hit || hit.index !== p.index || at == null || !stage.rocket) return;
    drag = { part: p, from: at, family: stage.rocket.family(p.index), dy: 0 };
    stage.controls.enabled = false;
    try {
      canvas.setPointerCapture(e.pointerId);
    } catch {
      /* synthetic pointer */
    }
    e.stopImmediatePropagation();
  },
  { capture: true },
);
canvas.addEventListener("pointermove", (e) => {
  if (!drag || !stage.rocket) return;
  const at = stage.axisCoord(e.clientX, e.clientY);
  if (at == null) return;
  // Snap to whole millimetres.
  drag.dy = Math.round((at - drag.from) * 1000) / 1000;
  stage.rocket.previewShift(drag.family, drag.dy);
  stage.invalidate();
  tip.hidden = false;
  tip.textContent = `${drag.dy > 0 ? "Forward" : "Aft"} ${Math.abs(drag.dy * 1000).toFixed(0)} mm. Let go to place it.`;
  tip.style.left = `${Math.min(e.clientX + 14, window.innerWidth - 280)}px`;
  tip.style.top = `${e.clientY + 14}px`;
});
canvas.addEventListener("pointerup", async () => {
  if (!drag) return;
  const d = drag;
  drag = null;
  stage.controls.enabled = true;
  tip.hidden = true;
  downAt = null;
  if (Math.abs(d.dy) < 0.0005) {
    stage.rocket?.endShift();
    return;
  }
  const [method, offset] = d.part.position ?? ["top", 0];
  // Offsets grow aft; moving towards the nose (+dy) lowers them.
  await applyEdit("place_part", { id: d.part.id, method, offset: offset - d.dy });
  stage.rocket?.endShift();
});
canvas.addEventListener("pointerup", (e) => {
  if (!downAt || Math.hypot(e.clientX - downAt[0], e.clientY - downAt[1]) > 4) return;
  const hit = stage.pick(e.clientX, e.clientY);
  if (tools.probing) {
    if (hit) results.probe(hit.hit);
    return;
  }
  select(hit ? hit.index : null);
});
canvas.addEventListener("dblclick", (e) => {
  const hit = !tools.probing && state.mode !== "flight" ? stage.pick(e.clientX, e.clientY) : null;
  if (hit) stage.frame(hit.index);
});
canvas.addEventListener("pointermove", (e) => {
  const live = state.mode === "flight";
  const hit = state.ws && !(live && !results.readable) && e.buttons === 0 ? stage.pick(e.clientX, e.clientY) : null;
  stage.rocket?.hover(hit?.index ?? null);
  if (!hit || !state.ws) {
    tip.hidden = true;
    canvas.style.cursor = "";
    return;
  }
  canvas.style.cursor = tools.probing ? "crosshair" : "pointer";
  const p = state.ws.parts[hit.index];
  const r = partResult(hit.index);
  const facts: string[] = [];
  const here = results.readable ? stage.rocket?.valueAt(hit.hit) : null;
  if (here != null) facts.push(`${results.text(here)} here`);
  else if (results.readable) facts.push("no result here");
  if (r?.peak_temperature != null) facts.push(`peak ${fmt.c(r.peak_temperature)}`);
  if (r?.utilisation != null) facts.push(`${Math.min(999, r.utilisation * 100).toFixed(0)} % of strength`);
  if (r) facts.push(STATUS_LABEL[r.status].toLowerCase());
  const lib = state.library.find((m) => m.id === p.library_id);
  tip.innerHTML = `<b>${esc(shown(p.name))}</b><span>${esc(KIND[p.kind] ?? p.kind)}${lib ? `, ${esc(lib.name)}` : ""}${facts.length ? `<br>${facts.join(", ")}` : ""}</span>`;
  tip.hidden = false;
  tip.style.left = `${Math.min(e.clientX + 14, window.innerWidth - 280)}px`;
  tip.style.top = `${e.clientY + 14}px`;
});
canvas.addEventListener("pointerleave", () => (tip.hidden = true));

// ---------- view modes, legend, timeline ----------

const results = new Results(stage, $("view"), $("legend"), (i) => esc(shown(state.ws?.parts[i]?.name ?? "")));
results.onPart = (i) => select(i, true);
results.onChange = () => paint();
const names = new PartNames(stage, $("view"), (i) => (i == null ? "Motor" : esc(shown(state.ws?.parts[i]?.name ?? ""))));
names.onPick = (i) => select(i);
stage.onDrawn = () => {
  results.layout();
  names.layout(state.selected);
};
const tools = new ViewBar($("viewbar"), stage, results, {
  section: (on) => applyMode(on ? "xray" : "model"),
  readings: () => {
    if (!state.check) {
      toast("Run the check first: probes read its temperatures and stresses.");
      return false;
    }
    if (!results.readable) setMap("heat");
    return true;
  },
  image: () => void savePicture(),
  film: () => void filmDialog(),
  hide: () => bare(true),
  say: (t) => toast(t),
});

/** Build the design's 3D model and stand it on the pad. */
function placeRocket(ws: Workspace, sweep: boolean) {
  const r = stage.makeRocket(ws.geometry, cadFor(ws), loadDecal);
  const from = ((ws.launch?.wind_direction ?? 90) * Math.PI) / 180;
  r.setWindward(Math.atan2(-Math.cos(from), Math.sin(from)));
  results.clearProbes();
  names.clear();
  stage.setRocket(r, sweep);
  tools.carry(!sweep);
}

/** Paint the chosen map on the rocket at the present moment, with its scale. */
function paint() {
  if (state.mode === "landings") {
    // The landing map has a summary of its own in the same place.
    if (!landingsData) results.show("look", null, null);
    else results.pause();
    return;
  }
  const sc = state.check?.scene ?? null;
  results.show(sc ? state.map : "look", sc, state.mode === "flight" ? state.clock : null);
  stage.invalidate();
}

/** Colour the rocket by heat, stress or verdict (after a check), in any view. */
function setMap(map: MapKind) {
  state.map = map;
  for (const b of document.querySelectorAll<HTMLButtonElement>("#maps button")) b.setAttribute("aria-checked", String(b.dataset.map === map));
  $("maps").hidden = (!state.check && state.mode !== "flight") || state.mode === "landings";
  state.pauseAt = state.mode === "flight" ? peakMoment() : null;
  paint();
}
for (const b of document.querySelectorAll<HTMLButtonElement>("#maps button")) b.addEventListener("click", () => pickMap(b.dataset.map as MapKind));

/** The user chose what colours the rocket: the film leaves it alone from here on. */
async function pickMap(map: MapKind) {
  state.filmMap = null;
  if (state.check || map === "look") return setMap(map);
  // Not worked out yet: do that now, and carry on from the same moment.
  const [t, film] = [state.clock, state.film];
  toast("Working out temperatures and stresses…", "info", 60000);
  await runCheck();
  if (!state.check) return;
  state.filmMap = null;
  setMap(map);
  if (state.mode === "flight") seek(t, film);
}

function applyMode(mode: Mode) {
  stage.invalidate(1200);
  const prev = state.mode;
  // Between the pad and the flight the camera jumps: fade across.
  if (prev !== mode && (prev === "flight" || mode === "flight")) stage.dissolve();
  state.mode = mode;
  for (const b of document.querySelectorAll<HTMLButtonElement>(".modes button[data-mode]")) b.setAttribute("aria-checked", String(b.dataset.mode === mode));
  if (prev === "flight" && mode !== "flight") {
    stopFlight();
    if (state.filmMap) setMap(state.filmMap);
    state.filmMap = null;
  }
  if (prev === "landings" && mode !== "landings") {
    stage.setLandings(null);
    stage.toHero();
  }
  if (mode !== "flight") {
    state.playing = false;
    state.clock = 0;
  }
  if (prev !== mode && mode === "flight") state.clock = 0;
  $("moment").hidden = true;
  const r = stage.rocket;
  if (!r) return;
  const sc = state.check?.scene ?? null;
  r.setXray(mode === "xray");
  tools.mode(mode);
  $("timeline").hidden = mode !== "flight";
  $("telemetry").hidden = mode !== "flight";
  // Cut open, the parts show what they are made of.
  stage.dress(mode !== "xray");
  screen();
  if (mode !== "flight") $("fps").hidden = true;
  $("maps").hidden = (!sc && mode !== "flight") || mode === "landings";
  $("dock").classList.toggle("compact", $("timeline").hidden);
  document.querySelector<HTMLElement>(".cams")!.hidden = mode !== "flight";
  $<HTMLInputElement>("scrub").value = "0";
  timeline.cursor(0);
  paint();
  updatePlayIcon();
  renderTelemetry(null);
  if (mode === "flight" && prev !== "flight") startFlight();
  if (mode === "landings" && prev !== "landings") startLandings();
}

let landingsFor: string | null = null;
let landingsData: Landings | null = null;

/** Fly the design many times and map where it lands. */
async function startLandings() {
  if (!state.ws) return;
  const sim = $<HTMLSelectElement>("sim").value;
  const index = sim === "" ? fastestSim() : Number(sim);
  if (index == null) {
    toast("This design has no flight to disperse. Add a motor in OpenRocket first.", "error");
    return;
  }
  // Same design and flight as last time: reuse the runs.
  const key = `${state.ws.path}|${index}|${state.ws.can_undo}|${JSON.stringify(state.ws.stability)}`;
  if (landingsFor !== key || !landingsData) {
    toast("Flying 100 flights with wind, rail and build spreads…", "info", 60000);
    const data = await call<Landings>("disperse", { sim: index, runs: 100 });
    $("toast").hidden = true;
    if (!data || state.mode !== "landings") return;
    landingsData = data;
    landingsFor = key;
  }
  stage.setLandings(landingsData, fieldRadius());
  landingLegend(landingsData);
}

/** Recovery field radius round the pad, m (remembered between sessions). */
function fieldRadius(): number {
  const v = Number(localStorage.getItem("nr.fieldRadius") ?? "300");
  return Number.isFinite(v) && v > 0 ? v : 300;
}

function landingLegend(d: Landings) {
  const l = $("legend");
  l.hidden = false;
  const m = (v: number) => fmt.m(v);
  const compass = (e: number, n: number) => {
    const deg = ((Math.atan2(e, n) * 180) / Math.PI + 360) % 360;
    return ["north", "north-east", "east", "south-east", "south", "south-west", "west", "north-west"][Math.round(deg / 45) % 8];
  };
  const field = fieldRadius();
  // The answer first: does it come down inside the field?
  const verdicts = d.bodies
    .map((b, i) => {
      const pts = d.points.filter((p) => p.body === b.body);
      const inside = pts.filter((p) => Math.hypot(p.east, p.north) <= field).length;
      const far = Math.max(0, ...pts.map((p) => Math.hypot(p.east, p.north)));
      const share = pts.length ? Math.round((100 * inside) / pts.length) : 0;
      const status = share >= 95 ? "pass" : share >= 80 ? "marginal" : "fail";
      return `<div class="land-row"><i style="background:${BODY_COLOURS[i % BODY_COLOURS.length]}"></i><div><b>${esc(b.body)}: ${inside} of ${pts.length} inside the field</b>
        <span class="land-tag" style="--c:${STATUS[status]}">${share} %</span><br>Lands ${m(b.mean_range)} ${compass(b.mean_east, b.mean_north)} of the pad on average, farthest ${m(far)}; 95 % within ${m(b.r95)} of the average.</div></div>`;
    })
    .join("");
  const apo = d.apogee ? `<p class="land-note">Apogee ${m(d.apogee.p05)} to ${m(d.apogee.p95)} (5 to 95 %), highest ${m(d.apogee.max)}: keep under the site's ceiling or waiver.</p>` : "";
  const hit = d.landing_velocity ? `<p class="land-note">Touchdown ${speed.num(d.landing_velocity.p05, 1)} to ${fmt.ms(d.landing_velocity.p95)} (5 to 95 %).</p>` : "";
  const assumed = d.assumed_spreads
    ? `<p class="land-note">Spreads are typical club-launch values we assumed (gusts, rail aim, mass, drag, impulse, parachutes), not from your file. Wind is the launch site's: set it with Launch site.</p>`
    : `<p class="land-note">Spreads from the file's Monte Carlo settings.</p>`;
  const failed = d.failed ? `<p class="land-note">${d.failed} runs failed and are left out.</p>` : "";
  // Collapsible, so the recovery areas behind it stay visible; the headline
  // (how many landings are inside the field) shows even when it's closed.
  const all = d.points.length;
  const inAll = d.points.filter((p) => Math.hypot(p.east, p.north) <= field).length;
  const open = localStorage.getItem("nr.landOpen") !== "0";
  l.innerHTML = `<details class="land" id="landBox"${open ? " open" : ""}><summary>Will it land in your field?<span class="land-head">${inAll} of ${all} landings inside</span></summary>
    <span class="land-sub">${d.runs} flights with gusts, rail aim and build spreads. Ellipses 1σ and 2σ.</span>
    <label class="land-field">Field radius round the pad <span class="unit-input"><input id="fieldR" type="number" min="10" step="10" value="${Math.round(dist.input(field))}"><span>${dist.unit()}</span></span></label>
    ${verdicts}${apo}${hit}${assumed}${failed}</details>`;
  $<HTMLDetailsElement>("landBox").addEventListener("toggle", (e) => localStorage.setItem("nr.landOpen", (e.target as HTMLDetailsElement).open ? "1" : "0"));
  $<HTMLInputElement>("fieldR").addEventListener("change", (e) => {
    const v = dist.fromInput(Number((e.target as HTMLInputElement).value));
    if (!(v > 0)) return;
    localStorage.setItem("nr.fieldRadius", String(v));
    stage.setLandings(d, v);
    landingLegend(d);
  });
}

/** The simulation the replay and plots follow. */
function currentSim(): number | null {
  const sim = $<HTMLSelectElement>("sim").value;
  return /^\d+$/.test(sim) ? Number(sim) : fastestSim();
}

async function showFlightData() {
  const sim = currentSim();
  if (sim == null || !state.ws) return;
  const s = state.ws.simulations[sim];
  await openFlightData($<HTMLDialogElement>("dataDialog"), `${state.ws.name}, ${s?.name ?? "flight"}`, {
    load: (imperial) => call<DataBranch[]>("flight_data", { sim, imperial }),
    imperial: () => unitSystem() === "imperial",
    save: async (name) => (await save({ defaultPath: name, filters: [{ name: "CSV", extensions: ["csv"] }] })) ?? null,
    exportCsv: async (branch, keys, path) => (await call("export_flight_csv", { sim, branch, keys, imperial: unitSystem() === "imperial", path })) !== null,
    toast: (m) => toast(m),
  });
}

async function startFlight() {
  if (!state.ws || !stage.rocket) return;
  if (!state.flight) {
    const sim = $<HTMLSelectElement>("sim").value;
    const index = sim === "" ? fastestSim() : Number(sim);
    if (index == null) {
      toast("This design has no flight to replay. Add a motor in OpenRocket first.", "error");
      return;
    }
    toast("Flying the design…", "info", 2500);
    state.flight = await call<Flight>("flight", { sim: index });
    if (!state.flight || !state.flight.branches.length) {
      toast("This simulation has no flight data, and the design has no motor to fly it with.", "error");
      state.flight = null;
      return;
    }
  }
  if (state.mode !== "flight" || !stage.rocket) return;
  const recovery = state.ws.geometry.parts.filter((p) => p.shape === "recovery");
  state.replay = new Replay(state.flight, stage, recovery, state.ws.launch);
  timeline.set(state.flight, state.replay.duration);
  title();
  state.clock = 0;
  restartDirector();
  state.filmMap = state.map;
  stage.startFollow(Math.max(...(state.flight.branches[0].columns.altitude ?? [100])));
  // Wait on the pad for Play.
  state.playing = false;
  rewind();
  renderInspector();
  updatePlayIcon();
}

function stopFlight() {
  state.held = false;
  $("moment").hidden = true;
  state.replay?.reset();
  state.replay = null;
  state.plots = null;
  queueMicrotask(renderInspector);
  stage.stopFollow();
  state.playing = false;
  stage.toHero();
}

function fastestSim(): number | null {
  const sims = state.ws?.simulations ?? [];
  if (!sims.length) return null;
  return sims.reduce((a, b) => ((b.max_mach ?? 0) > (a.max_mach ?? 0) ? b : a)).index;
}

function duration(): number {
  if (state.mode === "flight") return state.replay?.duration ?? 0;
  return state.check?.scene.flight_end ?? 0;
}

/** T−00:06.40, T+01:36.71. */
function missionClock(t: number): string {
  const s = Math.abs(t);
  return `T${t < 0 ? "−" : "+"}${String(Math.floor(s / 60)).padStart(2, "0")}:${(s % 60).toFixed(2).padStart(5, "0")}`;
}

/** 12345 as 12,345. */
const grouped = (n: string) => n.replace(/^(-?\d+)/, (d) => d.replace(/\B(?=(\d{3})+$)/g, ","));

/** The flight's highest point, m. */
let summit = 1;
/** Where a height stands on the ladder from the ground to the highest point, 0 to 1. */
const rung = (h: number) => Math.min(1, Math.max(0, h / summit));
/** The ladder's marks, at round heights, leaving room for the number on the present one. */
function ladder(now: number): number[] {
  const top = dist.input(summit);
  const step = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000, 50000].find((s) => top / s <= 7) ?? top;
  const out: number[] = [];
  for (let v = 0; v <= top; v += step) out.push(v / top);
  return out.filter((k) => k - rung(now) > 0.11 || k <= rung(now));
}

let lastTelemetry: Telemetry | null = null;
function renderTelemetry(t: Telemetry | null) {
  lastTelemetry = t;
  const el = $("telemetry");
  if (state.mode === "flight" && t) {
    // Over the full picture the scale and the names on the rocket carry the temperatures.
    const heat = state.map === "heat" && state.check && !document.body.classList.contains("cine");
    const g = Math.abs(t.acceleration) / 9.80665;
    const cell = (name: string, value: string) => `<div><span>${name}</span><b>${value}</b></div>`;
    el.innerHTML = `
      <div class="t-clock"><b id="tClock">${missionClock(state.clock)}</b><span>${esc(state.film != null && state.clock < 0 ? "On the pad" : t.phase)}</span><span class="pace">${esc(filmedBy())}</span></div>
      <div class="t-main">
        <div class="big"><span>Speed</span><b>${speed.num(t.speed)}<small>${speed.unit()}</small></b></div>
        <div class="big high"><span>Altitude</span><b>${grouped(dist.num(Math.max(0, t.altitude)))}<small>${dist.unit()}</small></b></div>
        ${cell("Mach", t.mach.toFixed(2))}
        ${Number.isFinite(g) ? cell("Acceleration", `${g.toFixed(1)}<small>g</small>`) : ""}
        ${heat ? cell("Hottest skin", hottest(t.time)) : ""}
        ${heat && Number.isFinite(t.air) ? cell("Outside air", fmt.cH(t.air)) : ""}
      </div>
      <div class="t-ladder">${ladder(Math.max(0, t.altitude)).map((k) => `<i style="bottom:${(k * 100).toFixed(2)}%"></i>`).join("")}<i class="now" style="bottom:${(rung(t.altitude) * 100).toFixed(2)}%"></i><b style="bottom:${(rung(t.altitude) * 100).toFixed(2)}%">${grouped(dist.num(Math.max(0, t.altitude)))}<small>${dist.unit()}</small></b></div>`;
  } else {
    el.innerHTML = "";
  }
}

function hottest(t: number | null): string {
  const k = hottestK(t);
  return k == null ? "–" : fmt.cH(k);
}

/** Hottest skin temperature anywhere at time `t` (peak when null), K. */
function hottestK(t: number | null): number | null {
  const sc = state.check?.scene;
  if (!sc) return null;
  let best = -Infinity;
  for (const p of sc.parts)
    for (const s of p.stations) {
      let v = s.peak;
      if (t != null && s.history.length) {
        const h = s.history;
        const i = h.findIndex((x) => x[0] >= t);
        v = i < 0 ? h[h.length - 1][1] : i === 0 ? h[0][1] : h[i - 1][1] + ((h[i][1] - h[i - 1][1]) * (t - h[i - 1][0])) / (h[i][0] - h[i - 1][0] || 1);
      }
      if (v > best) best = v;
    }
  return Number.isFinite(best) ? best : null;
}

function updatePlayIcon() {
  $("playIcon").setAttribute("d", state.playing ? "M6.5 4.5h4v15h-4zM13.5 4.5h4v15h-4z" : "M7 4.5v15l12-7.5z");
  $("play").setAttribute("aria-label", state.playing ? "Pause" : "Play");
}

interface Moment {
  time: number;
  title: string;
  detail: string;
}

/**
 * Where the director stops: the hottest moment for the heat map, the
 * moment of maximum dynamic pressure (the peak aerodynamic load, which
 * drives most structural stress) for the stress map.
 */
function peakMoment(): Moment | null {
  const f = state.flight?.branches[0];
  if (!f) return null;
  const t = f.columns.time ?? [];
  const p = f.columns.pressure ?? [];
  const m = f.columns.mach ?? [];
  const v = f.columns.speed ?? [];
  const air = f.columns.air ?? [];
  if (state.map === "stress") {
    let bi = -1;
    let bq = 0;
    for (let i = 0; i < t.length; i++) {
      // q = γ/2 · p · M² for air.
      const q = 0.7 * (p[i] ?? NaN) * (m[i] ?? 0) ** 2;
      if (q > bq) {
        bq = q;
        bi = i;
      }
    }
    if (bi < 0) return null;
    return { time: t[bi], title: "Max q", detail: `Peak aerodynamic load: ${pressure.num(bq)} ${pressure.unit()} dynamic pressure at Mach ${(m[bi] ?? 0).toFixed(2)}. The map shows the stress at this moment.` };
  }
  // Peak heating: the moment the air heats the skin hardest. Stagnation
  // heat flux goes as √ρ · V³ (Sutton–Graves), with ρ ∝ p / T. The skin's
  // own temperature keeps rising for a while after this as heat soaks in,
  // which is why its maximum can come much later, near apogee.
  let bi = -1;
  let bh = 0;
  for (let i = 0; i < t.length; i++) {
    const rho = (p[i] ?? NaN) / Math.max(150, air[i] ?? 288);
    const h = Math.sqrt(Math.max(0, rho)) * (v[i] ?? 0) ** 3;
    if (h > bh) {
      bh = h;
      bi = i;
    }
  }
  if (bi < 0) return null;
  const k = hottestK(t[bi]);
  const sk = state.check ? ` Hottest skin at this moment ${k == null ? "–" : fmt.c(k)}.` : " Run the check to see the heat map.";
  return { time: t[bi], title: "Peak heating", detail: `Fastest heating, at ${speed.num(v[bi] ?? 0)} ${speed.unit()} (Mach ${(m[bi] ?? 0).toFixed(2)}).${sk}` };
}

/** Time of apogee on the main branch, for the director's fast-forward. */
function apogeeTime(): number | null {
  const f = state.flight?.branches[0];
  const t = f?.columns.time ?? [];
  const h = f?.columns.altitude ?? [];
  let bi = -1;
  for (let i = 0; i < h.length; i++) if (bi < 0 || h[i] > h[bi]) bi = i;
  return bi < 0 ? null : t[bi];
}

function renderClock(t: number) {
  const fast = state.fastForward ? ` · ${state.fastForward.toFixed(0)}× to landing` : "";
  $("clock").textContent = t < 0 ? `T−${(-t).toFixed(1)} s` : `T+${t < 100 ? t.toFixed(1) : t.toFixed(0)} s${fast}`;
}

function showMoment(m: Moment | null) {
  const el = $("moment");
  if (!m) {
    el.hidden = true;
    return;
  }
  el.hidden = false;
  el.innerHTML = `<div><b>${esc(m.title)}</b><span>T+${m.time.toFixed(2)} s. ${esc(m.detail)} Drag to look around.</span></div><button class="primary" id="resume">Resume</button>`;
  $("resume").addEventListener("click", resume);
}

function resume() {
  state.held = false;
  stage.director.hold = false;
  stage.director.free = false;
  $("moment").hidden = true;
  state.pauseAt = null; // stop once per run
  state.playing = true;
  updatePlayIcon();
  stage.invalidate();
}

function seek(t: number, film?: number | null) {
  const reel = state.mode === "flight" && stage.camMode === "cinematic" ? state.replay?.reel : undefined;
  state.film = reel ? film ?? reel.find(t) : null;
  const f = reel && state.film != null ? reel.at(state.film) : null;
  stage.setFrame(f);
  state.clock = t;
  $<HTMLInputElement>("scrub").value = String(timeline.place(t) * 1000);
  timeline.cursor(Math.max(0, t));
  renderClock(t);
  if (state.mode === "flight" && state.replay) {
    if (f && state.filmMap && state.check) {
      // The colours sweep over the rocket as the chase camera comes up beside it.
      const map = f.shot.name === "chase" && f.u > 0.4 ? (state.filmMap === "look" ? "heat" : state.filmMap) : "look";
      if (map !== state.map) {
        setMap(map);
        // A cut to another shot shows the paint at once.
        if (f.shot.name !== "chase") stage.rocket?.settle();
      }
    }
    const tel = state.replay.seek(t);
    results.seek(Math.max(0, t));
    renderTelemetry(tel);
    results.hushed = f?.shot.name === "chase" && f.u < 0.62;
    captions(f);
    state.plots?.cursor(Math.max(0, t));
  }
}

/** Back to the first frame: of the film, or of the flight. */
function rewind() {
  const reel = stage.camMode === "cinematic" ? state.replay?.reel : undefined;
  if (reel) seek(reel.at(0).time, 0);
  else seek(0);
}

const CAMERA_NAMES: Record<CamMode, string> = { cinematic: "Chase", director: "Director", range: "Ground", chase: "Chase", onboard: "Onboard", side: "Side", free: "Free" };
const smoothly = (a: number, b: number, x: number) => {
  const k = Math.min(1, Math.max(0, (x - a) / (b - a)));
  return k * k * (3 - 2 * k);
};

/** How strongly each layer of words shows at a frame of the film: the title over the pad, the readings in flight, the results at the end. */
function layers(f: Frame | null): { title: number; readings: number; summary: number } {
  if (!f) return { title: 0, readings: 1, summary: 0 };
  switch (f.shot.name) {
    case "stand": return { title: 0, readings: 0, summary: 0 };
    case "wide": return { title: smoothly(0.05, 0.22, f.u) * (1 - smoothly(0.88, 0.99, f.u)), readings: 0, summary: 0 };
    case "liftoff": return { title: 0, readings: smoothly(0, 0.07, f.u), summary: 0 };
    case "landing": return { title: 0, readings: 1 - smoothly(0.5, 0.58, f.u), summary: smoothly(0.6, 0.72, f.u) };
    default: return { title: 0, readings: 1, summary: 0 };
  }
}

/** How fast the picture runs against the flight, in words. */
function pace(f: Frame | null): string {
  const r = f ? (f.shot.to - f.shot.from) / f.shot.seconds : state.fastForward || state.rate;
  return Math.abs(r - 1) < 0.01 ? "" : `${Number(r.toPrecision(2))}× speed`;
}

/** Everything written over the picture except the numbers themselves. */
function captions(f: Frame | null) {
  const k = layers(f);
  const show = (id: string, v: number) => {
    const el = $(id);
    el.hidden = v <= 0.002;
    el.style.opacity = v.toFixed(3);
  };
  show("cineTitle", k.title);
  show("cineSum", k.summary);
  $("telemetry").style.opacity = k.readings.toFixed(3);
  document.body.classList.toggle("titled", k.title + k.summary > 0.002);
}

/** Which camera shows the flight now, and how fast. */
function filmedBy(): string {
  const f = state.film != null ? state.replay?.reel.at(state.film) ?? null : null;
  return [f ? f.shot.camera : CAMERA_NAMES[stage.camMode], pace(f)].filter(Boolean).join(", ");
}

/** The rocket's name over the pad, and what the flight came to, for the end. */
let endings: [string, string, string][] = [];
let subtitle = "";
function title() {
  const [ws, b] = [state.ws, state.flight?.branches[0]];
  if (!ws || !b) return;
  const c = b.columns;
  const top = (v?: number[] | null) => Math.max(0, ...(v ?? []).filter(Number.isFinite));
  const at = (t: number, v?: number[] | null) => {
    const i = (c.time ?? []).findIndex((x) => x >= t);
    return v?.[i < 0 ? v.length - 1 : i] ?? NaN;
  };
  const outs = b.events.filter((e) => e.kind.replace(/_/g, "").toLowerCase() === "recoverydevicedeployment").map((e) => e.time);
  const end = c.time?.at(-1) ?? 0;
  summit = Math.max(1, top(c.altitude));
  const main = Math.max(...outs);
  subtitle = [ws.geometry.motors[0]?.name, `${dist.num(ws.length, 2)} ${dist.unit()}`, "Black Rock Desert"].filter(Boolean).join(", ");
  endings = [
    ["Highest point", grouped(dist.num(top(c.altitude))), dist.unit()],
    ["Top speed", `Mach ${top(c.mach).toFixed(2)}`, ""],
    ...(outs.length ? [[outs.length > 1 ? "Main opened at" : "Parachute out at", speed.num(at(main, c.speed)), speed.unit()] as [string, string, string]] : []),
    ["Landed at", speed.num(at(end - 0.05, c.speed), 1), speed.unit()],
  ];
  $("cineTitle").innerHTML = `<b>${esc(ws.name || ws.file_name)}</b><span>${esc(subtitle)}</span>`;
  const [first, ...rest] = endings;
  $("cineSum").innerHTML = `<div class="top"><span>${first[0]}</span><b>${first[1]}<small>${first[2]}</small></b></div><div class="rest">${rest.map(([n, v, u]) => `<span>${n}</span><b>${v}<small>${u}</small></b>`).join("")}</div>`;
}

stage.onView = () => state.replay?.face();

stage.onFrame = (now) => {
  const dt = state.lastFrame ? Math.min(0.1, (now - state.lastFrame) / 1000) : 0;
  state.lastFrame = now;
  if (!state.playing) return false;
  const d = duration();
  if (d <= 0) return false;
  const reel = state.mode === "flight" && stage.camMode === "cinematic" ? state.replay?.reel : undefined;
  if (reel) {
    // The film keeps its own time; from between two shots the flight runs on into the next.
    let at = state.film;
    if (at != null) at += dt;
    else {
      const t = state.clock + dt * state.rate;
      const next = reel.next(state.clock);
      if (next == null || t < reel.at(next).time) {
        if (t >= d) {
          state.playing = false;
          updatePlayIcon();
        }
        seek(Math.min(d, t), null);
        return true;
      }
      at = next;
    }
    if (at >= reel.length) {
      at = reel.length;
      state.playing = false;
      updatePlayIcon();
      wake();
    }
    seek(reel.at(at).time, at);
    return true;
  }
  let rate = state.rate;
  const pause = state.mode === "flight" && stage.camMode === "director" ? state.pauseAt : null;
  if (pause && state.clock < pause.time) {
    // Slow down over the last stretch before the moment (about 1.5 s of
    // screen time at full speed), and ease the camera in.
    const left = (pause.time - state.clock) / state.rate;
    const s = Math.min(1, left / 1.5);
    rate = state.rate * Math.max(0.06, s * s);
    stage.director.close = 1 - s;
    // The temperatures sweep over the rocket while it slows, so the change itself can be seen.
    if (s < 0.55 && state.check && pause.title === "Peak heating" && state.map === "look") setMap("heat");
  }
  // Director: once past apogee, run the descent quickly (about 8 s of
  // screen time to landing) unless the user picked a faster rate.
  state.fastForward = 0;
  if (state.mode === "flight" && stage.camMode === "director" && !state.held) {
    const apo = apogeeTime();
    if (apo != null && state.clock > apo + 1) {
      const ff = Math.max(state.rate, (d - apo) / 8);
      if (ff > state.rate * 1.5) {
        rate = ff;
        state.fastForward = ff;
      }
    }
  }
  let t = state.clock + dt * rate;
  if (pause && state.clock < pause.time && t >= pause.time) {
    t = pause.time;
    state.playing = false;
    state.held = true;
    stage.director.hold = true;
    updatePlayIcon();
    if (state.check && pause.title === "Peak heating" && state.map === "look") setMap("heat");
    showMoment(pause);
  }
  if (t >= d) {
    t = d;
    state.playing = false;
    updatePlayIcon();
  }
  if (state.clock <= 0.02 && t > 0.02) state.liftWall = now;
  // The director watches the lift-off from the ground for about a second,
  // then flies up into the chase over about 2 s (faster than the rocket, so
  // it catches up), and always arrives before the moment it stops at.
  if (state.liftWall) {
    const byWall = Math.max(0, (now - state.liftWall - 1100) / 2000);
    const byMoment = pause ? Math.max(0, (t - pause.time * 0.25) / Math.max(0.1, pause.time * 0.6)) : 0;
    stage.director.blend = Math.min(1, Math.max(byWall, byMoment));
  }
  seek(t);
  return true;
};

function restartDirector() {
  stage.resetRate();
  state.liftWall = 0;
  state.held = false;
  stage.director.blend = 0;
  stage.director.close = 0;
  stage.director.hold = false;
  stage.director.free = false;
  state.pauseAt = peakMoment();
  $("moment").hidden = true;
}

$("play").addEventListener("click", () => {
  if (duration() <= 0) return;
  if (state.held) return resume();
  const over = state.film != null ? state.film >= (state.replay?.reel.length ?? 0) - 1e-3 : state.clock >= duration() - 1e-6;
  if (!state.playing && over) {
    restartDirector();
    rewind();
  }
  state.playing = !state.playing;
  wake();
  updatePlayIcon();
});
$("scrub").addEventListener("input", (e) => {
  if (state.held) {
    state.held = false;
    stage.director.hold = false;
    $("moment").hidden = true;
  }
  state.playing = false;
  updatePlayIcon();
  const k = Number((e.target as HTMLInputElement).value) / 1000;
  if (k <= 0) rewind();
  else seek(timeline.time(k));
});
$("rate").addEventListener("change", (e) => (state.rate = Number((e.target as HTMLSelectElement).value)));
for (const b of document.querySelectorAll<HTMLButtonElement>(".modes button[data-mode]")) {
  b.addEventListener("click", () => {
    if (b.disabled || b.dataset.mode === state.mode) return;
    applyMode(b.dataset.mode as Mode);
  });
}
const CAMS: CamMode[] = ["cinematic", "director", "range", "chase", "onboard", "side", "free"];

/** Keys for the tools beside the view. */
const TOOL_KEYS: Record<string, Parameters<ViewBar["use"]>[0]> = { f: "frame", e: "explode", i: "isolate", g: "through", x: "section", s: "studio", p: "probe", l: "path", k: "image", r: "film" };

/** Save the view as a picture, twice as sharp as the screen. */
async function savePicture() {
  const base = (state.ws?.name ?? "rocket").replace(/[\\/:*?"<>|]+/g, " ").trim() || "rocket";
  const png = await stage.picture(2);
  const path = await save({ defaultPath: `${base}.png`, filters: [{ name: "Picture", extensions: ["png"] }] });
  if (!path || !png) return;
  if (await saveMedia(/\.png$/i.test(path) ? path : `${path}.png`, png)) toast("Picture saved.");
}

const base64 = (b: Blob) =>
  new Promise<string>((done, fail) => {
    const r = new FileReader();
    r.onload = () => done(String(r.result).split(",", 2)[1]);
    r.onerror = () => fail(r.error);
    r.readAsDataURL(b);
  });

/** Write a picture or film to disk, large ones in pieces. */
async function saveMedia(path: string, blob: Blob): Promise<boolean> {
  const piece = 24 * 1024 * 1024; // a multiple of 3, so the pieces join up
  for (let at = 0; at < blob.size; at += piece) {
    if ((await call("save_media", { path, data: await base64(blob.slice(at, at + piece)), more: at > 0, last: at + piece >= blob.size })) === null) return false;
  }
  return true;
}

const FILM_SIZES: [string, number, number][] = [["Full HD, 1920 × 1080", 1920, 1080], ["1440p, 2560 × 1440", 2560, 1440], ["4K, 3840 × 2160", 3840, 2160], ["Upright for phones, 1080 × 1920", 1080, 1920]];

/** Choose what to film, then draw it frame by frame. */
async function filmDialog() {
  const f = state.flight;
  if (state.mode !== "flight" || !state.replay || !f) return;
  if (!(await canFilm())) {
    toast("This window can't write video files. The browser preview in Chrome can.", "error");
    return;
  }
  state.playing = false;
  updatePlayIcon();
  const events = f.branches.flatMap((b) => b.events.map((e) => e.time)).filter((t) => t > 0 && t < duration());
  const cuts: Record<string, { at: (t: number) => number; length: number }> = {
    highlights: highlights(duration(), events),
    climb: { at: (t) => Math.min(t, (apogeeTime() ?? duration()) + 4), length: Math.min(duration(), (apogeeTime() ?? duration()) + 4) },
    all: { at: (t) => t, length: duration() },
  };
  // A breath on the pad before, and on the ground after.
  const reel = state.replay.reel;
  for (const c of Object.values(cuts)) {
    const at = c.at;
    c.at = (t) => at(Math.max(0, t - 1.5));
    c.length += 3;
  }
  // The film as it plays on screen; it keeps its own time.
  cuts.reel = { at: (t) => Math.min(t, reel.length), length: reel.length + 1 };
  const secs = (v: number) => (v >= 90 ? `${Math.floor(v / 60)} min ${Math.round(v % 60)} s` : `${Math.round(v)} s`);
  const d = $<HTMLDialogElement>("filmDialog");
  const cam = ["director", "free"].includes(stage.camMode) ? "cinematic" : stage.camMode;
  const cams: [CamMode, string][] = [["cinematic", "Cinematic, cut together"], ["range", "Ground"], ["chase", "Chase"], ["onboard", "Onboard"], ["side", "Side"]];
  d.innerHTML = `<form method="dialog">
      <div class="mp-head"><h2>Make a film</h2></div>
      <div class="fields">
        <label for="fmWhat">Show</label><select id="fmWhat"><option value="reel">The flight film, ${secs(cuts.reel.length)}</option><option value="highlights">Highlights, ${secs(cuts.highlights.length)}</option><option value="climb">Lift-off to apogee, ${secs(cuts.climb.length)}</option><option value="all">Whole flight in real time, ${secs(cuts.all.length)}</option></select>
        <label for="fmCam">Camera</label><select id="fmCam">${cams.map(([k, n]) => `<option value="${k}" ${k === cam ? "selected" : ""}>${n}</option>`).join("")}</select>
        <label for="fmSize">Size</label><select id="fmSize">${FILM_SIZES.map(([n], i) => `<option value="${i}">${n}</option>`).join("")}</select>
        <label for="fmFps">Frames</label><select id="fmFps"><option value="60">60 a second</option><option value="30">30 a second</option></select>
      </div>
      <label class="switch"><input type="checkbox" id="fmRead" checked><span>Speed, altitude and time on the picture</span></label>
      <p class="sub small">Each frame is drawn at cinematic quality, so this takes longer than the film lasts. You can stop at any time. ${state.map === "look" ? "" : "The colours now on the rocket stay on."}</p>
      <div class="row-actions"><button value="go" class="primary">Start</button><button value="close" class="ghost">Cancel</button></div>
    </form>`;
  // The flight film is already cut from one camera to the next.
  const camRow = () => ($<HTMLSelectElement>("fmCam").disabled = $<HTMLSelectElement>("fmWhat").value === "reel");
  $("fmWhat").addEventListener("change", camRow);
  camRow();
  d.returnValue = "";
  d.showModal();
  await new Promise((done) => d.addEventListener("close", done, { once: true }));
  if (d.returnValue !== "go") return;
  const what = $<HTMLSelectElement>("fmWhat").value;
  const cut = cuts[what];
  const [, width, height] = FILM_SIZES[Number($<HTMLSelectElement>("fmSize").value)];
  const fps = Number($<HTMLSelectElement>("fmFps").value);
  await shoot({ width, height, fps, at: cut.at, length: cut.length, readings: $<HTMLInputElement>("fmRead").checked }, what === "reel" ? "cinematic" : ($<HTMLSelectElement>("fmCam").value as CamMode), what === "reel");
}

/** Whether the film being saved runs on the film's own time. */
let filmPaced = false;

async function shoot(plan: FilmPlan, cam: CamMode, paced = false) {
  const reel = paced ? state.replay?.reel : undefined;
  filmPaced = paced;
  const back = { cam: stage.camMode, clock: state.clock, quality: stage.quality };
  const bar = $("filmBar");
  let stop = false;
  bar.innerHTML = `<div class="film-meter"><i></i></div><span id="filmSay">Getting ready</span><button id="filmStop">Stop</button>`;
  bar.hidden = false;
  $("filmStop").addEventListener("click", () => (stop = true));
  document.body.classList.add("bare", "filming");
  let blob: Blob | null = null;
  try {
    stage.setQuality("cinematic", false);
    remake();
    setCam(cam);
    blob = await film(stage, plan, {
      seek: (t) => (reel ? seek(reel.at(t).time, t) : seek(t)),
      overlay: (ctx, w, h) => filmReadings(ctx, w, h),
      cancelled: () => stop,
      progress: (done, total, each) => {
        const left = ((total - done) * each) / 1000;
        bar.querySelector<HTMLElement>("i")!.style.width = `${(100 * done) / total}%`;
        $("filmSay").textContent = `Drawing frame ${done} of ${total}${done > 20 ? `, about ${left > 90 ? `${Math.round(left / 60)} min` : `${Math.max(1, Math.round(left))} s`} left` : ""}`;
      },
    });
  } catch (e) {
    toast(`The film could not be made: ${e instanceof Error ? e.message : String(e)}`, "error", 9000);
  } finally {
    document.body.classList.remove("bare", "filming");
    bar.hidden = true;
    stage.setQuality(back.quality, false);
    remake();
    setCam(back.cam);
    seek(back.clock);
  }
  if (!blob) return;
  const base = (state.ws?.name ?? "rocket").replace(/[\\/:*?"<>|]+/g, " ").trim() || "rocket";
  const path = await save({ defaultPath: `${base} flight.mp4`, filters: [{ name: "Film", extensions: ["mp4"] }] });
  if (path && (await saveMedia(/\.mp4$/i.test(path) ? path : `${path}.mp4`, blob))) toast(`Film saved, ${(blob.size / 1e6).toFixed(0)} MB.`);
}

/** Everything written over a frame of a saved film. */
function filmReadings(ctx: CanvasRenderingContext2D, w: number, h: number) {
  const t = lastTelemetry;
  const b = state.flight?.branches[0];
  if (!t || !b) return;
  const f = state.film != null && filmPaced ? state.replay?.reel.at(state.film) ?? null : null;
  const show = layers(f);
  const g = Math.abs(t.acceleration) / 9.80665;
  results.filmMarks(ctx, w, h, filmUnit(w, h), show.readings);
  drawWords(ctx, w, h, {
    clock: missionClock(state.clock), phase: state.clock < 0 ? "On the pad" : t.phase,
    camera: [f ? f.shot.camera : CAMERA_NAMES[stage.camMode], f ? pace(f) : ""].filter(Boolean).join(", "),
    readings: [["Speed", speed.num(t.speed), speed.unit()], ["Altitude", grouped(dist.num(Math.max(0, t.altitude))), dist.unit()], ["Mach", t.mach.toFixed(2), ""], ...(Number.isFinite(g) ? [["Acceleration", g.toFixed(1), "g"] as [string, string, string]] : [])],
    title: [state.ws?.name || state.ws?.file_name || "", subtitle], summary: endings, show,
    ladder: { now: rung(t.altitude), marks: ladder(Math.max(0, t.altitude)) },
  });
}

function setCam(cam: CamMode) {
  stage.setCamMode(cam);
  document.body.classList.toggle("on-film", cam === "cinematic");
  if (state.mode === "flight" && state.replay) seek(cam === "cinematic" ? state.clock : Math.max(0, state.clock));
  for (const b of document.querySelectorAll<HTMLButtonElement>(".cams button")) b.setAttribute("aria-checked", String(b.dataset.cam === cam));
}
for (const b of document.querySelectorAll<HTMLButtonElement>(".cams button")) {
  b.addEventListener("click", () => setCam(b.dataset.cam as CamMode));
}
/** Sun and sky for the launch's time of day and latitude, today. */
function applySky(path: string) {
  const c = loadClock(path);
  const { elevation, azimuth } = sunAngles(c.latitude, c.minutes, dayOfYear());
  stage.setSun(elevation, azimuth);
  if (state.ws) stage.setAir(state.ws.launch.altitude, windProfile(state.ws.launch)(3));
}

function launchTitle(ws: Workspace): string {
  const l = ws.launch;
  const air = l.temperature == null ? "standard-day air" : `${fmt.c(l.temperature)} air`;
  return `Launch site: ${fmt.m(l.altitude)} up, ${air}, ${fmt.ms(l.wind_speed)} wind, ${dist.num(l.rod_length, 1)} ${dist.unit()} rail at ${l.rod_angle}°`;
}

$("launchBtn").addEventListener("click", async () => {
  if (!state.ws?.editable) return;
  const path = state.ws.path;
  const res = await editLaunchSite($<HTMLDialogElement>("launchDialog"), state.ws.launch, loadClock(path), esc);
  if (!res) return;
  saveClock(path, res.clock);
  applySky(path);
  const site = res.site;
  await applyEdit("set_launch_site", { site });
  state.flight = null;
  toast("Launch site set. Flights are flown again with it.");
  if (state.check) await runCheck();
});

let lastSim = "";
$("sim").addEventListener("change", async () => {
  const sel = $<HTMLSelectElement>("sim");
  if (sel.value === "import") {
    sel.value = lastSim;
    await importFlightCsv();
    return;
  }
  if (sel.value === "manage") {
    sel.value = lastSim;
    if (state.ws) {
      manageFlights($<HTMLDialogElement>("flightsDialog"), state.ws, (cmd, args) => call<Workspace>(cmd, args), (cmd, args) => invoke<Workspace>(cmd, args), esc, (ws) => {
        if (state.check) state.stale = true;
        state.flight = null;
        setWorkspace(ws, false);
      });
    }
    return;
  }
  lastSim = sel.value;
  state.flight = null;
  renderInspector();
  if (state.mode === "flight") {
    applyMode("model");
    applyMode("flight");
  }
});

// ---------- room for the 3D view ----------

/** Fold a side panel away, or bring it back; remembered between sessions. */
function fold(side: "left" | "right", away = !document.body.classList.contains(`no-${side}`)) {
  document.body.classList.toggle(`no-${side}`, away);
  localStorage.setItem(`nr.fold.${side}`, away ? "1" : "");
}
for (const side of ["left", "right"] as const) if (localStorage.getItem(`nr.fold.${side}`)) fold(side, true);
$("foldLeft").addEventListener("click", () => fold("left", true));
$("edgeLeft").addEventListener("click", () => fold("left", false));
$("edgeRight").addEventListener("click", () => fold("right", false));

/** The flight fills the window unless the user asked for the panels; remembered between sessions. */
function screen(full?: boolean) {
  if (full != null) localStorage.setItem("nr.flightPanels", full ? "" : "1");
  document.body.classList.toggle("cine", state.mode === "flight" && !localStorage.getItem("nr.flightPanels"));
  $("cineHead").hidden = state.mode !== "flight";
  document.body.classList.toggle("on-film", stage.camMode === "cinematic");
  document.querySelector<HTMLElement>('[data-map="look"]')!.textContent = state.mode === "flight" ? "Paint" : "Look";
  if (state.mode !== "flight") for (const id of ["cineTitle", "cineSum"]) $(id).hidden = true;
  results.wide = document.body.classList.contains("cine");
  wake();
}
$("cineOff").addEventListener("click", () => screen(false));

let asleep = 0;
/** Bring the controls back over the picture; they fade again while it plays. */
function wake() {
  document.body.classList.add("awake");
  clearTimeout(asleep);
  asleep = window.setTimeout(() => {
    if (state.playing && !document.querySelector(".dock:hover, .colouring > :hover, .viewbar:hover")) document.body.classList.remove("awake");
    else wake();
  }, 2600);
}
for (const e of ["pointermove", "pointerdown", "keydown"] as const) window.addEventListener(e, wake, { passive: true });

let awake = 0;
/** Nothing but the picture: every panel out of the way until Tab or Escape. */
function bare(on: boolean) {
  // In a flight the picture already has the window to itself: this shows or hides the panels round it.
  if (state.mode === "flight") return screen(on);
  document.body.classList.toggle("bare", on);
  $("showUi").hidden = !on;
  if (on) toast("Panels hidden. Press Tab to bring them back.", "info", 2200);
}
$("showUi").addEventListener("click", () => bare(false));
$("view").addEventListener("pointermove", () => {
  $("showUi").classList.add("awake");
  clearTimeout(awake);
  awake = window.setTimeout(() => $("showUi").classList.remove("awake"), 1600);
});

// ---------- commands and keys ----------

$("open").addEventListener("click", openDialog);

const materials = new MaterialsSheet(
  call,
  toast,
  {
    openToml: async () => {
      const p = await open({ multiple: false, directory: false, filters: [{ name: "Material", extensions: ["toml"] }] });
      return typeof p === "string" ? p : null;
    },
    saveToml: async (name) => (await save({ defaultPath: name, filters: [{ name: "Material", extensions: ["toml"] }] })) ?? null,
  },
  (lib) => {
    state.library = lib as MaterialInfo[];
    renderInspector();
  },
);
$("materialsBtn").addEventListener("click", () => (materials.isOpen ? materials.close() : materials.open(state.library)));
$("welcomeOpen").addEventListener("click", openDialog);
$("welcomeNew").addEventListener("click", newDesign);
$("new").addEventListener("click", newDesign);
$("save").addEventListener("click", () => saveDesign(false));
$("saveAs").addEventListener("click", () => saveDesign(true));
{
  const sel = $<HTMLSelectElement>("units");
  sel.value = unitSystem();
  sel.addEventListener("change", () => {
    setUnitSystem(sel.value as UnitSystem);
    renderInspector();
    paint();
    if (state.mode === "landings" && landingsData) landingLegend(landingsData);
  });
}
$("tplBtn").addEventListener("click", async () => {
  if (!state.ws) return;
  ($("exportMenu") as HTMLDetailsElement).open = false;
  const base = state.ws.name.replace(/[\\/:*?"<>|]+/g, " ").trim() || "rocket";
  const path = await save({ defaultPath: `${base} templates.html`, filters: [{ name: "Web page", extensions: ["html"] }] });
  if (!path) return;
  try {
    await invoke("export_templates", { path });
  } catch (e) {
    toast(String(e), "error", 7000);
    return;
  }
  toast("Templates saved. Open them in a browser and print at 100 %: check the 100 mm bar with a ruler.", "info", 7000);
});
$("stepBtn").addEventListener("click", async () => {
  if (!state.ws) return;
  ($("exportMenu") as HTMLDetailsElement).open = false;
  const base = state.ws.name.replace(/[\\/:*?"<>|]+/g, " ").trim() || "rocket";
  const path = await save({ defaultPath: `${base}.step`, filters: [{ name: "STEP 3D model", extensions: ["step", "stp"] }] });
  if (!path) return;
  const skipped = await call<string[]>("export_step", { path });
  if (skipped === null) return;
  toast(skipped.length ? `3D model saved. Not included (no solid shape): ${skipped.join(", ")}.` : "3D model saved.", "info", 6500);
});
$("rktBtn").addEventListener("click", async () => {
  if (!state.ws) return;
  ($("exportMenu") as HTMLDetailsElement).open = false;
  const base = state.ws.name.replace(/[\\/:*?"<>|]+/g, " ").trim() || "rocket";
  const path = await save({ defaultPath: `${base}.rkt`, filters: [{ name: "RockSim design", extensions: ["rkt"] }] });
  if (!path) return;
  const ws = await call<Workspace>("save_design", { path: /\.rkt$/i.test(path) ? path : `${path}.rkt` });
  if (ws) toast("RockSim copy saved. Your design stays open here as before.");
});
function showDrawing() {
  const ws = state.ws;
  if (!ws) return;
  openDrawing($<HTMLDialogElement>("drawDialog"), ws, async (svg) => {
    const base = ws.name.replace(/[\\/:*?"<>|]+/g, " ").trim() || "rocket";
    const path = await save({ defaultPath: `${base} drawing.svg`, filters: [{ name: "SVG drawing", extensions: ["svg"] }] });
    if (!path) return;
    if ((await call("save_svg", { path: /\.svg$/i.test(path) ? path : `${path}.svg`, svg })) !== null) toast("Drawing saved. It opens in a browser, Inkscape or most CAD tools.");
  });
}
$("drawBtn").addEventListener("click", () => {
  ($("exportMenu") as HTMLDetailsElement).open = false;
  showDrawing();
});
$("sheetBtn").addEventListener("click", async () => {
  if (!state.ws) return;
  ($("exportMenu") as HTMLDetailsElement).open = false;
  const base = state.ws.name.replace(/[\\/:*?"<>|]+/g, " ").trim() || "rocket";
  const path = await save({ defaultPath: `${base} data sheet.md`, filters: [{ name: "Markdown", extensions: ["md"] }] });
  if (!path) return;
  const checked = await call<boolean>("export_datasheet", { path });
  if (checked === null) return;
  toast(checked ? "Data sheet saved with the check results." : "Data sheet saved. Run the check first to include heating, stress and verdicts.");
});
$("undo").addEventListener("click", () => applyEdit("undo", {}));
$("redo").addEventListener("click", () => applyEdit("redo", {}));
$("run").addEventListener("click", runCheck);
{
  const sel = $<HTMLSelectElement>("graphics");
  const say = () => {
    const now = stage.tier[0].toUpperCase() + stage.tier.slice(1);
    $("graphicsNow").textContent = stage.quality === "auto"
      ? `Now ${now}. Picked for your graphics card and turned down if frames run slow.`
      : { low: "For older or built-in graphics. No fine shading.", medium: "Softer smoke, shading in corners.", high: "Sharper picture, fuller smoke and ground detail.", ultra: "Everything on, for strong graphics cards.", cinematic: "Drawn larger than the screen, for pictures and films. Expect it to run slowly." }[stage.quality];
  };
  sel.innerHTML = ["auto", ...TIERS].map((q) => `<option value="${q}">${q[0].toUpperCase() + q.slice(1)}</option>`).join("");
  sel.value = stage.quality;
  say();
  sel.addEventListener("change", () => {
    stage.dissolve();
    stage.setQuality(sel.value as QualityChoice);
    remake();
    say();
  });
  $("options").addEventListener("toggle", say);

  // The frame rate, for finding the setting that suits a computer. On from the start in the browser preview.
  const box = $<HTMLInputElement>("showFps");
  const saved = localStorage.getItem("nr.showFps");
  box.checked = saved == null ? import.meta.env.MODE === "ui-preview" : saved === "1";
  const out = $("fps");
  stage.onRate = (now, least) => {
    out.hidden = !box.checked || state.mode !== "flight";
    if (out.hidden) return;
    const name = stage.tier[0].toUpperCase() + stage.tier.slice(1);
    out.innerHTML = `<b>${Math.round(now)}</b> frames/s <span>lowest ${Math.round(least)}</span> <span>${stage.quality === "auto" ? `Auto: ${name}` : name}</span>`;
  };
  box.addEventListener("change", () => {
    localStorage.setItem("nr.showFps", box.checked ? "1" : "0");
    if (!box.checked) out.hidden = true;
  });
}

/** Make the rocket and any flight again at the new quality, at the same moment and from the same place. */
function remake() {
  const ws = state.ws;
  if (!ws) return;
  const flying = state.mode === "flight" ? state.replay : null;
  flying?.reset();
  placeRocket(ws, false);
  stage.rocket?.select(state.selected);
  stage.rocket?.setXray(state.mode === "xray");
  if (flying && state.flight) {
    state.replay = new Replay(state.flight, stage, ws.geometry.parts.filter((p) => p.shape === "recovery"), ws.launch);
    seek(state.clock);
  }
  paint();
}

$<HTMLDetailsElement>("options").addEventListener("toggle", async (e) => {
  if (!(e.target as HTMLDetailsElement).open) return;
  const p = await call<{ dir: string | null; files: string[]; python: string }>("plugins");
  if (!p) return;
  const where = p.dir ? `<code>${esc(p.dir)}</code>` : "the app's data folder";
  $("pluginInfo").innerHTML = p.files.length
    ? `Runs ${p.files.map((f) => `<b>${esc(f)}</b>`).join(", ")} from ${where} with ${esc(p.python)} after each check.`
    : `Put Python plugins in ${where} to add your own checks. See docs/plugins.md.`;
});
document.addEventListener("click", (e) => {
  const d = $<HTMLDetailsElement>("options");
  if (d.open && !d.contains(e.target as Node)) d.open = false;
});
document.addEventListener("keydown", (e) => {
  const typing = (e.target as HTMLElement).matches("input, select, textarea");
  if (document.body.classList.contains("filming")) return;
  const mod = e.ctrlKey || e.metaKey;
  const k = e.key.toLowerCase();
  if (mod && k === "n") {
    e.preventDefault();
    newDesign();
  } else if (mod && k === "o") {
    e.preventDefault();
    openDialog();
  } else if (mod && k === "s") {
    e.preventDefault();
    saveDesign(e.shiftKey);
  } else if (mod && k === "z" && !typing) {
    e.preventDefault();
    applyEdit(e.shiftKey ? "redo" : "undo", {});
  } else if (mod && e.key === "Enter") {
    e.preventDefault();
    runCheck();
  } else if (typing || materials.isOpen) {
    return;
  } else if (k === "m" && !mod) {
    materials.open(state.library);
  } else if (e.key === "Escape") {
    if (document.body.classList.contains("bare")) bare(false);
    else if (tools.back()) return;
    else select(null);
  } else if (e.key === "Tab" && document.activeElement === document.body) {
    e.preventDefault();
    bare(!document.body.classList.contains(state.mode === "flight" ? "cine" : "bare"));
  } else if (e.key === "[") {
    fold("left");
  } else if (e.key === "]") {
    fold("right");
  } else if (["1", "2", "3", "4"].includes(e.key) && !$("maps").hidden) {
    void pickMap((["look", "heat", "stress", "verdict"] as const)[Number(e.key) - 1]);
  } else if (!mod && !e.altKey && state.ws && k in TOOL_KEYS) {
    tools.use(TOOL_KEYS[k]);
  } else if (k === "c" && state.mode === "flight") {
    const i = CAMS.indexOf(stage.camMode);
    setCam(CAMS[(i + (e.shiftKey ? CAMS.length - 1 : 1)) % CAMS.length]);
  } else if (e.key === " " && state.mode === "flight") {
    e.preventDefault();
    $("play").click();
  }
});

// ---------- start ----------

(async () => {
  state.library = (await call<MaterialInfo[]>("library")) ?? [];
  const path = await call<string | null>("startup_file");
  if (path) await openPath(path);
})();
