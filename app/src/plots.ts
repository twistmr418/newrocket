import { dist, speed, temp, unitSystem } from "./units";
import type { Flight, FlightLog } from "./types";

/**
 * Flight plots: small multiples sharing one time axis, one measure each,
 * with the flight events as hairlines, a cursor that follows the replay,
 * a crosshair readout on hover and click-to-seek. A flight log, when
 * loaded, is drawn over the altitude plot (the one measure a baro logger
 * and the simulation share directly).
 */

export const SIM_COLOUR = "#d24a12";
export const LOG_COLOUR = "#2f6fd0";

interface Series {
  t: number[];
  v: number[];
  colour: string;
  name: string;
  dashed?: boolean;
}

interface Chart {
  key: string;
  title: string;
  unit: string;
  digits: number;
  series: Series[];
}

const W = 304;
const H = 84;
const PAD = { l: 40, r: 8, t: 6, b: 16 };

const EVENTS: Record<string, string> = {
  burnout: "Burn-out",
  apogee: "Apogee",
  recoverydevicedeployment: "Parachute",
  groundhit: "Landing",
};

const norm = (k: string) => k.replace(/_/g, "").toLowerCase();

function at(ts: number[], vs: number[], t: number): number | null {
  if (!ts.length || t < ts[0] || t > ts[ts.length - 1]) return null;
  let lo = 0;
  let hi = ts.length - 1;
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if (ts[mid] <= t) lo = mid;
    else hi = mid;
  }
  const k = (t - ts[lo]) / (ts[hi] - ts[lo] || 1);
  return vs[lo] + (vs[hi] - vs[lo]) * k;
}

/** Round tick values: 0 and two more, at 1/2/5 × 10ⁿ. */
function ticks(max: number, min: number): number[] {
  const span = max - min || 1;
  const raw = span / 2;
  const p = Math.pow(10, Math.floor(Math.log10(raw)));
  const step = [1, 2, 5, 10].map((m) => m * p).find((s) => s >= raw * 0.9) ?? raw;
  const out: number[] = [];
  for (let v = Math.ceil(min / step) * step; v <= max + 1e-9; v += step) out.push(v);
  return out;
}

const fmtTick = (v: number) => (Math.abs(v) >= 1000 ? `${(v / 1000).toFixed(v % 1000 ? 1 : 0)}k` : `${+v.toFixed(2)}`);

/** Which part of the flight the plots show. */
export type PlotSpan = "ascent" | "all" | "descent";

export class FlightPlots {
  private charts: Chart[] = [];
  private duration = 0;
  private apogee = 0;
  /** Shown time window, s. */
  private t0 = 0;
  private t1 = 0;
  private events: { t: number; label: string }[] = [];
  private host: HTMLElement | null = null;

  constructor(
    private flight: Flight,
    private log: FlightLog | null,
    private skin: ((t: number) => number | null) | null,
    private onSeek: (t: number) => void,
  ) {
    const main = flight.branches[0];
    const c = main.columns;
    const t = c.time ?? [];
    this.duration = t[t.length - 1] ?? 0;
    const sim = (k: string, name = "Simulated", f = 1): Series => ({ t, v: (c[k as keyof typeof c] ?? []).map((x: number) => x * f), colour: SIM_COLOUR, name });
    const ft = unitSystem() === "imperial" ? 3.280839895 : 1;
    const alt: Series[] = [sim("altitude", "Simulated", ft)];
    if (log) {
      alt.push({ t: log.time, v: log.altitude.map((x) => x * ft), colour: LOG_COLOUR, name: "Flight log", dashed: true });
      this.duration = Math.max(this.duration, log.time[log.time.length - 1] ?? 0);
    }
    this.charts = [
      { key: "altitude", title: "Altitude", unit: dist.unit(), digits: 0, series: alt },
      { key: "speed", title: "Speed", unit: speed.unit(), digits: 0, series: [sim("speed", "Simulated", ft)] },
      { key: "mach", title: "Mach", unit: "", digits: 2, series: [sim("mach")] },
      { key: "acceleration", title: "Acceleration", unit: ft === 1 ? "m/s²" : "ft/s²", digits: 0, series: [sim("acceleration", "Simulated", ft)] },
    ];
    if (skin) {
      const v = t.map((x) => { const k = skin(x); return k == null ? NaN : Number(temp.num(k + 273.15)); });
      this.charts.push({ key: "skin", title: "Hottest skin", unit: temp.unit(), digits: 0, series: [{ t, v, colour: SIM_COLOUR, name: "Simulated" }] });
    }
    for (const e of main.events) {
      const label = EVENTS[norm(e.kind)];
      if (label && !this.events.some((x) => Math.abs(x.t - e.time) < 0.05 && x.label === label)) this.events.push({ t: e.time, label });
    }
    const h = c.altitude ?? [];
    let ai = 0;
    for (let i = 1; i < h.length; i++) if (h[i] > h[ai]) ai = i;
    this.apogee = t[ai] ?? this.duration;
    this.span("all");
  }

  /**
   * Show the ascent (lift-off to a little past apogee, where burn-out and
   * peak speed are), the descent, or the whole flight.
   */
  span(s: PlotSpan) {
    const a = this.apogee || this.duration;
    if (s === "ascent") [this.t0, this.t1] = [0, Math.min(this.duration, a * 1.08 + 0.5)];
    else if (s === "descent") [this.t0, this.t1] = [Math.max(0, a - 1), this.duration];
    else [this.t0, this.t1] = [0, this.duration];
    if (this.t1 - this.t0 < 1e-6) this.t1 = this.t0 + 1;
  }

  private x(t: number) {
    return PAD.l + ((t - this.t0) / (this.t1 - this.t0)) * (W - PAD.l - PAD.r);
  }

  /** Markup for the charts; call `wire` once it is in the page. */
  html(): string {
    const legend = this.log
      ? `<div class="plot-legend"><span><i style="background:${SIM_COLOUR}"></i>Simulated</span><span><i class="dash" style="border-color:${LOG_COLOUR}"></i>Flight log</span></div>`
      : "";
    return `${legend}${this.charts.map((c) => this.chart(c)).join("")}`;
  }

  private chart(c: Chart): string {
    // Scale to what's in the window, so the ascent isn't squashed by the descent.
    const vals = c.series.flatMap((s) => s.v.filter((v, i) => Number.isFinite(v) && s.t[i] >= this.t0 && s.t[i] <= this.t1));
    if (!vals.length) return "";
    let lo = Math.min(0, ...vals);
    let hi = Math.max(...vals);
    if (hi === lo) hi = lo + 1;
    const tk = ticks(hi, lo);
    lo = Math.min(lo, tk[0]);
    hi = Math.max(hi, tk[tk.length - 1]);
    const y = (v: number) => PAD.t + (1 - (v - lo) / (hi - lo)) * (H - PAD.t - PAD.b);
    const paths = c.series
      .map((s) => {
        let d = "";
        let pen = false;
        // Up to ~400 points inside the window (plus one either side).
        let i0 = s.t.findIndex((x) => x >= this.t0);
        if (i0 < 0) return "";
        i0 = Math.max(0, i0 - 1);
        let i1 = s.t.length - 1;
        while (i1 > i0 && s.t[i1 - 1] > this.t1) i1--;
        const step = Math.max(1, Math.floor((i1 - i0) / 400));
        for (let i = i0; i <= i1; i += step) {
          const v = s.v[i];
          if (!Number.isFinite(v)) {
            pen = false;
            continue;
          }
          d += `${pen ? "L" : "M"}${this.x(s.t[i]).toFixed(1)},${y(v).toFixed(1)}`;
          pen = true;
        }
        return `<path d="${d}" fill="none" stroke="${s.colour}" stroke-width="2" stroke-linejoin="round" ${s.dashed ? 'stroke-dasharray="5 3"' : ""}/>`;
      })
      .join("");
    const grid = tk
      .map((v) => `<line x1="${PAD.l}" x2="${W - PAD.r}" y1="${y(v)}" y2="${y(v)}" class="grid"/><text x="${PAD.l - 6}" y="${y(v) + 3.5}" text-anchor="end" class="tick">${fmtTick(v)}</text>`)
      .join("");
    const ev = this.events
      .filter((e) => e.t >= this.t0 && e.t <= this.t1)
      .map((e) => `<line x1="${this.x(e.t)}" x2="${this.x(e.t)}" y1="${PAD.t}" y2="${H - PAD.b}" class="event"><title>${e.label}, T+${e.t.toFixed(1)} s</title></line>`)
      .join("");
    const isLast = c === this.charts[this.charts.length - 1];
    const xt = isLast
      ? ticks(this.t1, this.t0)
          .filter((v) => v >= this.t0 - 1e-9 && v <= this.t1 + 1e-9)
          .map((v) => `<text x="${this.x(v)}" y="${H - 3}" text-anchor="middle" class="tick">${fmtTick(v)}${v === 0 ? "" : ""}</text>`)
          .join("") + `<text x="${W - PAD.r}" y="${H - 3}" text-anchor="end" class="tick">s</text>`
      : "";
    return `<figure class="plot" data-key="${c.key}">
      <figcaption>${c.title}${c.unit ? ` <span>${c.unit}</span>` : ""}<b class="plot-value"></b></figcaption>
      <svg viewBox="0 0 ${W} ${H}" width="${W}" height="${H}" role="img" aria-label="${c.title} against time">
        <clipPath id="clip-${c.key}"><rect x="${PAD.l}" y="0" width="${W - PAD.l - PAD.r}" height="${H}"/></clipPath>
        ${grid}${ev}<g clip-path="url(#clip-${c.key})">${paths}</g>
        <line class="cursor" x1="${PAD.l}" x2="${PAD.l}" y1="${PAD.t}" y2="${H - PAD.b}"/>
        <line class="hair" x1="0" x2="0" y1="${PAD.t}" y2="${H - PAD.b}" visibility="hidden"/>
        ${xt}
        <rect class="hit" x="${PAD.l}" y="0" width="${W - PAD.l - PAD.r}" height="${H}" fill="transparent"/>
      </svg></figure>`;
  }

  /** Hook up hover readouts and click-to-seek inside `host`. */
  wire(host: HTMLElement) {
    this.host = host;
    for (const fig of host.querySelectorAll<HTMLElement>("figure.plot")) {
      const svg = fig.querySelector("svg")!;
      const time = (e: PointerEvent) => {
        const r = svg.getBoundingClientRect();
        const px = ((e.clientX - r.left) / r.width) * W;
        return Math.max(this.t0, Math.min(this.t1, this.t0 + ((px - PAD.l) / (W - PAD.l - PAD.r)) * (this.t1 - this.t0)));
      };
      svg.addEventListener("pointermove", (e) => this.hover(time(e)));
      svg.addEventListener("pointerleave", () => this.hover(null));
      svg.addEventListener("click", (e) => this.onSeek(time(e)));
    }
    this.cursor(0);
  }

  /** Readouts at `t` in every chart's caption, and a hairline at `t`. */
  private hover(t: number | null) {
    if (!this.host) return;
    for (const fig of this.host.querySelectorAll<HTMLElement>("figure.plot")) {
      const hair = fig.querySelector<SVGLineElement>(".hair")!;
      if (t == null) {
        hair.setAttribute("visibility", "hidden");
        this.readout(fig, this.cursorAt);
        continue;
      }
      hair.setAttribute("visibility", "visible");
      hair.setAttribute("x1", String(this.x(t)));
      hair.setAttribute("x2", String(this.x(t)));
      this.readout(fig, t);
    }
  }

  private cursorAt = 0;

  private readout(fig: HTMLElement, t: number) {
    const c = this.charts.find((x) => x.key === fig.dataset.key);
    if (!c) return;
    const out = fig.querySelector<HTMLElement>(".plot-value")!;
    const parts = c.series.map((s) => {
      const v = at(s.t, s.v, t);
      return v == null || !Number.isFinite(v) ? null : `${v.toFixed(c.digits)}${c.series.length > 1 ? (s.dashed ? " log" : " sim") : ""}`;
    });
    out.textContent = `T+${t.toFixed(1)} s  ${parts.filter(Boolean).join(" / ") || "–"}`;
  }

  /** Move the replay cursor to `t`. */
  cursor(t: number) {
    this.cursorAt = t;
    if (!this.host) return;
    for (const fig of this.host.querySelectorAll<HTMLElement>("figure.plot")) {
      const l = fig.querySelector<SVGLineElement>(".cursor")!;
      l.setAttribute("visibility", t >= this.t0 && t <= this.t1 ? "visible" : "hidden");
      l.setAttribute("x1", String(this.x(t)));
      l.setAttribute("x2", String(this.x(t)));
      if (fig.querySelector(".hair")?.getAttribute("visibility") !== "visible") this.readout(fig, t);
    }
  }
}
