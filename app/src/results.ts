import { filmFont } from "./filmhud";
import * as THREE from "three";
import { css, HEAT, STATUS, STRESS, TURBO } from "./ramps";
import type { Extreme, HeatQuantity, Pin, Rocket, StressQuantity } from "./rocket";
import type { Stage } from "./stage";
import type { SceneData } from "./types";
import { flux, len, stress, temp } from "./units";

export type MapKind = "look" | "heat" | "stress" | "verdict";
type Bend = "off" | "auto" | "true";

const VERDICTS: [string, string][] = [["pass", "Pass"], ["marginal", "Marginal"], ["fail", "Fail"], ["no_data", "No data"]];

/** How a quantity reads: its name, unit and numbers. */
interface Scale {
  name: string;
  unit: string;
  from: (v: number) => number;
  back: (v: number) => number;
}

const linear = (name: string, unit: string, from: (v: number) => number): Scale => {
  const [a, b] = [from(0), from(1)];
  return { name, unit, from, back: (v) => (v - a) / (b - a) };
};

/** Round steps that divide a span into about `n`. */
function ticks(lo: number, hi: number, n: number): number[] {
  const raw = (hi - lo) / n;
  if (!(raw > 0)) return [lo];
  const p = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map((k) => k * p).find((s) => s >= raw * 0.999)!;
  const out: number[] = [];
  for (let v = Math.ceil(lo / step - 1e-9) * step; v <= hi + step * 1e-6; v += step) out.push(Math.abs(v) < step * 1e-6 ? 0 : v);
  return out;
}

/** A number to about three significant figures, without exponents. */
export function short(v: number, span = Math.abs(v)): string {
  if (!Number.isFinite(v)) return "–";
  const d = span >= 100 ? 0 : span >= 10 ? 1 : span >= 1 ? 2 : 3;
  const s = v.toFixed(d);
  return (Number(s) === 0 ? "0" : s).replace("-", "−");
}

/** Round a magnification down to 1, 2 or 5 times a power of ten. */
function nice(v: number): number {
  if (v < 1) return 1;
  const p = 10 ** Math.floor(Math.log10(v));
  return (v / p >= 5 ? 5 : v / p >= 2 ? 2 : 1) * p;
}

interface Tag {
  box: HTMLElement;
  line: SVGLineElement;
  dot: SVGCircleElement;
  /** Its height above or below its point, px. */
  off: number | null;
  side: 1 | -1;
}

interface Probe {
  pin: Pin;
  tag: Tag;
  number: number;
  key: string;
  path: [number, number][];
}

/**
 * The analysis on the model: its scale, the highest and lowest points,
 * probes, contours, the solver's points and the bent shape. Every number is
 * read from the check's own results; nothing is drawn where it has none.
 */
export class Results {
  heat: HeatQuantity = "surface";
  stress: StressQuantity = "stress";
  private bands = false;
  private iso = false;
  private mesh = false;
  private bend: Bend = "off";
  private pins: Probe[] = [];
  private count = 0;
  private map: MapKind = "look";
  private scene: SceneData | null = null;
  private live = false;
  private t = 0;
  private ends: { min: Extreme | null; max: Extreme | null } = { min: null, max: null };
  private endTags: { min: Tag; max: Tag };
  private lastEnds = 0;
  private lastEye = new THREE.Vector3();
  private layer: HTMLElement;
  private svg: SVGSVGElement;
  /** The picture has the window to itself: the scale sits at the right edge and the tags are plain words. */
  set wide(on: boolean) {
    this.full = on;
    this.inset();
  }
  private full = false;
  /** Hold the tags back for now: the film is still moving in. */
  hushed = false;
  private named: Tag[] = [];
  private peaks: Extreme[] = [];
  /** Asks the page to show a part. */
  onPart: (index: number) => void = () => {};
  /** Redraw everything the map colours (a control changed). */
  onChange: () => void = () => {};
  selected: number | null = null;

  constructor(
    private stage: Stage,
    host: HTMLElement,
    private panel: HTMLElement,
    private nameOf: (index: number) => string,
  ) {
    this.layer = document.createElement("div");
    this.layer.className = "tags";
    this.layer.innerHTML = `<svg aria-hidden="true"></svg>`;
    this.svg = this.layer.querySelector("svg")!;
    host.append(this.layer);
    this.endTags = { max: this.tag("end max"), min: this.tag("end min") };
    this.named = [0, 1, 2].map(() => this.tag("named"));
    panel.addEventListener("click", (e) => this.click(e));
    this.layer.addEventListener("click", (e) => {
      const b = (e.target as HTMLElement).closest<HTMLElement>("[data-drop]");
      if (!b) return;
      this.drop(this.pins.find((p) => p.number === Number(b.dataset.drop)));
    });
  }

  private tag(kind: string): Tag {
    const box = document.createElement("div");
    box.className = `tag ${kind}`;
    box.hidden = true;
    this.layer.append(box);
    const ns = "http://www.w3.org/2000/svg";
    const line = document.createElementNS(ns, "line");
    const dot = document.createElementNS(ns, "circle");
    dot.setAttribute("r", "3");
    for (const el of [line, dot]) {
      el.setAttribute("class", kind);
      this.svg.append(el);
    }
    return { box, line, dot, off: null, side: 1 };
  }

  private get rocket(): Rocket | null {
    return this.stage.rocket;
  }

  /** What is painted on the rocket, in the user's units. */
  private get scale(): Scale {
    if (this.map === "heat") {
      if (this.heat === "flux") return linear("Heat flux into the skin", flux.unit(), flux.from);
      return linear(this.heat === "inner" ? "Inner wall temperature" : this.rocket?.cutaway ? "Temperature through the wall" : "Skin temperature", temp.unit(), (k) => (temp.unit() === "°F" ? ((k - 273.15) * 9) / 5 + 32 : k - 273.15));
    }
    if (this.stress === "share") return linear("Share of strength used", "%", (v) => v * 100);
    return linear(this.stress === "fe" ? "Stress, finite elements" : "Stress along the rocket", stress.unit(), stress.from);
  }

  private get numbers(): boolean {
    return this.scene != null && (this.map === "heat" || this.map === "stress");
  }

  /** Whether a click on the rocket can be read as a value. */
  get readable(): boolean {
    return this.numbers;
  }

  /** Paint a map. `t` is the flight time, or null for the whole flight's worst. */
  show(map: MapKind, scene: SceneData | null, t: number | null) {
    this.map = map;
    this.scene = scene;
    this.live = t != null;
    this.t = t ?? 0;
    if (this.stress === "fe" && !scene?.parts.some((p) => p.fe_map?.length)) this.stress = "stress";
    this.paint();
    this.build();
    this.lastEnds = 0;
    this.layer.classList.toggle("on", this.numbers);
    // The rocket sits in the middle of what the scale leaves free.
    this.inset();
  }
  private inset() {
    this.stage.setInset(this.numbers && !this.full ? this.panel.parentElement!.offsetWidth + 12 : 0);
  }

  /** Take the readings off the model and leave the panel to someone else. */
  pause() {
    this.scene = null;
    this.layer.classList.remove("on");
    this.stage.setInset(0);
  }

  /** The flight has moved on. */
  seek(t: number) {
    this.t = t;
    if (!this.scene || this.map === "look" || this.map === "verdict") return;
    this.paint();
    this.refresh();
  }

  private paint() {
    const r = this.rocket;
    if (!r) return;
    r.heatQuantity = this.heat;
    r.stressQuantity = this.stress;
    const u = r.style.uniforms;
    u.uBands.value = this.bands ? 10 : 0;
    u.uIso.value = this.iso ? 1 : 0;
    u.uMesh.value = this.mesh ? 1 : 0;
    r.colour(this.map === "look" || !this.scene ? "model" : this.map, this.scene, this.live ? this.t : null);
    this.bent = null;
    if (this.map === "stress" && this.scene) {
      const d = this.scene.deflection;
      this.bent = this.bend === "off" ? null : r.deform(this.scene, this.live ? this.t : this.worst, this.factor);
      if (this.bend === "off" || !d) r.deform(null, null, 0);
    } else r.deform(null, null, 0);
  }

  private bent: { real: number; note?: string } | null = null;

  /** When the airframe bends most, s. */
  private get worst(): number | null {
    const d = this.scene?.deflection;
    if (!d?.time.length) return null;
    let [best, at] = [-1, 0];
    d.w.forEach((row, i) => {
      const m = Math.max(...row.map(Math.abs));
      if (m > best) [best, at] = [m, i];
    });
    return d.time[at];
  }

  /** How many times larger than life the bend is drawn. One factor for the whole flight. */
  private get factor(): number {
    if (this.bend === "true") return 1;
    const [s, r] = [this.scene, this.rocket];
    if (!s?.deflection || !r) return 1;
    const body = Math.max(0, ...s.deflection.w.flat().map(Math.abs));
    let k = body > 0 ? (r.length * 0.05) / body : Infinity;
    for (const p of s.parts) {
      const tip = Math.max(0, ...(p.fin?.bent?.tip ?? []).filter(Number.isFinite));
      if (tip > 0) k = Math.min(k, (r.radius * 1.2) / tip);
    }
    return Number.isFinite(k) ? nice(k) : 1;
  }

  // ---------- the scale ----------

  private build() {
    const el = this.panel;
    if (this.map === "look" || !this.scene) {
      el.hidden = true;
      return;
    }
    el.hidden = false;
    el.classList.remove("wide");
    if (this.map === "verdict") {
      el.innerHTML = `<div class="row">${VERDICTS.map(([k, n]) => `<span><i style="background:${STATUS[k]}"></i>${n}</span>`).join("")}</div>`;
      return;
    }
    const heat = this.map === "heat";
    const s = this.scale;
    const has = (q: string) => this.scene!.parts.some((p) => (q === "fe" ? p.fe_map?.length : p.stations.some((t) => (q === "flux" ? t.flux : t.inner))));
    const pick = (list: [string, string, string][], now: string) =>
      `<div class="seg" role="radiogroup" aria-label="Result">${list.map(([k, n, tip]) => `<button role="radio" data-q="${k}" aria-checked="${k === now}" title="${tip}">${n}</button>`).join("")}</div>`;
    const list: [string, string, string][] = heat
      ? [["surface", "Skin", "Temperature at the outer face"], ...(has("inner") ? [["inner", "Inside", "Temperature at the inner face of the wall"] as [string, string, string]] : []), ...(has("flux") ? [["flux", "Heat flux", "Heat going into the skin; negative while it cools"] as [string, string, string]] : [])]
      : [["stress", "Stress", "Load along the rocket plus bending, at the outer face"], ["share", "Strength used", "Stress × factor of safety ÷ the part's strength, log scale"], ...(has("fe") ? [["fe", "FE model", "From the finite-element models: the highest stress over the flight"] as [string, string, string]] : [])];
    const on = (v: boolean) => `aria-pressed="${v}"`;
    el.innerHTML = `
      <div class="res-head"><b>${s.name}</b><span class="res-unit">${s.unit}</span></div>
      ${list.length > 1 ? pick(list, heat ? this.heat : this.stress) : ""}
      <div class="scale"><div class="ramp-v"></div><div class="marks"></div><div class="live"></div></div>
      <dl class="ends-list">
        <div><dt>Highest</dt><dd id="resMax"></dd></div>
        <div><dt>Lowest</dt><dd id="resMin"></dd></div>
        <div id="resSelRow" hidden><dt>Selected</dt><dd id="resSel"></dd></div>
      </dl>
      <div class="opts">
        <button data-o="bands" ${on(this.bands)} title="Ten flat colour bands instead of a smooth scale">Bands</button>
        <button data-o="iso" ${on(this.iso)} title="Lines of equal value">Contours</button>
        <button data-o="mesh" ${on(this.mesh)} title="Where the solver's own points are; the colours between them are interpolated">Solver grid</button>
      </div>
      ${heat ? "" : `<div class="bend"><span>Bent shape</span><div class="seg" role="radiogroup" aria-label="Bent shape">${(["off", "auto", "true"] as Bend[]).map((b) => `<button role="radio" data-b="${b}" aria-checked="${b === this.bend}" title="${b === "off" ? "Draw the rocket straight" : b === "true" ? "Bend drawn at its real size" : "Bend drawn larger than life so it can be seen"}">${b === "off" ? "Off" : b === "true" ? "Real" : `×${this.factorFor("auto")}`}</button>`).join("")}</div></div>`}
      <p class="res-note" id="resNote"></p>`;
    this.drawScale();
    this.refresh();
  }

  private factorFor(b: Bend): string {
    const was = this.bend;
    this.bend = b;
    const f = this.factor;
    this.bend = was;
    return f.toLocaleString("en");
  }

  private drawScale() {
    const sh = this.rocket?.shown;
    const ramp = this.map === "heat" ? HEAT : this.stress === "share" ? STRESS : TURBO;
    const bar = this.panel.querySelector<HTMLElement>(".ramp-v");
    const marks = this.panel.querySelector<HTMLElement>(".marks");
    if (!sh || !bar || !marks) return;
    bar.style.background = css(ramp, "0deg", this.bands ? 10 : 0);
    const s = this.scale;
    const [lo, hi] = [s.from(sh.lo), s.from(sh.hi)];
    const at = sh.log ? [1, 2, 5, 10, 20, 50, 100] : this.bands ? Array.from({ length: 11 }, (_, k) => lo + ((hi - lo) * k) / 10) : ticks(lo, hi, 6);
    const list = at.map((v) => ({ v, y: this.place(s.back(v)) }));
    if (!sh.log && !this.bands) {
      // The ends of the scale are always named; round marks too close to them give way.
      for (const v of [lo, hi]) {
        const y = this.place(s.back(v));
        for (let i = list.length - 1; i >= 0; i--) if (Math.abs(list[i].y - y) < 0.075) list.splice(i, 1);
        list.push({ v, y });
      }
    }
    const whole = list.every(({ v }) => Math.abs(v - Math.round(v)) < 1e-4);
    marks.innerHTML = list.map(({ v, y }) => `<span style="bottom:${(y * 100).toFixed(2)}%">${whole ? short(Math.round(v), 100) : short(v, Math.max(Math.abs(lo), Math.abs(hi)) / (this.bands ? 3 : 1))}</span>`).join("");
  }

  /** Where a value falls on the scale, 0 to 1. */
  private place(v: number): number {
    const sh = this.rocket!.shown!;
    const k = sh.log ? Math.log(Math.max(v, 1e-12) / sh.lo) / Math.log(sh.hi / sh.lo) : (v - sh.lo) / (sh.hi - sh.lo || 1);
    return Math.min(1, Math.max(0, k));
  }

  /** A value with its unit. */
  text(v: number): string {
    const s = this.scale;
    const q = s.from(v);
    const d = s.unit.startsWith("°") ? q.toFixed(0).replace("-", "−") : s.unit === "%" ? (q > 0 && q < 0.1 ? "<0.1" : q.toFixed(q < 10 ? 1 : 0)) : short(q);
    return `${d} ${s.unit}`;
  }

  /** Numbers that change as the flight plays. */
  private refresh() {
    const sh = this.rocket?.shown;
    if (!this.numbers || !sh) return;
    const q = (id: string) => this.panel.querySelector<HTMLElement>(`#${id}`)!;
    const set = (el: HTMLElement, html: string) => {
      if (el.dataset.h !== html) el.innerHTML = el.dataset.h = html;
    };
    const live = this.panel.querySelector<HTMLElement>(".live")!;
    set(live, [["max", sh.max], ["min", sh.min]].map(([k, v]) => (v == null ? "" : `<i class="${k}" style="bottom:${(this.place(v as number) * 100).toFixed(2)}%"></i>`)).join(""));
    const end = (e: Extreme | null, v: number | null) =>
      v == null ? "–" : `<b>${this.text(v)}</b>${e ? `<button class="link" data-part="${e.part}">${this.nameOf(e.part)}</button>` : ""}`;
    set(q("resMax"), end(this.ends.max, sh.max));
    set(q("resMin"), end(this.ends.min, sh.min));
    const span = this.selected != null ? this.rocket!.spanOf(this.selected) : null;
    q("resSelRow").hidden = this.selected == null;
    if (this.selected != null) set(q("resSel"), span ? `<b>${this.text(span[0]).replace(/ .*$/, "")} to ${this.text(span[1])}</b>` : `<span>No result</span>`);
    set(q("resNote"), this.note(sh.max != null));
  }

  private note(any: boolean): string {
    const f = this.scene?.fields?.structural;
    const parts: string[] = [];
    if (this.map === "heat") parts.push(this.live ? `At T+${this.t.toFixed(1)} s.` : "Highest over the flight at each point.");
    else if (this.stress === "fe") parts.push("Highest over the flight, from the finite-element models.");
    else if (this.live && !any) {
      const end = f?.time.at(-1);
      return end != null && this.t > end ? `Flight loads are worked out from lift-off to apogee (T+${end.toFixed(1)} s). There is no result after that.` : "No flight loads were worked out at this moment.";
    } else {
      parts.push(this.live ? `At T+${this.t.toFixed(1)} s.` : "Highest over the flight.");
      if (this.stress === "stress") parts.push(this.live ? "Squeezing is positive, pulling negative." : "Squeezing plus bending.");
      if (this.scene!.parts.some((p) => p.fin)) parts.push("Every fin is shown as the hardest-loaded one.");
      if (this.live && this.rocket?.cutaway) parts.push("Parts without a stress for each moment are grey.");
      if (this.stress === "share" && this.scene!.parts.some((p) => (p.stress || p.fin) && p.allowable == null)) parts.push("Grey parts have no strength on record at the temperature they reach.");
    }
    if (this.bend !== "off" && this.map === "stress") {
      const b = this.bent;
      const when = this.live ? "" : ` at T+${(this.worst ?? 0).toFixed(1)} s, when it bends most`;
      if (b && Number.isFinite(b.real)) parts.push(`Bends up to ${len.num(b.real) === "0.0" ? "<0.1" : len.num(b.real)} ${len.unit()}${when}${this.factor > 1 ? `, drawn ${this.factor.toLocaleString("en")} times larger` : ""}.`);
      else if (b?.note) parts.push(b.note);
    }
    return parts.join(" ");
  }

  private click(e: Event) {
    const b = (e.target as HTMLElement).closest<HTMLElement>("button");
    if (!b) return;
    if (b.dataset.part) return this.onPart(Number(b.dataset.part));
    if (b.dataset.q) {
      if (this.map === "heat") this.heat = b.dataset.q as HeatQuantity;
      else this.stress = b.dataset.q as StressQuantity;
    } else if (b.dataset.b) this.bend = b.dataset.b as Bend;
    else if (b.dataset.o) {
      const o = b.dataset.o as "bands" | "iso" | "mesh";
      this[o] = !this[o];
    } else return;
    const key = b.dataset.q ? `[data-q="${b.dataset.q}"]` : b.dataset.b ? `[data-b="${b.dataset.b}"]` : `[data-o="${b.dataset.o}"]`;
    this.onChange();
    this.panel.querySelector<HTMLElement>(key)?.focus({ preventScroll: true });
  }

  /** The scale and the named points for a film: `w` by `h` px, in units of `u`. */
  filmMarks(ctx: CanvasRenderingContext2D, w: number, h: number, u: number, strength: number) {
    const [r, sh] = [this.rocket, this.rocket?.shown];
    if (!r || !this.numbers || !sh || strength <= 0) return;
    const s = this.scale;
    const x = 56 * u;
    const [bw, bh] = [6 * u, 240 * u];
    const y = h * 0.5 - 255 * u;
    ctx.save();
    ctx.globalAlpha = strength;
    ctx.shadowColor = "rgba(0,0,0,.42)";
    ctx.shadowBlur = 7 * u;
    const ramp = this.map === "heat" ? HEAT : this.stress === "share" ? STRESS : TURBO;
    const g = ctx.createLinearGradient(0, y + bh, 0, y);
    for (const [k, c] of ramp) g.addColorStop(k, c);
    ctx.fillStyle = g;
    ctx.fillRect(x, y, bw, bh);
    ctx.fillStyle = "#fff";
    ctx.textAlign = "left";
    ctx.font = filmFont(17 * u);
    ctx.fillText(`${s.name}, ${s.unit}`, x, y - 20 * u);
    ctx.font = filmFont(15 * u);
    const [lo, hi] = [s.from(sh.lo), s.from(sh.hi)];
    for (const v of sh.log ? [1, 2, 5, 10, 20, 50, 100] : ticks(lo, hi, 6)) ctx.fillText(short(v, Math.max(Math.abs(lo), Math.abs(hi)) < 10 ? undefined : 100), x + 32 * u, y + bh * (1 - this.place(s.back(v))) + 5 * u);
    if (sh.max != null) {
      const k = y + bh * (1 - this.place(sh.max));
      ctx.beginPath();
      ctx.moveTo(x + bw + 4 * u, k);
      ctx.lineTo(x + bw + 13 * u, k - 5 * u);
      ctx.lineTo(x + bw + 13 * u, k + 5 * u);
      ctx.fill();
    }
    if (!this.hushed && this.large) {
      const eye = this.stage.camera.position;
      const spots = r.peaks(this.telling(), eye).flatMap((e) => {
        const p = r.worldOf(e.mesh, e.local)?.clone().project(this.stage.camera);
        return p && Math.abs(p.x) < 1 && Math.abs(p.y) < 1 && p.z < 1 ? [{ e, x: ((p.x + 1) / 2) * w, y: ((1 - p.y) / 2) * h }] : [];
      }).sort((a, b) => a.y - b.y);
      const mid = spots.reduce((a, p) => a + p.x, 0) / (spots.length || 1);
      let floor = 0;
      spots.forEach((p, i) => {
        let side = spots.length > 1 && Math.abs(p.x - mid) > 30 * u ? Math.sign(p.x - mid) : i % 2 ? -1 : 1;
        if (p.x + 300 * u > w - 260 * u) side = -1;
        else if (p.x < 420 * u) side = 1;
        const tx = p.x + side * 120 * u;
        const ty = Math.max(floor, p.y + (i === 0 ? 34 : -22) * u);
        floor = ty + 62 * u;
        ctx.strokeStyle = "rgba(255,255,255,.88)";
        ctx.lineWidth = 1.6 * u;
        ctx.beginPath();
        ctx.moveTo(p.x, p.y);
        ctx.lineTo(tx, ty);
        ctx.stroke();
        ctx.beginPath();
        ctx.arc(p.x, p.y, 4 * u, 0, Math.PI * 2);
        ctx.fill();
        ctx.textAlign = side > 0 ? "left" : "right";
        ctx.font = filmFont(16 * u);
        ctx.fillText(r.geo.parts.find((q) => q.index === p.e.part)?.name ?? "", tx + side * 10 * u, ty - u);
        ctx.font = filmFont(32 * u);
        ctx.fillText(this.text(p.e.value), tx + side * 10 * u, ty + 28 * u);
      });
    }
    ctx.restore();
  }

  // ---------- probes ----------

  /** Pin a probe where the rocket was clicked. */
  probe(hit: THREE.Intersection): boolean {
    const pin = this.rocket?.pin(hit);
    if (!pin || !this.numbers) return false;
    const number = ++this.count;
    this.pins.push({ pin, tag: this.tag("probe"), number, key: "", path: [] });
    if (this.pins.length > 8) this.drop(this.pins[0]);
    this.stage.invalidate();
    return true;
  }

  get probes(): number {
    return this.pins.length;
  }

  private drop(p?: Probe) {
    if (!p) return;
    p.tag.box.remove();
    p.tag.line.remove();
    p.tag.dot.remove();
    this.pins = this.pins.filter((q) => q !== p);
    this.stage.invalidate();
  }

  clearProbes() {
    for (const p of [...this.pins]) this.drop(p);
    this.count = 0;
  }

  /** A probe's reading through the flight, with where the replay is now. */
  private spark(p: Probe): string {
    const sh = this.rocket!.shown!;
    const key = `${this.map}/${this.heat}/${this.stress}/${sh.lo}/${sh.hi}`;
    if (p.key !== key) {
      p.key = key;
      p.path = this.rocket!.history(p.pin);
    }
    if (p.path.length < 3) return "";
    const [w, h] = [96, 22];
    const [t0, t1] = [p.path[0][0], p.path[p.path.length - 1][0]];
    let [lo, hi] = [Infinity, -Infinity];
    for (const [, v] of p.path) {
      lo = Math.min(lo, v);
      hi = Math.max(hi, v);
    }
    const x = (t: number) => ((t - t0) / (t1 - t0 || 1)) * w;
    const y = (v: number) => h - 2 - ((v - lo) / (hi - lo || 1)) * (h - 4);
    const line = p.path.map(([t, v], i) => `${i ? "L" : "M"}${x(t).toFixed(1)} ${y(v).toFixed(1)}`).join("");
    const now = this.live && this.t >= t0 && this.t <= t1 ? `<line x1="${x(this.t).toFixed(1)}" x2="${x(this.t).toFixed(1)}" y1="0" y2="${h}"/>` : "";
    return `<svg class="spark" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}"><path d="${line}"/>${now}</svg>`;
  }

  // ---------- tags on the model ----------

  /** The parts worth naming over a full-window picture: the nose, the fins, and the hottest or longest tube. */
  private telling(): number[] {
    const parts = this.rocket!.geo.parts;
    const tubes = parts.filter((p) => p.kind === "bodytube").sort((a, b) => b.length - a.length);
    const worst = this.ends.max?.part;
    const list = [parts.find((p) => p.kind === "nosecone")?.index, parts.find((p) => p.shape === "fins")?.index];
    list.push(worst != null && !list.includes(worst) ? worst : tubes[0]?.index);
    return list.filter((i): i is number => i != null);
  }

  /** Names and values beside the rocket, each on its own line of sight. */
  private callouts(put: { tag: Tag; x: number; y: number; behind: boolean }[], w: number, h: number) {
    const u = Math.min(h / 900, w / 1350);
    const boxes: [number, number, number, number][] = [];
    const mid = put.reduce((a, p) => a + p.x, 0) / (put.length || 1);
    put.sort((a, b) => a.y - b.y).forEach((p, i) => {
      const [bw, bh] = [p.tag.box.offsetWidth, p.tag.box.offsetHeight || 40];
      let side = put.length > 1 && Math.abs(p.x - mid) > 30 * u ? Math.sign(p.x - mid) : i % 2 ? -1 : 1;
      if (p.x + 130 * u + bw > w - 170 * u) side = -1;
      else if (p.x - 130 * u - bw < 40 * u) side = 1;
      const x = side > 0 ? p.x + 130 * u : p.x - 130 * u - bw;
      let y = p.y - bh / 2 + (i === 0 ? 34 : -22) * u;
      // The nearest height with room, below first.
      const [least, most] = [150 * u, h - 215 * u - bh];
      const free = (v: number) => boxes.every(([a, b, c, d]) => x >= c || x + bw <= a || v >= d + 6 || v + bh + 6 <= b);
      y = Math.min(most, Math.max(least, y));
      const near = [y, ...boxes.flatMap(([, b, , d]) => [d + 7, b - bh - 7])].filter((v) => v >= least && v <= most && free(v));
      if (near.length) y = near.reduce((a, v) => (Math.abs(v - y) < Math.abs(a - y) ? v : a));
      boxes.push([x, y, x + bw, y + bh]);
      p.tag.box.classList.toggle("left", side < 0);
      this.set(p, x, y, side > 0 ? -8 * u : bw + 8 * u, bh * 0.42);
    });
  }

  /** Whether the rocket is drawn large enough for its parts to be told apart. */
  private get large(): boolean {
    const [r, cam] = [this.rocket, this.stage.camera];
    if (!r) return false;
    const mid = new THREE.Vector3(0, r.length / 2, 0).applyMatrix4(r.group.matrixWorld);
    return r.length > 0.3 * 2 * Math.tan(THREE.MathUtils.degToRad(cam.fov / 2)) * cam.position.distanceTo(mid);
  }

  /** After each frame: put the tags where their points are drawn. */
  layout() {
    const r = this.rocket;
    if (!this.numbers || !r?.shown) {
      this.layer.classList.remove("on");
      return;
    }
    this.layer.classList.toggle("on", !this.hushed);
    const eye = this.stage.camera.position;
    const now = performance.now();
    if (now - this.lastEnds > 160 && (this.lastEnds === 0 || this.live || eye.distanceToSquared(this.lastEye) > 1e-6)) {
      this.lastEnds = now;
      this.lastEye.copy(eye);
      this.ends = r.extremes(eye);
      this.peaks = this.full && this.large ? r.peaks(this.telling(), eye) : [];
      this.refresh();
    }
    const w = this.stage.host.clientWidth;
    const h = this.stage.host.clientHeight;
    // Tags stay between the clock and the flight readings.
    const clock = document.querySelector<HTMLElement>("#telemetry:not([hidden]) .t-clock");
    const words = document.querySelector<HTMLElement>("#telemetry:not([hidden]) .t-main");
    const ceiling = this.full ? 60 : clock ? clock.offsetTop + clock.offsetHeight + 6 : 6;
    const foot = words && !this.full ? words.offsetTop : h;
    const put: { tag: Tag; x: number; y: number; behind: boolean }[] = [];
    // Tags sit to the side of the rocket as it is drawn.
    const base = this.stage.toScreen(new THREE.Vector3(0, 0, 0).applyMatrix4(r.group.matrixWorld));
    const top = this.stage.toScreen(new THREE.Vector3(0, r.length, 0).applyMatrix4(r.group.matrixWorld));
    const axis = base && top ? new THREE.Vector2(top.x - base.x, top.y - base.y) : new THREE.Vector2(0, -1);
    if (axis.lengthSq() < 1) axis.set(0, -1);
    axis.normalize();
    const add = (tag: Tag, spot: Extreme | Pin | null, html: string) => {
      const world = spot && r.worldOf(spot.mesh, spot.local);
      const s = world && spot.mesh.visible ? this.stage.toScreen(world) : null;
      const show = s != null && s.x > -20 && s.y > -20 && s.x < w + 20 && s.y < h + 20;
      tag.box.hidden = !show;
      tag.line.style.display = tag.dot.style.display = show ? "" : "none";
      if (!show || !s || !world || !spot) {
        tag.off = null;
        return;
      }
      if (tag.box.dataset.h !== html) tag.box.innerHTML = tag.box.dataset.h = html;
      const n = spot.normal.clone().transformDirection(spot.mesh.matrixWorld);
      put.push({ tag, x: s.x, y: s.y, behind: n.dot(eye.clone().sub(world)) < 0 });
    };
    const sh = r.shown;
    const flat = sh.max == null || sh.min == null || sh.max - sh.min < (sh.hi - sh.lo) * 1e-4;
    add(this.endTags.max, flat || this.full ? null : this.ends.max, `<em>Max</em> ${this.text(sh.max ?? 0)}`);
    add(this.endTags.min, flat || this.full ? null : this.ends.min, `<em>Min</em> ${this.text(sh.min ?? 0)}`);
    this.named.forEach((tag, i) => {
      const e = this.full ? this.peaks[i] : undefined;
      add(tag, e ?? null, e ? `<span>${this.nameOf(e.part)}</span><b>${this.text(e.value)}</b>` : "");
    });
    if (this.full) this.callouts(put.splice(0), w, h);
    for (const p of this.pins) {
      const v = r.read(p.pin);
      add(p.tag, p.pin, `<em>${p.number}</em> ${v == null ? "No result" : this.text(v)}<button data-drop="${p.number}" aria-label="Remove probe ${p.number}" title="Remove">×</button>${this.spark(p)}`);
    }
    // Beside an upright rocket, above and below one lying down; never over each other.
    const [x0, x1] = [this.panel.parentElement!.offsetWidth * Number(!this.panel.hidden) + 18, w - 62];
    if (Math.abs(axis.y) > 0.5) {
      for (const p of put) p.tag.side = p.x > x1 - 150 || (p.tag === this.endTags.min && p.x > x0 + 170) ? -1 : 1;
      for (const side of [1, -1]) {
        let floor = ceiling;
        for (const p of put.filter((q) => q.tag.side === side).sort((a, b) => a.y - b.y)) {
          const [bw, tall] = [p.tag.box.offsetWidth, p.tag.box.offsetHeight || 24];
          const y = Math.min(foot - tall - 6, Math.max(floor, p.y - 26 - tall / 2));
          floor = y + tall + 5;
          this.set(p, side > 0 ? p.x + 46 : p.x - 46 - bw, y, side > 0 ? 0 : bw, Math.min(12, tall / 2));
        }
      }
      return;
    }
    const taken: [number, number, number, number][] = [];
    for (const p of put.sort((a, b) => a.x - b.x)) {
      const [bw, tall] = [p.tag.box.offsetWidth, p.tag.box.offsetHeight || 24];
      const x = Math.max(x0, Math.min(x1 - bw, p.x + 14));
      const reach = r.radius * (h / (2 * Math.tan(THREE.MathUtils.degToRad(this.stage.camera.fov) / 2) * eye.distanceTo(this.stage.controls.target)));
      const free = (y: number) => y > ceiling && y + tall < foot - 6 && taken.every(([a, b, c, d]) => x + bw < a || x > c || y + tall < b || y > d);
      const up = p.tag === this.endTags.min ? 1 : -1;
      const tries = [0, 1, 2, 3].flatMap((k) => [up, -up].map((s) => (s < 0 ? p.y - reach - 30 - tall - k * 30 : p.y + reach + 30 + k * 30)));
      const y = tries.find(free) ?? tries[0];
      taken.push([x - 5, y - 5, x + bw + 5, y + tall + 5]);
      this.set(p, x, y, Math.min(Math.max(p.x - x, 0), bw), y < p.y ? tall : 0);
    }
  }

  /** Put a tag at (x, y), its line meeting it `lx`, `ly` in from its corner. */
  private set(p: { tag: Tag; x: number; y: number; behind: boolean }, x: number, y: number, lx: number, ly: number) {
    const t = p.tag;
    // Height eases to a new place; it follows the rocket's own movement at once.
    const off = y - p.y;
    t.off = t.off == null ? off : t.off + (off - t.off) * 0.3;
    if (Math.abs(off - t.off) > 0.5) this.stage.invalidate();
    y = p.y + t.off;
    t.box.style.transform = `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px)`;
    for (const el of [t.box, t.line, t.dot]) el.classList.toggle("behind", p.behind);
    for (const [k, v] of [["x1", p.x], ["y1", p.y], ["x2", x + lx], ["y2", y + ly]] as const) t.line.setAttribute(k, v.toFixed(1));
    t.dot.setAttribute("cx", p.x.toFixed(1));
    t.dot.setAttribute("cy", p.y.toFixed(1));
  }
}
