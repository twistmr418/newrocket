// Component analysis: each part's lift and the rocket's drag against Mach,
// in a dialog beside the design.

import { len } from "./units";

export interface PartAero {
  name: string;
  kind: string;
  cna: number;
  cp: number;
}
export interface MachPoint {
  mach: number;
  cna: number;
  cp: number;
  margin: number;
  cd_friction: number;
  cd_pressure: number;
  cd_base: number;
  cd: number;
}
export interface Analysis {
  reference_diameter: number;
  cg: number;
  mach: number;
  parts: PartAero[];
  sweep: MachPoint[];
}

const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

/** A small line chart of one measure against Mach, with a marker at `at`. */
function chart(title: string, unit: string, sweep: MachPoint[], series: { key: keyof MachPoint; name: string; cls: string }[], at: number): string {
  const W = 300, H = 150, L = 34, B = 22, T = 10, R = 8;
  const xs = sweep.map((p) => p.mach);
  const ys = series.flatMap((s) => sweep.map((p) => p[s.key] as number));
  const [x0, x1] = [Math.min(...xs), Math.max(...xs)];
  let [y0, y1] = [Math.min(0, ...ys), Math.max(...ys)];
  if (y1 - y0 < 1e-9) y1 = y0 + 1;
  // Round tick steps (1, 2 or 5 × a power of ten).
  const raw = (y1 - y0) / 4;
  const mag = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 5, 10].map((k) => k * mag).find((k) => k >= raw)!;
  y0 = Math.floor(y0 / step) * step;
  y1 = Math.ceil(y1 / step) * step;
  const x = (v: number) => L + ((v - x0) / (x1 - x0)) * (W - L - R);
  const y = (v: number) => H - B - ((v - y0) / (y1 - y0)) * (H - B - T);
  const ticks = (a: number, b: number, n: number) => Array.from({ length: n + 1 }, (_, i) => a + ((b - a) * i) / n);
  const grid = ticks(y0, y1, Math.round((y1 - y0) / step))
    .map((v) => `<path class="an-grid" d="M${L},${y(v).toFixed(1)}H${W - R}"/><text class="an-tick" x="${L - 4}" y="${(y(v) + 3).toFixed(1)}" text-anchor="end">${+v.toFixed(3)}</text>`)
    .join("");
  const xt = ticks(x0, x1, 4)
    .map((v) => `<text class="an-tick" x="${x(v).toFixed(1)}" y="${H - 6}" text-anchor="middle">${v.toFixed(1)}</text>`)
    .join("");
  const lines = series
    .map((s) => `<path class="an-line ${s.cls}" d="${sweep.map((p, i) => `${i ? "L" : "M"}${x(p.mach).toFixed(1)},${y(p[s.key] as number).toFixed(1)}`).join("")}"/>`)
    .join("");
  const key = series.length > 1 ? `<div class="an-key">${series.map((s) => `<span><i class="${s.cls}"></i>${s.name}</span>`).join("")}</div>` : "";
  return `<figure class="an-chart"><figcaption>${title}${unit ? ` <small>${unit}</small>` : ""}</figcaption>
    <svg viewBox="0 0 ${W} ${H}" role="img" aria-label="${esc(title)} against Mach">${grid}${xt}
      <path class="an-at" d="M${x(at).toFixed(1)},${T}V${H - B}"/>${lines}<text class="an-tick" x="${W - R}" y="${H - B - 4}" text-anchor="end">Mach</text></svg>${key}</figure>`;
}

/** Fills the dialog for a result; `onMach` asks for another Mach. */
export function renderAnalysis(d: HTMLDialogElement, a: Analysis, onMach: (m: number) => void) {
  const total = a.parts.reduce((s, p) => s + p.cna, 0);
  const cp = total ? a.parts.reduce((s, p) => s + p.cna * p.cp, 0) / total : 0;
  const rows = a.parts
    .map((p) => `<tr><th scope="row">${esc(p.name)}</th><td>${p.cna.toFixed(2)}</td><td>${((100 * p.cna) / (total || 1)).toFixed(0)} %</td><td>${len.num(p.cp)}</td></tr>`)
    .join("");
  const margin = a.reference_diameter ? (cp - a.cg) / a.reference_diameter : 0;
  d.innerHTML = `<form method="dialog" class="mp-head">
      <h2>Component analysis</h2>
      <p class="sub small">Each part's lift and where it acts, and the rocket's drag across Mach, from the same aerodynamics the flights use. Sea-level air, 0.5° angle of attack.</p>
    </form>
    <div class="step-body an-body">
      <label class="an-mach">At Mach <input id="anMach" type="range" min="0.05" max="2" step="0.05" value="${a.mach}"><b id="anMachV">${a.mach.toFixed(2)}</b></label>
      <table class="an-table"><thead><tr><th scope="col">Part</th><th scope="col">CN<sub>α</sub> /rad</th><th scope="col">Share</th><th scope="col">CP from tip, ${len.unit()}</th></tr></thead>
        <tbody>${rows}</tbody>
        <tfoot><tr><th scope="row">Rocket</th><td>${total.toFixed(2)}</td><td></td><td>${len.num(cp)}</td></tr></tfoot></table>
      <p class="sub small">CG ${len.num(a.cg)} ${len.unit()} from the tip at lift-off: stability margin ${margin.toFixed(2)} calibers at this Mach.</p>
      <div class="an-charts">
        ${chart("Drag coefficient", "", a.sweep, [
          { key: "cd", name: "Total", cls: "s-total" },
          { key: "cd_friction", name: "Friction", cls: "s-a" },
          { key: "cd_pressure", name: "Pressure", cls: "s-b" },
          { key: "cd_base", name: "Base", cls: "s-c" },
        ], a.mach)}
        ${chart("Stability margin", "calibers", a.sweep, [{ key: "margin", name: "Margin", cls: "s-total" }], a.mach)}
      </div>
    </div>
    <div class="step-actions"><span class="spacer"></span><button class="primary" id="anClose">Done</button></div>`;
  d.querySelector<HTMLButtonElement>("#anClose")!.addEventListener("click", () => d.close());
  const slider = d.querySelector<HTMLInputElement>("#anMach")!;
  slider.addEventListener("input", () => (d.querySelector("#anMachV")!.textContent = Number(slider.value).toFixed(2)));
  slider.addEventListener("change", () => onMach(Number(slider.value)));
}
