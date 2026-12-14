// Flight data: plot any recorded variable against time or another
// variable, and export chosen variables as CSV (OpenRocket's layout).
// Each variable gets its own chart on a shared x axis, so no chart has
// two y scales.

export interface Column {
  label: string;
  unit: string;
  values: (number | null)[];
}
export interface DataBranch {
  name: string;
  events: { time: number; kind: string }[];
  columns: Record<string, Column>;
}

const COLOURS = ["#f2551d", "#3b6ea8", "#7a8b33"];
const EVENTS: Record<string, string> = {
  launch: "Launch",
  liftoff: "Lift-off",
  launchrod: "Off the rail",
  burnout: "Burn-out",
  apogee: "Apogee",
  recoverydevicedeployment: "Parachute",
  stageseparation: "Staging",
  groundhit: "Landing",
};
const DEFAULT_Y = ["altitude", "velocity_total", "stability"];

const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
const name = (c: Column) => (c.unit ? `${c.label} (${c.unit})` : c.label);

function niceTicks(lo: number, hi: number, n = 4): number[] {
  const raw = (hi - lo) / n || 1;
  const mag = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 5, 10].map((k) => k * mag).find((k) => k >= raw)!;
  const out: number[] = [];
  for (let v = Math.ceil(lo / step) * step; v <= hi + step * 1e-6; v += step) out.push(+v.toPrecision(12));
  return out;
}
const tickText = (v: number) => (Math.abs(v) >= 10000 ? `${+(v / 1000).toFixed(1)}k` : `${+v.toPrecision(4)}`);

export interface ExploreHost {
  load(imperial: boolean): Promise<DataBranch[] | null>;
  imperial(): boolean;
  save(defaultName: string): Promise<string | null>;
  exportCsv(branch: number, keys: string[], path: string): Promise<boolean>;
  toast(msg: string): void;
}

export async function openFlightData(d: HTMLDialogElement, title: string, host: ExploreHost) {
  const branches = await host.load(host.imperial());
  if (!branches?.length) return;
  let bi = 0;
  let xKey = "time";
  let yKeys = DEFAULT_Y.filter((k) => branches[0].columns[k]);
  if (!yKeys.length) yKeys = Object.keys(branches[0].columns).filter((k) => k !== "time").slice(0, 1);

  const keysOf = (b: DataBranch) => Object.keys(b.columns).sort((a, c) => b.columns[a].label.localeCompare(b.columns[c].label));
  const options = (b: DataBranch, sel: string, none = false) =>
    (none ? `<option value="">None</option>` : "") + keysOf(b).map((k) => `<option value="${k}" ${k === sel ? "selected" : ""}>${esc(name(b.columns[k]))}</option>`).join("");

  const render = () => {
    const b = branches[bi];
    const charts = yKeys.map((k, i) => chart(b, xKey, k, COLOURS[i])).join("");
    d.innerHTML = `<form method="dialog" class="mp-head">
        <h2>Flight data</h2>
        <p class="sub small">${esc(title)}. Every variable the flight recorded. Each one gets its own chart against the same x axis. Hover a chart to read values.</p>
      </form>
      <div class="step-body fd-body">
        <div class="fd-pick">
          ${branches.length > 1 ? `<label>Part of the flight<select id="fdBranch">${branches.map((x, i) => `<option value="${i}" ${i === bi ? "selected" : ""}>${esc(x.name)}</option>`).join("")}</select></label>` : ""}
          <label>Across<select id="fdX">${options(b, xKey)}</select></label>
          ${[0, 1, 2].map((i) => `<label><span><i style="background:${COLOURS[i]}"></i>${i ? "And" : "Plot"}</span><select data-y="${i}">${options(b, yKeys[i] ?? "", i > 0)}</select></label>`).join("")}
        </div>
        <div class="fd-charts">${charts}</div>
        <details class="fd-export"><summary>Export as CSV</summary>
          <p class="sub small">Full time resolution, in the units chosen in Settings, laid out as OpenRocket exports it so spreadsheets and OpenRocket's tools read it.</p>
          <div class="fd-checks">${keysOf(b).filter((k) => k !== "time").map((k) => `<label><input type="checkbox" value="${k}" ${yKeys.includes(k) ? "checked" : ""}>${esc(name(b.columns[k]))}</label>`).join("")}</div>
          <div class="row-actions"><button class="ghost" id="fdAll">Select all</button><button class="primary" id="fdCsv">Export CSV…</button></div>
        </details>
      </div>
      <div class="step-actions"><span class="spacer"></span><button class="ghost" id="fdDone">Done</button></div>`;
    d.querySelector<HTMLSelectElement>("#fdBranch")?.addEventListener("change", (e) => {
      bi = Number((e.target as HTMLSelectElement).value);
      const nb = branches[bi];
      if (!nb.columns[xKey]) xKey = "time";
      yKeys = yKeys.filter((k) => nb.columns[k]);
      render();
    });
    d.querySelector<HTMLSelectElement>("#fdX")!.addEventListener("change", (e) => {
      xKey = (e.target as HTMLSelectElement).value;
      render();
    });
    for (const s of d.querySelectorAll<HTMLSelectElement>("select[data-y]")) {
      s.addEventListener("change", () => {
        const next = [...d.querySelectorAll<HTMLSelectElement>("select[data-y]")].map((x) => x.value).filter(Boolean);
        yKeys = [...new Set(next)];
        render();
      });
    }
    for (const svg of d.querySelectorAll<SVGSVGElement>("svg.fd-svg")) wireHover(svg, b, xKey);
    d.querySelector("#fdDone")!.addEventListener("click", () => d.close());
    d.querySelector("#fdAll")!.addEventListener("click", () => {
      for (const c of d.querySelectorAll<HTMLInputElement>(".fd-checks input")) c.checked = true;
    });
    d.querySelector("#fdCsv")!.addEventListener("click", async () => {
      const keys = [...d.querySelectorAll<HTMLInputElement>(".fd-checks input:checked")].map((c) => c.value);
      if (!keys.length) {
        host.toast("Tick at least one variable to export.");
        return;
      }
      const path = await host.save(`${title.replace(/[^\w .-]+/g, "_")}.csv`);
      if (!path) return;
      if (await host.exportCsv(bi, keys, path)) host.toast(`Saved ${keys.length} variable${keys.length > 1 ? "s" : ""} to ${path}`);
    });
  };
  render();
  if (!d.open) d.showModal();
}

const W = 640, H = 170, L = 52, R = 12, T = 12, B = 26;

function chart(b: DataBranch, xKey: string, yKey: string, colour: string): string {
  const xc = b.columns[xKey];
  const yc = b.columns[yKey];
  if (!xc || !yc) return "";
  const pts: [number, number][] = [];
  for (let i = 0; i < Math.min(xc.values.length, yc.values.length); i++) {
    const x = xc.values[i], y = yc.values[i];
    if (x != null && y != null) pts.push([x, y]);
  }
  if (pts.length < 2) return `<figure class="fd-chart"><figcaption>${esc(name(yc))}</figcaption><p class="sub small">No values recorded in this part of the flight.</p></figure>`;
  let [x0, x1] = [Math.min(...pts.map((p) => p[0])), Math.max(...pts.map((p) => p[0]))];
  let [y0, y1] = [Math.min(...pts.map((p) => p[1])), Math.max(...pts.map((p) => p[1]))];
  if (y0 > 0 && y0 < y1 * 0.5) y0 = 0;
  if (x0 > 0 && x0 < x1 * 0.5) x0 = 0;
  if (y1 - y0 < 1e-12) { y0 -= 1; y1 += 1; }
  if (x1 - x0 < 1e-12) x1 = x0 + 1;
  const yt = niceTicks(y0, y1);
  y0 = Math.min(y0, yt[0]);
  y1 = Math.max(y1, yt[yt.length - 1]);
  const xt = niceTicks(x0, x1, 6);
  const sx = (v: number) => L + ((v - x0) / (x1 - x0)) * (W - L - R);
  const sy = (v: number) => H - B - ((v - y0) / (y1 - y0)) * (H - B - T);
  const grid = yt.map((v) => `<path class="an-grid" d="M${L},${sy(v).toFixed(1)}H${W - R}"/><text class="an-tick" x="${L - 6}" y="${(sy(v) + 3).toFixed(1)}" text-anchor="end">${tickText(v)}</text>`).join("");
  const xticks = xt.filter((v) => v >= x0 && v <= x1).map((v) => `<text class="an-tick" x="${sx(v).toFixed(1)}" y="${H - 8}" text-anchor="middle">${tickText(v)}</text>`).join("");
  const events =
    xKey === "time"
      ? b.events
          .filter((e) => EVENTS[e.kind.replace(/_/g, "").toLowerCase()] && e.time >= x0 && e.time <= x1)
          .map((e) => `<path class="fd-event" d="M${sx(e.time).toFixed(1)},${T}V${H - B}"><title>${EVENTS[e.kind.replace(/_/g, "").toLowerCase()]} at ${e.time.toFixed(2)} s</title></path>`)
          .join("")
      : "";
  const line = pts.map((p, i) => `${i ? "L" : "M"}${sx(p[0]).toFixed(1)},${sy(p[1]).toFixed(1)}`).join("");
  const data = encodeURIComponent(JSON.stringify({ x0, x1, y0, y1, yKey, colour }));
  return `<figure class="fd-chart"><figcaption>${esc(yc.label)}${yc.unit ? ` <small>${esc(yc.unit)}</small>` : ""}</figcaption>
    <svg class="fd-svg" viewBox="0 0 ${W} ${H}" data-c="${data}" role="img" aria-label="${esc(yc.label)} against ${esc(xc.label)}">
      ${grid}${xticks}${events}
      <path class="fd-line" d="${line}" style="stroke:${colour}"/>
      <g class="fd-hover" style="display:none"><path class="fd-cross" d=""/><circle r="4.5" style="fill:${colour}"/></g>
      <text class="an-tick fd-xlabel" x="${W - R}" y="${H - 8}" text-anchor="end"></text>
    </svg><div class="fd-tip" hidden></div><p class="fd-axis">${esc(name(xc))}</p></figure>`;
}

function wireHover(svg: SVGSVGElement, b: DataBranch, xKey: string) {
  const c = JSON.parse(decodeURIComponent(svg.dataset.c!));
  const xs = b.columns[xKey].values;
  const ys = b.columns[c.yKey].values;
  const g = svg.querySelector<SVGGElement>(".fd-hover")!;
  const tip = svg.parentElement!.querySelector<HTMLDivElement>(".fd-tip")!;
  const yc = b.columns[c.yKey], xc = b.columns[xKey];
  const sx = (v: number) => L + ((v - c.x0) / (c.x1 - c.x0)) * (W - L - R);
  const sy = (v: number) => H - B - ((v - c.y0) / (c.y1 - c.y0)) * (H - B - T);
  svg.addEventListener("pointermove", (e) => {
    const r = svg.getBoundingClientRect();
    const px = ((e.clientX - r.left) / r.width) * W;
    const xv = c.x0 + ((px - L) / (W - L - R)) * (c.x1 - c.x0);
    let best = -1, bd = Infinity;
    for (let i = 0; i < xs.length; i++) {
      const x = xs[i], y = ys[i];
      if (x == null || y == null) continue;
      const dd = Math.abs(x - xv);
      if (dd < bd) { bd = dd; best = i; }
    }
    if (best < 0) return;
    const X = sx(xs[best]!), Y = sy(ys[best]!);
    g.style.display = "";
    g.querySelector("path")!.setAttribute("d", `M${X.toFixed(1)},${T}V${H - B}`);
    g.querySelector("circle")!.setAttribute("cx", X.toFixed(1));
    g.querySelector("circle")!.setAttribute("cy", Y.toFixed(1));
    tip.hidden = false;
    tip.innerHTML = `<b>${+ys[best]!.toPrecision(5)}${yc.unit ? ` ${esc(yc.unit)}` : ""}</b><span>${esc(xc.label)} ${+xs[best]!.toPrecision(5)}${xc.unit ? ` ${esc(xc.unit)}` : ""}</span>`;
    tip.style.left = `${(X / W) * 100}%`;
  });
  svg.addEventListener("pointerleave", () => {
    g.style.display = "none";
    tip.hidden = true;
  });
}
