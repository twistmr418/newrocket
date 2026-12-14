// Freeform fin editor: drag the outline's points, click an edge to add
// one, double-click a point to remove it, or type exact values. Points run
// from the root's leading edge (0, 0) round to its trailing edge on the
// body, as OpenRocket's freeform fins do.

import { len } from "./units";

type Pt = [number, number];

const W = 720, H = 380, PAD = 46;
const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

function area(p: Pt[]): number {
  let a = 0;
  for (let i = 0; i < p.length; i++) {
    const [x1, y1] = p[i], [x2, y2] = p[(i + 1) % p.length];
    a += x1 * y2 - x2 * y1;
  }
  return Math.abs(a) / 2;
}

function segDist(p: Pt, a: Pt, b: Pt): number {
  const dx = b[0] - a[0], dy = b[1] - a[1];
  const t = Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy || 1)));
  return Math.hypot(p[0] - a[0] - t * dx, p[1] - a[1] - t * dy);
}

/** Opens the editor; resolves with the new outline (m), or null if cancelled. */
export function editFinShape(d: HTMLDialogElement, name: string, start: Pt[], bodyRadius: number | null): Promise<Pt[] | null> {
  let pts: Pt[] = start.map((p) => [p[0], p[1]]);
  // A smooth elliptical outline has many points; keep them, they edit fine.
  let sel = -1;
  let view = fit(pts);

  function fit(p: Pt[]) {
    const xmax = Math.max(...p.map((q) => q[0]), 0.01);
    const ymax = Math.max(...p.map((q) => q[1]), 0.01);
    const span = Math.max(xmax * 1.35, ymax * 1.35 * ((W - 2 * PAD) / (H - 2 * PAD)));
    const s = (W - 2 * PAD) / span; // px per metre
    return { s, x0: PAD, y0: H - PAD - 24 };
  }
  const toPx = (p: Pt): Pt => [view.x0 + p[0] * view.s, view.y0 - p[1] * view.s];
  const toM = (x: number, y: number): Pt => [(x - view.x0) / view.s, (view.y0 - y) / view.s];

  /** Grid step in metres: a round number of the shown unit, about 40 px apart. */
  function gridStep() {
    const unitM = len.fromInput(1);
    const raw = 40 / view.s / unitM;
    const mag = 10 ** Math.floor(Math.log10(raw));
    const k = [1, 2, 5, 10].map((v) => v * mag).find((v) => v >= raw)!;
    return k * unitM;
  }

  function svg(): string {
    const g = gridStep();
    let grid = "";
    for (let x = 0; view.x0 + x * view.s < W; x += g) {
      const px = view.x0 + x * view.s;
      grid += `<path class="fe-grid" d="M${px.toFixed(1)},${PAD / 2}V${view.y0}"/><text class="an-tick" x="${px.toFixed(1)}" y="${view.y0 + 14}" text-anchor="middle">${len.input(x)}</text>`;
    }
    for (let y = g; view.y0 - y * view.s > PAD / 2; y += g) {
      const py = view.y0 - y * view.s;
      grid += `<path class="fe-grid" d="M${view.x0},${py.toFixed(1)}H${W - 8}"/><text class="an-tick" x="${view.x0 - 6}" y="${(py + 3).toFixed(1)}" text-anchor="end">${len.input(y)}</text>`;
    }
    const poly = pts.map((p) => toPx(p).map((v) => v.toFixed(1)).join(",")).join(" ");
    const dots = pts
      .map((p, i) => {
        const [x, y] = toPx(p);
        const root = i === 0 || i === pts.length - 1;
        return `<circle class="fe-pt${i === sel ? " sel" : ""}${root ? " root" : ""}" data-i="${i}" cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${root ? 6 : 7}"><title>${root ? (i === 0 ? "Root leading edge (fixed)" : "Root trailing edge: slides along the body") : "Drag to move, double-click to remove"}</title></circle>`;
      })
      .join("");
    return `<rect class="fe-body" x="0" y="${view.y0}" width="${W}" height="${H - view.y0}"/>
      <text class="fe-bodylabel" x="${W - 10}" y="${H - 8}" text-anchor="end">Body tube${bodyRadius ? `, ${len.num(bodyRadius * 2)} ${len.unit()} across` : ""}</text>
      ${grid}
      <polygon class="fe-fin" points="${poly}"/>
      ${dots}`;
  }

  function table(): string {
    return pts
      .map((p, i) => {
        const lock = i === 0;
        const root = i === pts.length - 1;
        return `<tr class="${i === sel ? "sel" : ""}"><td>${i + 1}</td>
          <td><input data-i="${i}" data-k="0" type="number" step="${len.step()}" value="${len.input(p[0])}" ${lock ? "disabled" : ""}></td>
          <td><input data-i="${i}" data-k="1" type="number" step="${len.step()}" value="${len.input(p[1])}" ${lock || root ? "disabled" : ""}></td>
          <td>${lock || root ? "" : `<button class="ghost fe-del" data-i="${i}" title="Remove this point" aria-label="Remove point ${i + 1}">✕</button>`}</td></tr>`;
      })
      .join("");
  }

  function facts(): string {
    const root = pts[pts.length - 1][0];
    const span = Math.max(...pts.map((p) => p[1]));
    const a = area(pts);
    const unitA = len.unit() === "mm" ? "cm²" : "in²";
    const aShown = len.unit() === "mm" ? a * 1e4 : a * 1550.0031;
    return `<div class="readout"><b>${len.num(root)}<small>${len.unit()}</small></b><span>Root chord</span></div>
      <div class="readout"><b>${len.num(span)}<small>${len.unit()}</small></b><span>Height</span></div>
      <div class="readout"><b>${aShown.toFixed(1)}<small>${unitA}</small></b><span>Area, one fin</span></div>`;
  }

  return new Promise((resolve) => {
    let done = false;
    const finish = (v: Pt[] | null) => {
      if (done) return;
      done = true;
      d.close();
      resolve(v);
    };
    d.innerHTML = `<form method="dialog" class="mp-head">
        <h2>Fin shape</h2>
        <p class="sub small">${esc(name)}. Drag a point to move it, click an edge to add a point, double-click a point to remove it, or type exact values. The first and last points sit on the body tube.</p>
      </form>
      <div class="step-body fe-body-wrap">
        <div class="fe-canvas"><svg id="feSvg" viewBox="0 0 ${W} ${H}" role="application" aria-label="Fin outline editor">${svg()}</svg></div>
        <div class="fe-side">
          <div class="readouts fe-facts" id="feFacts">${facts()}</div>
          <table class="fe-table"><thead><tr><th>#</th><th>Along (${len.unit()})</th><th>Out (${len.unit()})</th><th></th></tr></thead><tbody id="feRows">${table()}</tbody></table>
        </div>
      </div>
      <p class="sub small fe-note" id="feNote"></p>
      <div class="step-actions"><button class="ghost" id="feFit">Fit to view</button><span class="spacer"></span><button class="ghost" id="feCancel">Cancel</button><button class="primary" id="feOk">Use this shape</button></div>`;
    const canvas = d.querySelector<SVGSVGElement>("#feSvg")!;
    const rows = d.querySelector<HTMLTableSectionElement>("#feRows")!;
    const factsEl = d.querySelector<HTMLDivElement>("#feFacts")!;
    const note = d.querySelector<HTMLParagraphElement>("#feNote")!;

    const redraw = (withTable = true) => {
      canvas.innerHTML = svg();
      factsEl.innerHTML = facts();
      if (withTable) {
        rows.innerHTML = table();
        wireTable();
      }
    };

    const clamp = (i: number, p: Pt): Pt => {
      if (i === 0) return [0, 0];
      if (i === pts.length - 1) return [Math.max(p[0], 0.001), 0];
      return [p[0], Math.max(p[1], 0.0005)];
    };
    const snap = (v: number) => {
      const g = gridStep() / 10;
      return Math.round(v / g) * g;
    };

    let drag = -1;
    function wireSvg() {
      const s = canvas;
      const local = (e: PointerEvent): [number, number] => {
        const r = s.getBoundingClientRect();
        return [((e.clientX - r.left) / r.width) * W, ((e.clientY - r.top) / r.height) * H];
      };
      s.addEventListener("pointerdown", (e) => {
        const t = e.target as SVGElement;
        if (t.classList.contains("fe-pt")) {
          drag = Number(t.dataset.i);
          sel = drag;
          if (drag === 0) drag = -1;
          try { s.setPointerCapture(e.pointerId); } catch { /* synthetic pointer */ }
          return;
        }
        // Click near an edge: add a point there.
        const [x, y] = local(e);
        const m = toM(x, y);
        let best = -1, bd = Infinity;
        for (let i = 0; i < pts.length - 1; i++) {
          const dd = segDist([x, y], toPx(pts[i]), toPx(pts[i + 1]));
          if (dd < bd) { bd = dd; best = i; }
        }
        if (best >= 0 && bd < 12) {
          pts.splice(best + 1, 0, clamp(best + 1, [snap(m[0]), snap(m[1])]));
          sel = best + 1;
          drag = sel;
          redraw();
          try { s.setPointerCapture(e.pointerId); } catch { /* synthetic pointer */ }
        }
      });
      s.addEventListener("pointermove", (e) => {
        if (drag < 0) return;
        const [x, y] = local(e);
        const m = toM(x, y);
        pts[drag] = clamp(drag, [snap(m[0]), snap(m[1])]);
        const c = s.querySelector<SVGCircleElement>(`circle[data-i="${drag}"]`);
        const [px, py] = toPx(pts[drag]);
        if (c) { c.setAttribute("cx", px.toFixed(1)); c.setAttribute("cy", py.toFixed(1)); }
        s.querySelector("polygon")!.setAttribute("points", pts.map((p) => toPx(p).map((v) => v.toFixed(1)).join(",")).join(" "));
        factsEl.innerHTML = facts();
      });
      s.addEventListener("pointerup", () => {
        if (drag >= 0) { drag = -1; redraw(); }
      });
      s.addEventListener("dblclick", (e) => {
        const t = e.target as SVGElement;
        if (!t.classList.contains("fe-pt")) return;
        remove(Number(t.dataset.i));
      });
    }

    function remove(i: number) {
      if (i <= 0 || i >= pts.length - 1 || pts.length <= 3) {
        note.textContent = pts.length <= 3 ? "A fin needs at least three points." : "The root's ends stay; move them instead.";
        return;
      }
      pts.splice(i, 1);
      sel = -1;
      note.textContent = "";
      redraw();
    }

    function wireTable() {
      for (const inp of rows.querySelectorAll<HTMLInputElement>("input")) {
        inp.addEventListener("change", () => {
          const i = Number(inp.dataset.i), k = Number(inp.dataset.k);
          const v = len.fromInput(Number(inp.value));
          if (!Number.isFinite(v)) return;
          const p: Pt = [...pts[i]] as Pt;
          p[k] = v;
          pts[i] = clamp(i, p);
          view = fit(pts);
          redraw();
        });
        inp.addEventListener("focus", () => {
          sel = Number(inp.dataset.i);
          canvas.innerHTML = svg();
        });
      }
      for (const b of rows.querySelectorAll<HTMLButtonElement>(".fe-del")) b.addEventListener("click", () => remove(Number(b.dataset.i)));
    }

    d.onkeydown = (e) => {
      if ((e.key === "Delete" || e.key === "Backspace") && sel > 0 && !(e.target instanceof HTMLInputElement)) {
        e.preventDefault();
        remove(sel);
      }
    };
    d.querySelector("#feFit")!.addEventListener("click", () => { view = fit(pts); redraw(false); });
    d.querySelector("#feCancel")!.addEventListener("click", () => finish(null));
    d.querySelector("#feOk")!.addEventListener("click", () => finish(pts.map((p) => [+p[0].toFixed(6), +p[1].toFixed(6)] as Pt)));
    d.addEventListener("close", () => finish(null), { once: true });
    wireSvg();
    wireTable();
    d.showModal();
  });
}
