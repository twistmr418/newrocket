// 2D drawing of the design: a side view and a back view with dimensions,
// the centre of gravity and the centre of pressure, like OpenRocket's
// 2D views. It is one SVG, shown in a dialog and saved as a file.

import type { GeoPart, Workspace } from "./types";
import { len } from "./units";

const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
const f = (v: number) => (Math.round(v * 100) / 100).toString();

export interface DrawingOptions {
  inside: boolean;
  dims: boolean;
}

/** Text for a length, with its unit. */
const L = (m: number) => `${len.num(m)} ${len.unit()}`;

interface Pt {
  x: number;
  y: number;
}
const poly = (pts: Pt[], cls: string) => `<polygon class="${cls}" points="${pts.map((p) => `${f(p.x)},${f(p.y)}`).join(" ")}"/>`;
const rect = (x: number, y: number, w: number, h: number, cls: string) =>
  `<rect class="${cls}" x="${f(x)}" y="${f(Math.min(y, y + h))}" width="${f(Math.abs(w))}" height="${f(Math.abs(h))}"/>`;

/**
 * Builds the drawing. Coordinates are millimetres: the side view has the
 * nose tip at x = 0 and the axis at y = 0, the top of the page being the
 * 3D view's +x side, so fins and lugs land where the 3D model has them.
 */
export function drawing(ws: Workspace, o: DrawingOptions): string {
  const g = ws.geometry;
  const mm = 1000;
  const Ltot = (g.length || 0.001) * mm;
  const parts = g.parts;
  const copies = (p: GeoPart) => p.offsets ?? [[0, 0] as [number, number]];
  const body = parts.filter((p) => p.shape === "body" && p.profile && p.profile.length > 1);
  const bodyR = (x: number) => {
    // Outer radius of the airframe at x (m), from the on-axis bodies.
    let r = 0;
    for (const p of body) {
      if (p.offsets) continue;
      const pr = p.profile!;
      if (x < pr[0][0] || x > pr[pr.length - 1][0]) continue;
      for (let i = 1; i < pr.length; i++) {
        const [x0, r0] = pr[i - 1];
        const [x1, r1] = pr[i];
        if (x >= x0 && x <= x1) r = Math.max(r, x1 > x0 ? r0 + ((x - x0) / (x1 - x0)) * (r1 - r0) : Math.max(r0, r1));
      }
    }
    return r;
  };

  // ---- Side view -------------------------------------------------------
  const behind: string[] = [];
  const shell: string[] = [];
  const front: string[] = [];
  const inner: string[] = [];
  let top = 0; // highest and lowest y (mm, up positive) for the frame
  let bottom = 0;
  const reach = (y: number) => {
    top = Math.max(top, y);
    bottom = Math.min(bottom, y);
  };
  let span = 0; // largest fin tip radius (m), and where it is
  let spanAt = 0;
  for (const p of parts) {
    for (const [dx] of copies(p)) {
      const oy = dx * mm;
      switch (p.shape) {
        case "body": {
          if (!p.profile || p.profile.length < 2) break;
          const pr = p.profile;
          const pts = [...pr.map(([x, r]) => ({ x: x * mm, y: -(oy + r * mm) })), ...[...pr].reverse().map(([x, r]) => ({ x: x * mm, y: -(oy - r * mm) }))];
          for (const [, r] of pr) {
            reach(oy + r * mm);
            reach(oy - r * mm);
          }
          shell.push(poly(pts, "dw-body"));
          break;
        }
        case "fins": {
          if (!p.outline || !p.count) break;
          const root = p.root_radius ?? bodyR(p.x + 0.001);
          for (let i = 0; i < p.count; i++) {
            const a = (p.roll ?? 0) + (2 * Math.PI * i) / p.count;
            const c = Math.cos(a);
            const s = -Math.sin(a);
            const pts = p.outline.map(([ch, h]) => ({ x: (p.x + ch) * mm, y: -(oy + (root + h) * c * mm) }));
            for (const q of pts) reach(-q.y);
            const hmax = Math.max(...p.outline.map((q) => q[1]));
            if (!p.offsets && root + hmax > span) {
              span = root + hmax;
              spanAt = p.x + (p.outline.find((q) => q[1] === hmax)?.[0] ?? 0);
            }
            // Edge-on fins show their thickness.
            if (Math.abs(c) < 0.08) {
              const xs = pts.map((q) => q.x);
              const t = (p.thickness ?? 0.002) * mm;
              const x0 = Math.min(...xs);
              (s > 0 ? front : behind).push(rect(x0, -(oy + t / 2), Math.max(...xs) - x0, t, "dw-fin"));
            } else (s > 0.01 ? front : behind).push(poly(pts, s > 0.01 ? "dw-fin" : "dw-fin back"));
          }
          break;
        }
        case "tubefins": {
          const r = p.outer_radius ?? 0.01;
          const n = p.count ?? 6;
          const R = bodyR(p.x + p.length / 2);
          for (let i = 0; i < n; i++) {
            const a = (p.roll ?? 0) + (2 * Math.PI * i) / n;
            const yc = oy + (R + r) * Math.cos(a) * mm;
            reach(yc + r * mm);
            reach(yc - r * mm);
            (Math.sin(a) < 0 ? front : behind).push(rect(p.x * mm, -(yc + r * mm), p.length * mm, 2 * r * mm, "dw-fin"));
          }
          break;
        }
        case "lug": {
          const ro = (p.outer_radius ?? 0) * mm;
          const R = bodyR(p.x + p.length / 2) * mm;
          reach(oy + R + 2 * ro);
          front.push(rect(p.x * mm, -(oy + R), p.length * mm, -2 * ro, "dw-fin"));
          break;
        }
        case "railbutton": {
          const r = (p.outer_radius ?? 0.005) * mm;
          const h = (p.height ?? 0.008) * mm;
          const R = bodyR(p.x) * mm;
          reach(oy - R - h);
          front.push(rect(p.x * mm - r, -(oy - R), 2 * r, h, "dw-fin"));
          break;
        }
        case "tube":
        case "ring": {
          const ro = (p.outer_radius ?? 0) * mm;
          if (!(ro > 0)) break;
          const w = Math.max(p.length * mm, 0.6);
          inner.push(rect(p.x * mm, -(oy + ro), w, 2 * ro, p.shape === "ring" ? "dw-in ring" : "dw-in"));
          break;
        }
        case "recovery": {
          const R = bodyR(p.x + p.length / 2);
          const r = Math.max(0.004, Math.min(R * 0.8, p.length * 0.35)) * mm;
          inner.push(`<rect class="dw-in soft" x="${f(p.x * mm)}" y="${f(-(oy + r))}" width="${f(p.length * mm)}" height="${f(2 * r)}" rx="${f(r)}"/>`);
          break;
        }
        default:
          break;
      }
    }
  }
  for (const m of g.motors) {
    for (const [dx] of m.offsets ?? [[0, 0]]) {
      inner.push(rect(m.x * mm, -(dx + m.radius) * mm, m.length * mm, 2 * m.radius * mm, "dw-motor"));
    }
  }

  // Section joints: where one airframe part ends and the next begins.
  const joints = new Set<number>();
  for (const p of body) {
    if (p.offsets) continue;
    joints.add(Math.round(p.profile![0][0] * mm * 100) / 100);
    joints.add(Math.round(p.profile![p.profile!.length - 1][0] * mm * 100) / 100);
  }
  const jointX = [...joints].sort((a, b) => a - b);
  const jointLines = jointX
    .slice(1, -1)
    .map((x) => {
      const r = bodyR(x / mm - 1e-6) * mm;
      return `<line class="dw-joint" x1="${f(x)}" x2="${f(x)}" y1="${f(-r)}" y2="${f(r)}"/>`;
    })
    .join("");

  const R = (g.max_radius || 0.001) * mm;
  const unit = Math.max(Ltot, 4 * R); // drawing scale, for text and gaps
  const fs = unit * 0.016; // text size
  const gap = fs * 1.6;
  const s = ws.stability;
  const cg = s.cg * mm;
  const cp = s.cp * mm;

  // Dimensions.
  const dims: string[] = [];
  const arrowH = (x0: number, x1: number, y: number, text: string, ext0: number, ext1: number) => {
    dims.push(`<line class="dw-ext" x1="${f(x0)}" x2="${f(x0)}" y1="${f(ext0)}" y2="${f(y + fs * 0.4 * Math.sign(y - ext0))}"/>`);
    dims.push(`<line class="dw-ext" x1="${f(x1)}" x2="${f(x1)}" y1="${f(ext1)}" y2="${f(y + fs * 0.4 * Math.sign(y - ext1))}"/>`);
    dims.push(`<line class="dw-dim" x1="${f(x0)}" x2="${f(x1)}" y1="${f(y)}" y2="${f(y)}" marker-start="url(#dwA)" marker-end="url(#dwA)"/>`);
    const wide = Math.abs(x1 - x0) > text.length * fs * 0.55;
    dims.push(`<text class="dw-t" x="${f(wide ? (x0 + x1) / 2 : x1 + fs * 0.4)}" y="${f(y - fs * 0.35)}" text-anchor="${wide ? "middle" : "start"}" font-size="${f(fs)}">${esc(text)}</text>`);
  };
  const arrowV = (x: number, y0: number, y1: number, text: string, ext: number) => {
    dims.push(`<line class="dw-ext" x1="${f(ext)}" x2="${f(x + fs * 0.4)}" y1="${f(y0)}" y2="${f(y0)}"/>`);
    dims.push(`<line class="dw-ext" x1="${f(ext)}" x2="${f(x + fs * 0.4)}" y1="${f(y1)}" y2="${f(y1)}"/>`);
    dims.push(`<line class="dw-dim" x1="${f(x)}" x2="${f(x)}" y1="${f(y0)}" y2="${f(y1)}" marker-start="url(#dwA)" marker-end="url(#dwA)"/>`);
    dims.push(`<text class="dw-t" x="${f(x + fs * 0.5)}" y="${f((y0 + y1) / 2 + fs * 0.35)}" font-size="${f(fs)}">${esc(text)}</text>`);
  };
  let yTop = -top; // svg y of the top edge of the side view
  let yBot = -bottom;
  let xRight = Ltot;
  if (o.dims) {
    // Section lengths above, overall length, CG and CP below.
    const yS = yTop - gap;
    for (let i = 0; i + 1 < jointX.length; i++) {
      const a = jointX[i];
      const b = jointX[i + 1];
      if (b - a < 0.5) continue;
      arrowH(a, b, yS, L((b - a) / mm), -bodyR(a / mm + 1e-6) * mm, -bodyR(b / mm - 1e-6) * mm);
    }
    yTop = yS - fs * 1.4;
    const yL = yBot + gap;
    arrowH(0, Ltot, yL, `${L(g.length)} overall`, 0, bodyR(g.length - 1e-6) * mm);
    let yN = yL + gap;
    if (Number.isFinite(cg) && cg > 0) {
      arrowH(0, cg, yN, `CG ${L(s.cg)}`, gap * 0.2, gap * 0.2);
      yN += gap;
    }
    if (Number.isFinite(cp) && cp > 0) {
      arrowH(0, cp, yN, `CP ${L(s.cp)}`, gap * 0.2, gap * 0.2);
      yN += gap;
    }
    yBot = yN;
    // Diameter and fin span at the right.
    xRight = Ltot + gap * 0.8;
    arrowV(xRight, -R, R, `⌀ ${L(2 * g.max_radius)}`, Ltot + fs * 0.3);
    xRight += fs * 7;
    if (span > g.max_radius * 1.01) {
      const xs = spanAt * mm;
      arrowV(xRight, -span * mm, span * mm, `${L(2 * span)} across fins`, xs + fs * 0.3);
      xRight += fs * 10;
    } else xRight += fs * 3;
  }

  const marks = `<line class="dw-axis" x1="${f(-gap * 0.5)}" x2="${f(Ltot + gap * 0.5)}" y1="0" y2="0"/>
    ${Number.isFinite(cg) ? `<g class="dw-cg"><circle cx="${f(cg)}" cy="0" r="${f(fs * 0.55)}"/><path d="M${f(cg - fs * 0.55)},0 A${f(fs * 0.55)},${f(fs * 0.55)} 0 0 1 ${f(cg)},${f(-fs * 0.55)} L${f(cg)},0Z M${f(cg + fs * 0.55)},0 A${f(fs * 0.55)},${f(fs * 0.55)} 0 0 1 ${f(cg)},${f(fs * 0.55)} L${f(cg)},0Z" class="fill"/></g>` : ""}
    ${Number.isFinite(cp) ? `<g class="dw-cp"><circle cx="${f(cp)}" cy="0" r="${f(fs * 0.55)}"/><circle cx="${f(cp)}" cy="0" r="${f(fs * 0.18)}" class="fill"/></g>` : ""}`;

  // ---- Back view -------------------------------------------------------
  // Seen from behind, the same way up as the side view; across the page is
  // the 3D view's z axis.
  const back: string[] = [];
  const radii = [...new Set(body.filter((p) => !p.offsets).map((p) => Math.round(Math.max(...p.profile!.map((q) => q[1])) * mm * 100) / 100))].sort((a, b) => b - a);
  for (const r of radii) back.push(`<circle class="${r === radii[0] ? "dw-body" : "dw-in"}" cx="0" cy="0" r="${f(r)}"/>`);
  let backR = R;
  for (const p of parts) {
    for (const [dx, dz] of copies(p)) {
      const ox = dz * mm;
      const oy = -dx * mm;
      if (p.shape === "body" && p.offsets && p.profile) {
        const r = Math.max(...p.profile.map((q) => q[1])) * mm;
        back.push(`<circle class="dw-body" cx="${f(ox)}" cy="${f(oy)}" r="${f(r)}"/>`);
        backR = Math.max(backR, Math.hypot(ox, oy) + r);
      } else if (p.shape === "fins" && p.outline && p.count) {
        const root = (p.root_radius ?? bodyR(p.x + 0.001)) * mm;
        const h = Math.max(...p.outline.map((q) => q[1])) * mm;
        const t = (p.thickness ?? 0.002) * mm;
        for (let i = 0; i < p.count; i++) {
          const a = (p.roll ?? 0) + (2 * Math.PI * i) / p.count;
          const u = { x: -Math.sin(a), y: -Math.cos(a) };
          const n = { x: -u.y, y: u.x };
          const at = (rho: number, side: number) => ({ x: ox + u.x * rho + n.x * side * t * 0.5, y: oy + u.y * rho + n.y * side * t * 0.5 });
          back.push(poly([at(root * 0.98, -1), at(root + h, -1), at(root + h, 1), at(root * 0.98, 1)], "dw-fin"));
          backR = Math.max(backR, Math.hypot(ox, oy) + root + h);
        }
      } else if (p.shape === "tubefins") {
        const r = (p.outer_radius ?? 0.01) * mm;
        const Rb = bodyR(p.x + p.length / 2) * mm;
        for (let i = 0; i < (p.count ?? 6); i++) {
          const a = (p.roll ?? 0) + (2 * Math.PI * i) / (p.count ?? 6);
          back.push(`<circle class="dw-fin" cx="${f(ox - Math.sin(a) * (Rb + r))}" cy="${f(oy - Math.cos(a) * (Rb + r))}" r="${f(r)}"/>`);
          backR = Math.max(backR, Rb + 2 * r);
        }
      } else if (p.shape === "lug") {
        const ro = (p.outer_radius ?? 0) * mm;
        const Rb = bodyR(p.x + p.length / 2) * mm;
        back.push(`<circle class="dw-fin" cx="${f(ox)}" cy="${f(oy - Rb - ro)}" r="${f(ro)}"/>`);
      } else if (p.shape === "railbutton") {
        const r = (p.outer_radius ?? 0.005) * mm;
        const hh = (p.height ?? 0.008) * mm;
        const Rb = bodyR(p.x) * mm;
        back.push(rect(ox - r, oy + Rb, 2 * r, hh, "dw-fin"));
      }
    }
  }
  if (o.inside) for (const m of g.motors) for (const [dx, dz] of m.offsets ?? [[0, 0]]) back.push(`<circle class="dw-motor" cx="${f(dz * mm)}" cy="${f(-dx * mm)}" r="${f(m.radius * mm)}"/>`);
  back.push(`<line class="dw-axis" x1="${f(-backR * 1.1)}" x2="${f(backR * 1.1)}" y1="0" y2="0"/><line class="dw-axis" x1="0" x2="0" y1="${f(-backR * 1.1)}" y2="${f(backR * 1.1)}"/>`);

  // ---- Page ------------------------------------------------------------
  const pad = gap;
  const sideW = xRight + pad * 2 + gap * 0.5;
  const sideH = yBot - yTop;
  // A slim rocket's back view is tiny at the side view's scale: enlarge it.
  const backScale = Math.max(1, (fs * 14) / (2 * Math.max(backR, 1e-3)));
  const backBox = 2 * backR * backScale + fs * 3;
  const titleW = fs * 22;
  const rowH = Math.max(backBox, fs * 9);
  const W = Math.max(sideW, backBox + titleW + pad * 3);
  const H = pad + sideH + pad + rowH + pad;
  const sideX = pad + gap * 0.5;
  const sideY = pad - yTop;
  const backCx = pad + backBox / 2;
  const backCy = pad + sideH + pad + fs * 1.6 + backR * backScale;
  const margin = s.margin_calibers;
  const facts: [string, string][] = [
    ["Length", L(g.length)],
    ["Diameter", L(2 * g.max_radius)],
    ...(span > g.max_radius * 1.01 ? [["Across fins", L(2 * span)] as [string, string]] : []),
    ["Lift-off mass", s.mass >= 1 ? `${s.mass.toFixed(2)} kg` : `${(s.mass * 1000).toFixed(0)} g`],
    ["CG from tip", L(s.cg)],
    ["CP from tip", L(s.cp)],
    ["Stability", Number.isFinite(margin) ? `${margin.toFixed(2)} cal` : "n/a"],
  ];
  const tx = backBox + pad * 2;
  const ty = pad + sideH + pad;
  const title = `<g class="dw-title" transform="translate(${f(tx)} ${f(ty)})">
    <text class="dw-h" x="0" y="${f(fs * 1.4)}" font-size="${f(fs * 1.35)}">${esc(ws.name)}</text>
    ${facts.map(([k, v], i) => `<text class="dw-t" x="0" y="${f(fs * (3.2 + i * 1.45))}" font-size="${f(fs)}">${esc(k)}</text><text class="dw-v" x="${f(fs * 9)}" y="${f(fs * (3.2 + i * 1.45))}" font-size="${f(fs)}">${esc(v)}</text>`).join("")}
    ${s.motors.length ? `<text class="dw-t" x="0" y="${f(fs * (3.2 + facts.length * 1.45))}" font-size="${f(fs * 0.85)}">${esc(`Motor ${s.motors.join(", ")}; CP at Mach 0.3`)}</text>` : ""}
  </g>`;

  return `<svg xmlns="http://www.w3.org/2000/svg" class="drawing" viewBox="0 0 ${f(W)} ${f(H)}" role="img" aria-label="Side and back views of ${esc(ws.name)} with dimensions">
  <style>
    .drawing { background: #fbfbf9; font-family: "Mona Sans Variable", system-ui, sans-serif; font-stretch: 80%; }
    .dw-body { fill: #e9ebee; stroke: #16181d; stroke-width: 1.4; vector-effect: non-scaling-stroke; stroke-linejoin: round; }
    .dw-fin { fill: #d9dce1; stroke: #16181d; stroke-width: 1.2; vector-effect: non-scaling-stroke; stroke-linejoin: round; }
    .dw-fin.back { fill: #eef0f2; stroke: #8a8f99; }
    .dw-in { fill: none; stroke: #5d6270; stroke-width: 1; stroke-dasharray: 5 3; vector-effect: non-scaling-stroke; }
    .dw-in.ring { fill: rgba(93,98,112,.12); }
    .dw-in.soft { fill: rgba(242,85,29,.08); stroke: #c4400f; }
    .dw-motor { fill: rgba(22,24,29,.06); stroke: #16181d; stroke-width: 1; stroke-dasharray: 2 2; vector-effect: non-scaling-stroke; }
    .dw-joint { stroke: #16181d; stroke-width: 1; vector-effect: non-scaling-stroke; }
    .dw-axis { stroke: #8a8f99; stroke-width: .8; stroke-dasharray: 10 3 2 3; vector-effect: non-scaling-stroke; }
    .dw-dim, .dw-ext { stroke: #c4400f; stroke-width: .9; fill: none; vector-effect: non-scaling-stroke; }
    .dw-ext { stroke-width: .6; }
    .dw-t { fill: #3c4048; }
    .dw-v { fill: #16181d; font-weight: 600; }
    .dw-h { fill: #16181d; font-weight: 700; font-family: "Mona Sans Variable", system-ui, sans-serif; font-stretch: 100%; }
    .dw-cg circle { fill: #ffffff; stroke: #16181d; stroke-width: 1.4; vector-effect: non-scaling-stroke; }
    .dw-cg .fill { fill: #16181d; }
    .dw-cp circle { fill: #ffffff; stroke: #f2551d; stroke-width: 2; vector-effect: non-scaling-stroke; }
    .dw-cp .fill { fill: #f2551d; stroke: none; }
    .dw-label { fill: #8a8f99; letter-spacing: .02em; }
  </style>
  <defs><marker id="dwA" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse" markerUnits="userSpaceOnUse"><path d="M0,1 L10,5 L0,9z" fill="#c4400f" transform="scale(${f(fs * 0.07)})"/></marker></defs>
  <rect x="0" y="0" width="${f(W)}" height="${f(H)}" fill="#fbfbf9"/>
  <text class="dw-label" x="${f(pad * 0.5)}" y="${f(fs * 1.2)}" font-size="${f(fs * 0.8)}">Side view</text>
  <g transform="translate(${f(sideX)} ${f(sideY)})">
    ${behind.join("")}${shell.join("")}${jointLines}${o.inside ? inner.join("") : ""}${front.join("")}${marks}${dims.join("")}
  </g>
  <text class="dw-label" x="${f(pad * 0.5)}" y="${f(pad + sideH + pad + fs * 0.4)}" font-size="${f(fs * 0.8)}">${backScale > 1.05 ? `Back view, ${backScale.toFixed(1)}× scale` : "Back view"}</text>
  <g transform="translate(${f(backCx)} ${f(backCy)}) scale(${f(backScale)})">${back.join("")}</g>
  ${title}
</svg>`;
}

/** Opens the drawing dialog. `saveSvg` asks for a path and writes the file. */
export function openDrawing(d: HTMLDialogElement, ws: Workspace, saveSvg: (svg: string) => Promise<void>) {
  const opts: DrawingOptions = { inside: true, dims: true };
  d.innerHTML = `<form method="dialog" class="mp-head">
      <h2>2D drawing</h2>
      <p class="sub small">Side and back views at true proportions. Dashed lines are parts inside the airframe and the motor.</p>
    </form>
    <div class="dw-tools">
      <label><input type="checkbox" id="dwInside" checked> Inside parts</label>
      <label><input type="checkbox" id="dwDims" checked> Dimensions</label>
      <span class="spacer"></span>
      <button id="dwSave" class="ghost">Save as SVG…</button>
      <button id="dwClose" class="primary">Done</button>
    </div>
    <div class="dw-sheet" id="dwSheet"></div>`;
  const draw = () => {
    $d("dwSheet").innerHTML = drawing(ws, opts);
  };
  const $d = (id: string) => d.querySelector<HTMLElement>(`#${id}`)!;
  $d("dwInside").addEventListener("change", (e) => {
    opts.inside = (e.target as HTMLInputElement).checked;
    draw();
  });
  $d("dwDims").addEventListener("change", (e) => {
    opts.dims = (e.target as HTMLInputElement).checked;
    draw();
  });
  $d("dwSave").addEventListener("click", () => void saveSvg(drawing(ws, opts)));
  $d("dwClose").addEventListener("click", () => d.close());
  draw();
  d.showModal();
}
