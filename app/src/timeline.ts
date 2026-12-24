import type { Flight } from "./types";

/**
 * The flight's timeline: its altitude over time drawn as the track, with its
 * events marked, the part flown so far filled, and the time under the pointer.
 */

const NAMES: [string, string][] = [
  ["burnout", "Burnout"],
  ["stageseparation", "Staging"],
  ["apogee", "Apogee"],
  ["recoverydevicedeployment", "Parachute"],
  ["groundhit", "Landing"],
];
const norm = (k: string) => k.replace(/_/g, "").toLowerCase();

export class Timeline {
  private svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  private flight: Flight | null = null;
  private span = 1;
  private now = 0;
  private hover: number | null = null;
  private w = 0;
  private readonly h = 44;
  /** Square-root time: the busy first seconds get room to be seen and grabbed. */
  private x = (t: number) => this.place(t) * this.w;

  /** Where a time is along the track, 0 to 1. */
  place(t: number): number {
    return Math.sqrt(Math.min(1, Math.max(0, t / this.span)));
  }
  /** The time at a place along the track. */
  time(k: number): number {
    return Math.min(1, Math.max(0, k)) ** 2 * this.span;
  }

  constructor(private host: HTMLElement) {
    host.append(this.svg);
    this.svg.setAttribute("aria-hidden", "true");
    new ResizeObserver(() => this.draw()).observe(host);
    host.addEventListener("pointermove", (e) => {
      const r = host.getBoundingClientRect();
      this.hover = this.time((e.clientX - r.left) / r.width);
      this.cursor(this.now);
    });
    host.addEventListener("pointerleave", () => {
      this.hover = null;
      this.cursor(this.now);
    });
  }

  set(flight: Flight | null, duration: number) {
    this.flight = flight;
    this.span = Math.max(1e-3, duration);
    this.draw();
  }

  private draw() {
    this.w = this.host.clientWidth;
    const f = this.flight?.branches[0];
    const [t, a] = [f?.columns.time ?? [], f?.columns.altitude ?? []];
    if (!f || !this.w || t.length < 2) {
      this.svg.innerHTML = "";
      return;
    }
    const top = Math.max(1, ...a.filter(Number.isFinite));
    const [y0, y1] = [this.h - 1, 13];
    const y = (v: number) => y0 - (Math.max(0, v) / top) * (y0 - y1);
    let line = "";
    let last = -9;
    t.forEach((s, i) => {
      const px = this.x(s);
      if (!Number.isFinite(a[i]) || (px - last < 0.7 && i < t.length - 1)) return;
      last = px;
      line += `${line ? "L" : "M"}${px.toFixed(1)} ${y(a[i]).toFixed(1)}`;
    });
    const area = `${line}L${last.toFixed(1)} ${y0}L0 ${y0}Z`;
    // Names where there is room for them; every event keeps its mark.
    let free = 0;
    const seen = new Set<string>();
    const out = f.events.filter((e) => norm(e.kind) === "recoverydevicedeployment").map((e) => e.time);
    const [drogue, main] = [Math.min(...out), Math.max(...out)];
    const evs = f.events
      .flatMap((e) => {
        const n = NAMES.find(([k]) => k === norm(e.kind));
        if (!n) return [];
        // Two parachutes have names of their own.
        const two = main > drogue + 1 && norm(e.kind) === "recoverydevicedeployment";
        return [{ t: e.time, name: two && e.time === main ? "Main" : two && e.time === drogue ? "Drogue" : n[1] }];
      })
      .sort((p, q) => p.t - q.t);
    this.marks = [...new Map(evs.map((e) => [e.name, e.t])).entries()].map(([name, t]) => [t, name]);
    const ticks = evs
      .map((e) => {
        const px = this.x(e.t);
        const key = `${e.name}${Math.round(px / 8)}`;
        if (seen.has(key)) return "";
        seen.add(key);
        const width = e.name.length * 5.7 + 6;
        const end = px + width > this.w;
        const start = end ? px - width : px;
        const show = start >= free;
        if (show) free = start + width + 4;
        return `<path class="ev" d="M${px.toFixed(1)} 13V${y0}"/>${show ? `<text class="ev-name" x="${(end ? px - 1 : px).toFixed(1)}" y="9" text-anchor="${end ? "end" : "start"}">${e.name}</text>` : ""}`;
      })
      .join("");
    this.svg.innerHTML = `<defs><clipPath id="flown"><rect x="0" y="0" width="0" height="${this.h}"/></clipPath></defs>
      <path class="base" d="M0 ${y0}H${this.w}"/><path class="area" d="${area}"/><path class="edge-line" d="${line}"/>
      <g clip-path="url(#flown)"><path class="area done" d="${area}"/><path class="edge-line done" d="${line}"/></g>${ticks}
      <path class="ghost-head" d="M0 13V${y0}" visibility="hidden"/><text class="ghost-time" y="24" visibility="hidden"></text>
      <path class="head" d="M0 12V${y0}"/><circle class="head-dot" cy="${y0}" r="5"/>`;
    this.cursor(this.now);
  }

  /** The flight's moments, for a saved film: time and name. */
  marks: [number, string][] = [];

  cursor(t: number) {
    this.now = t;
    const px = this.x(t);
    const q = <T extends Element>(s: string) => this.svg.querySelector<T>(s);
    q("#flown rect")?.setAttribute("width", px.toFixed(1));
    q(".head")?.setAttribute("transform", `translate(${px.toFixed(1)} 0)`);
    q(".head-dot")?.setAttribute("cx", px.toFixed(1));
    const [g, l] = [q(".ghost-head"), q(".ghost-time")];
    if (!g || !l) return;
    const on = this.hover != null;
    g.setAttribute("visibility", on ? "visible" : "hidden");
    l.setAttribute("visibility", on ? "visible" : "hidden");
    if (this.hover == null) return;
    const hx = this.x(this.hover);
    g.setAttribute("transform", `translate(${hx.toFixed(1)} 0)`);
    const right = hx > this.w - 52;
    l.setAttribute("x", (right ? hx - 5 : hx + 5).toFixed(1));
    l.setAttribute("text-anchor", right ? "end" : "start");
    l.textContent = `T+${this.hover.toFixed(1)} s`;
  }
}
