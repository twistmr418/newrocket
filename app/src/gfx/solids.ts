import * as THREE from "three";

// Part shapes with real wall thickness, machined edges and enough vertices
// for smooth result contours. Every geometry carries, besides position,
// normal and uv: `aM` (surface coordinates in metres, for detail maps) and
// `aDepth` (0 on the outer surface, 1 on the inner one).

/** A point on a turned profile: `x` from the nose tip, `r` from the axis, `d` depth through the wall. */
export interface TurnPoint {
  x: number;
  r: number;
  d: number;
}

/**
 * Turn closed or open profile runs round the axis. Each run is smooth along
 * its length; separate runs meet at a sharp edge.
 */
export function turn(runs: TurnPoint[][], L: number, seg: number, refRadius: number): THREE.BufferGeometry {
  const pos: number[] = [];
  const nor: number[] = [];
  const uv: number[] = [];
  const am: number[] = [];
  const dep: number[] = [];
  const idx: number[] = [];
  const circ = 2 * Math.PI * refRadius;
  for (const run of runs) {
    if (run.length < 2) continue;
    const base = pos.length / 3;
    // Slope at each point: the mean of the steps either side.
    const n = run.map((_, i) => {
      const a = run[Math.max(0, i - 1)];
      const b = run[Math.min(run.length - 1, i + 1)];
      const dx = b.x - a.x;
      const dr = b.r - a.r;
      const l = Math.hypot(dx, dr) || 1;
      // Runs are listed so that the outside is on their left going aft.
      return [dx / l, dr / l] as const;
    });
    let s = 0;
    run.forEach((p, i) => {
      if (i) s += Math.hypot(p.x - run[i - 1].x, p.r - run[i - 1].r);
      for (let j = 0; j <= seg; j++) {
        const a = (j / seg) * Math.PI * 2;
        const c = Math.cos(a);
        const z = Math.sin(a);
        pos.push(c * p.r, L - p.x, z * p.r);
        nor.push(c * n[i][0], n[i][1], z * n[i][0]);
        uv.push(j / seg, 1 - i / (run.length - 1));
        am.push((j / seg) * circ, s);
        dep.push(p.d);
      }
      if (i) {
        const w = seg + 1;
        for (let j = 0; j < seg; j++) {
          const p0 = base + (i - 1) * w + j;
          const p1 = base + i * w + j;
          idx.push(p0, p0 + 1, p1, p0 + 1, p1 + 1, p1);
        }
      }
    });
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
  g.setAttribute("normal", new THREE.Float32BufferAttribute(nor, 3));
  g.setAttribute("uv", new THREE.Float32BufferAttribute(uv, 2));
  g.setAttribute("aM", new THREE.Float32BufferAttribute(am, 2));
  g.setAttribute("aDepth", new THREE.Float32BufferAttribute(dep, 1));
  g.setIndex(idx);
  return g;
}

/** Radius at `x` on a [x, r] profile. */
export function radiusAt(profile: [number, number][], x: number): number {
  if (x <= profile[0][0]) return profile[0][1];
  for (let i = 1; i < profile.length; i++) {
    if (x <= profile[i][0]) {
      const [x0, r0] = profile[i - 1];
      const [x1, r1] = profile[i];
      return r0 + ((r1 - r0) * (x - x0)) / (x1 - x0 || 1);
    }
  }
  return profile[profile.length - 1][1];
}

/** Outer and inner wall lines of a hollow body part, front to back. */
export function wall(profile: [number, number][], thickness: number, step: number): { outer: TurnPoint[]; inner: TurnPoint[] } {
  const p = [...profile].sort((a, b) => a[0] - b[0]);
  const x0 = p[0][0];
  const x1 = p[p.length - 1][0];
  const xs = new Set(p.map((q) => q[0]));
  const n = Math.min(160, Math.max(24, Math.ceil((x1 - x0) / step)));
  for (let i = 0; i <= n; i++) xs.add(x0 + ((x1 - x0) * i) / n);
  const list = [...xs].sort((a, b) => a - b).filter((x, i, a) => i === 0 || x - a[i - 1] > 1e-6);
  const outer = list.map((x) => ({ x, r: radiusAt(p, x), d: 0 }));
  const inner = outer.filter((q) => q.r > thickness * 1.02).map((q) => ({ x: q.x, r: q.r - thickness, d: 1 }));
  return { outer, inner };
}

/** A nose cone, tube or transition as a hollow shell with its edges just broken. */
export function shell(profile: [number, number][], thickness: number, L: number, seg: number): THREE.BufferGeometry {
  const rmax = Math.max(...profile.map((q) => q[1]));
  const t = Math.min(Math.max(thickness, 0.0004), rmax * 0.95);
  const { outer, inner } = wall(profile, t, 0.008);
  const runs: TurnPoint[][] = [];
  const e = Math.min(t * 0.3, 0.00035);
  const first = outer[0];
  const last = outer[outer.length - 1];
  const out = outer.map((q) => ({ ...q }));
  // Broken edges: joints between sections show as fine seams.
  if (first.r > t) {
    out[0] = { x: first.x + e, r: radiusAt(profile, first.x + e), d: 0 };
    runs.push([{ x: first.x, r: first.r - e, d: 0.3 }, out[0]]);
  }
  if (last.r > t) {
    out[out.length - 1] = { x: last.x - e, r: radiusAt(profile, last.x - e), d: 0 };
    runs.push([out[out.length - 1], { x: last.x, r: last.r - e, d: 0.3 }]);
  }
  runs.push(out);
  if (inner.length > 1) {
    const i0 = inner[0];
    const i1 = inner[inner.length - 1];
    runs.push([...inner].reverse());
    if (first.r > t) runs.push([{ x: i0.x, r: i0.r, d: 1 }, { x: first.x, r: first.r - e, d: 0.3 }]);
    if (last.r > t) runs.push([{ x: last.x, r: last.r - e, d: 0.3 }, { x: i1.x, r: i1.r, d: 1 }]);
  } else if (last.r > 0) {
    runs.push([{ x: last.x, r: last.r - e, d: 0.3 }, { x: last.x, r: 0, d: 1 }]);
  }
  return turn(runs, L, seg, rmax);
}

/** A ring, disc or plain tube between `x0` and `x1`. */
export function sleeve(x0: number, x1: number, ro: number, ri: number, L: number, seg: number): THREE.BufferGeometry {
  const e = Math.min((x1 - x0) * 0.12, (ro - ri) * 0.2, 0.0003);
  const n = Math.min(48, Math.max(2, Math.ceil((x1 - x0) / 0.01)));
  const outer: TurnPoint[] = [];
  for (let i = 0; i <= n; i++) outer.push({ x: x0 + e + ((x1 - x0 - 2 * e) * i) / n, r: ro, d: 0 });
  const runs: TurnPoint[][] = [outer, [{ x: x0, r: ro - e, d: 0.1 }, outer[0]], [outer[n], { x: x1, r: ro - e, d: 0.1 }]];
  if (ri > 0) {
    runs.push(outer.map((q) => ({ x: q.x, r: ri, d: 1 })).reverse());
    runs.push([{ x: x0 + e, r: ri, d: 1 }, { x: x0, r: ro - e, d: 0.1 }], [{ x: x1, r: ro - e, d: 0.1 }, { x: x1 - e, r: ri, d: 1 }]);
  } else {
    runs.push([{ x: x0, r: 0, d: 1 }, { x: x0, r: ro - e, d: 0.1 }], [{ x: x1, r: ro - e, d: 0.1 }, { x: x1, r: 0, d: 1 }]);
  }
  return turn(runs, L, seg, ro);
}

/** Where a level line across the span cuts the fin's outline: the leading and trailing edges there. */
function edgesAt(outline: [number, number][], h: number, eps: number): { lead: number; trail: number; crossings: number } | null {
  const hits: number[] = [];
  let crossings = 0;
  for (let i = 0; i < outline.length; i++) {
    const [c0, h0] = outline[i];
    const [c1, h1] = outline[(i + 1) % outline.length];
    if (Math.abs(h1 - h0) < eps) {
      if (Math.abs(h - h0) < eps) hits.push(c0, c1);
      continue;
    }
    const t = (h - h0) / (h1 - h0);
    if (t >= -1e-9 && t <= 1 + 1e-9) {
      hits.push(c0 + (c1 - c0) * t);
      if (t > 1e-6 && t < 1 - 1e-6) crossings++;
    }
  }
  if (!hits.length) return null;
  return { lead: Math.min(...hits), trail: Math.max(...hits), crossings };
}

/**
 * A fin as a solid plate: x out along the span, y down the chord (negative
 * aft), z through the thickness. Null for outlines that fold back on
 * themselves, which need a plain extrusion.
 */
export function finSolid(outline: [number, number][], thickness: number, section: string): THREE.BufferGeometry | null {
  const hs = outline.map((o) => o[1]);
  const h0 = Math.min(...hs);
  const h1 = Math.max(...hs);
  const span = h1 - h0;
  if (!(span > 0)) return null;
  const eps = span * 1e-6;
  const levels = new Set<number>(hs);
  for (let i = 0; i <= 28; i++) levels.add(h0 + (span * i) / 28);
  let rows = [...levels].sort((a, b) => a - b).filter((v, i, a) => i === 0 || v - a[i - 1] > span * 1e-4);
  const cut: { h: number; lead: number; trail: number }[] = [];
  for (const h of rows) {
    const e = edgesAt(outline, h, eps);
    if (!e) return null;
    if (e.crossings > 2) return null;
    cut.push({ h, lead: e.lead, trail: e.trail });
  }
  rows = [];
  const t = thickness;
  const half = t / 2;
  const kind = /airfoil/i.test(section) ? "airfoil" : /round/i.test(section) ? "rounded" : "square";
  const bevel = Math.min(0.0003, t * 0.12);
  // Columns: close together where the edge curves, even in between.
  const edge = kind === "square" ? [0, bevel] : [0, 0.04, 0.12, 0.25, 0.42, 0.62, 0.82, 1].map((k) => k * half);
  const inner = 30;
  const thick = (d: number, f: number) => {
    if (kind === "airfoil") {
      const x = Math.min(1, Math.max(0, f));
      return Math.max(0, 5 * t * (0.2969 * Math.sqrt(x) - 0.126 * x - 0.3516 * x * x + 0.2843 * x ** 3 - 0.1036 * x ** 4));
    }
    if (kind === "rounded") return d >= half ? half : Math.sqrt(Math.max(0, half * half - (half - d) ** 2));
    return d < bevel * 0.5 ? half - bevel : half;
  };
  const pos: number[] = [];
  const nor: number[] = [];
  const uv: number[] = [];
  const am: number[] = [];
  const dep: number[] = [];
  const idx: number[] = [];
  const cols = edge.length * 2 + inner - 1;
  const point = (row: { h: number; lead: number; trail: number }, j: number): [number, number, number] => {
    const chord = Math.max(row.trail - row.lead, 1e-7);
    const lim = edge[edge.length - 1];
    const k = Math.min(1, (chord * 0.45) / (lim || 1));
    let d: number;
    if (j < edge.length) d = edge[j] * k;
    else if (j >= edge.length + inner - 1) d = chord - edge[cols - 1 - j] * k;
    else d = lim * k + ((chord - 2 * lim * k) * (j - edge.length + 1)) / inner;
    const near = Math.min(d, chord - d) / k;
    return [row.h, -(row.lead + d), thick(near, d / chord) * Math.min(1, (chord / t) * 0.9 + 0.1)];
  };
  // Two faces, with normals from their own slope.
  for (const side of [1, -1]) {
    const base = pos.length / 3;
    const grid = cut.map((r) => Array.from({ length: cols }, (_, j) => point(r, j)));
    grid.forEach((row, i) =>
      row.forEach((p, j) => {
        const a = grid[Math.max(0, i - 1)][j];
        const b = grid[Math.min(grid.length - 1, i + 1)][j];
        const c = row[Math.max(0, j - 1)];
        const d = row[Math.min(cols - 1, j + 1)];
        const u = new THREE.Vector3(b[0] - a[0], b[1] - a[1], b[2] - a[2]);
        const v = new THREE.Vector3(d[0] - c[0], d[1] - c[1], d[2] - c[2]);
        const n = v.cross(u).normalize();
        if (n.z < 0) n.negate();
        if (!Number.isFinite(n.x) || n.lengthSq() < 0.5) n.set(0, 0, 1);
        pos.push(p[0], p[1], p[2] * side);
        nor.push(n.x, n.y, n.z * side);
        uv.push(p[0], p[1]);
        am.push(-p[1], p[0]);
        dep.push(0);
      }),
    );
    for (let i = 1; i < cut.length; i++)
      for (let j = 1; j < cols; j++) {
        const p = base + (i - 1) * cols + j;
        const q = base + i * cols + j;
        if (side > 0) idx.push(p - 1, p, q - 1, p, q, q - 1);
        else idx.push(p - 1, q - 1, p, p, q - 1, q);
      }
  }
  // Edge faces: leading, trailing (square stock only), tip and root.
  const strip = (pts: [number, number, number][], n: THREE.Vector3[]) => {
    const base = pos.length / 3;
    pts.forEach((p, i) => {
      for (const s of [1, -1]) {
        pos.push(p[0], p[1], p[2] * s);
        nor.push(n[i].x, n[i].y, n[i].z);
        uv.push(p[0], p[1]);
        am.push(p[2] * s, p[0] - p[1]);
        dep.push(0);
      }
      if (i) {
        const b = base + i * 2;
        // Wind each quad to face its normal.
        const [q0, q1] = [pts[i - 1], pts[i]];
        const w = new THREE.Vector3(q1[0] - q0[0], q1[1] - q0[1], 0).cross(new THREE.Vector3(0, 0, 1));
        if (w.dot(n[i]) > 0) idx.push(b - 2, b, b - 1, b, b + 1, b - 1);
        else idx.push(b - 2, b - 1, b, b, b - 1, b + 1);
      }
    });
  };
  if (kind === "square") {
    for (const [j, s] of [[0, 1], [cols - 1, -1]] as const) {
      const pts = cut.map((r) => point(r, j));
      strip(
        pts,
        pts.map((_, i) => {
          const a = pts[Math.max(0, i - 1)];
          const b = pts[Math.min(pts.length - 1, i + 1)];
          return new THREE.Vector3(-(b[1] - a[1]), b[0] - a[0], 0).normalize().multiplyScalar(s);
        }),
      );
    }
  }
  for (const [row, x] of [[cut[cut.length - 1], 1], [cut[0], -1]] as const) {
    if (row.trail - row.lead < t * 0.02) continue;
    const pts = Array.from({ length: cols }, (_, j) => point(row, j));
    strip(pts, pts.map(() => new THREE.Vector3(x, 0, 0)));
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
  g.setAttribute("normal", new THREE.Float32BufferAttribute(nor, 3));
  g.setAttribute("uv", new THREE.Float32BufferAttribute(uv, 2));
  g.setAttribute("aM", new THREE.Float32BufferAttribute(am, 2));
  g.setAttribute("aDepth", new THREE.Float32BufferAttribute(dep, 1));
  g.setIndex(idx);
  return g;
}

/** Surface coordinates in metres for shapes built elsewhere (hardware, CAD), from their size or position. */
export function dress(g: THREE.BufferGeometry): THREE.BufferGeometry {
  const pos = g.getAttribute("position");
  if (!g.getAttribute("normal")) g.computeVertexNormals();
  const nor = g.getAttribute("normal");
  if (!g.getAttribute("aM")) {
    const am = new Float32Array(pos.count * 2);
    for (let i = 0; i < pos.count; i++) {
      // Box mapping: look along the axis the surface faces most.
      const [nx, ny, nz] = [Math.abs(nor.getX(i)), Math.abs(nor.getY(i)), Math.abs(nor.getZ(i))];
      if (ny > nx && ny > nz) {
        am[2 * i] = pos.getX(i);
        am[2 * i + 1] = pos.getZ(i);
      } else {
        am[2 * i] = nx > nz ? pos.getZ(i) : pos.getX(i);
        am[2 * i + 1] = pos.getY(i);
      }
    }
    g.setAttribute("aM", new THREE.BufferAttribute(am, 2));
  }
  if (!g.getAttribute("aDepth")) g.setAttribute("aDepth", new THREE.BufferAttribute(new Float32Array(pos.count), 1));
  if (!g.getAttribute("uv")) g.setAttribute("uv", new THREE.BufferAttribute(new Float32Array(pos.count * 2), 2));
  return g;
}

/**
 * The cut face of a turned part, drawn flat in the plane x–y on both sides
 * of the axis: a strip between its outer and inner wall lines.
 */
export function sectionFace(outer: TurnPoint[], inner: (x: number) => number, L: number, layers = 6): THREE.BufferGeometry {
  const pos: number[] = [];
  const am: number[] = [];
  const dep: number[] = [];
  const idx: number[] = [];
  for (const s of [1, -1]) {
    const base = pos.length / 3;
    outer.forEach((q, i) => {
      const ri = Math.max(0, Math.min(q.r, inner(q.x)));
      for (let k = 0; k <= layers; k++) {
        const r = q.r + ((ri - q.r) * k) / layers;
        pos.push(s * r, L - q.x, 0);
        am.push(s * r, q.x);
        dep.push(k / layers);
        if (i && k) {
          const w = layers + 1;
          const a = base + (i - 1) * w + k;
          const b = base + i * w + k;
          idx.push(a - 1, a, b - 1, a, b, b - 1);
        }
      }
    });
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
  g.setAttribute("normal", new THREE.Float32BufferAttribute(new Float32Array(pos.length).map((_, i) => (i % 3 === 2 ? 1 : 0)), 3));
  g.setAttribute("uv", new THREE.Float32BufferAttribute(new Float32Array((pos.length / 3) * 2), 2));
  g.setAttribute("aM", new THREE.Float32BufferAttribute(am, 2));
  g.setAttribute("aDepth", new THREE.Float32BufferAttribute(dep, 1));
  g.setIndex(idx);
  return g;
}

/** A button that slides in a launch rail: flange, neck, head and screw recess. Axis along +x, base at x = 0. */
export function railButton(r: number, h: number): THREE.BufferGeometry {
  const p: [number, number][] = [
    [0, 0], [0, r * 0.98], [h * 0.02, r], [h * 0.26, r], [h * 0.3, r * 0.96], [h * 0.32, r * 0.6], [h * 0.62, r * 0.6], [h * 0.64, r * 0.96],
    [h * 0.68, r], [h * 0.95, r], [h, r * 0.93], [h, r * 0.52], [h * 0.86, r * 0.42], [h * 0.86, r * 0.2], [h * 0.7, r * 0.2], [h * 0.7, 0],
  ];
  const runs: TurnPoint[][] = [];
  for (let i = 1; i < p.length; i++) runs.push([{ x: p[i - 1][0], r: p[i - 1][1], d: 0 }, { x: p[i][0], r: p[i][1], d: 0 }]);
  const g = turn(runs, 0, 40, r);
  // turn() points the axis along −y; lay it along +x.
  g.rotateZ(Math.PI / 2);
  return g;
}
