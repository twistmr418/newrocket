import * as THREE from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import type { DetailMaps } from "./gfx/bake";
import { ghostMaterial, LOOKS, lookFor, NO_VALUE, paintOver, partMaterial, ResultStyle, type Look, type PartUniforms } from "./gfx/materials";
import { makeLivery, painted, type Livery } from "./gfx/livery";
import { OUTLINE_LAYER } from "./gfx/pipeline";
import { dress, finSolid, railButton, sectionFace, shell, sleeve, turn as turnRuns, wall, type TurnPoint } from "./gfx/solids";
import { hardware, type Hardware } from "./hardware";
import { HEAT, heatSpan, STATUS, STRESS, TURBO, utilSpan } from "./ramps";
import type { CadPart } from "./step";
import type { Decal, Geometry, GeoPart, SceneData, ScenePart, Station } from "./types";

const REDUCED = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export type ColourMode = "model" | "heat" | "stress" | "verdict";
/** Which temperature result the heat view shows. */
export type HeatQuantity = "surface" | "inner" | "flux";
/** Which strength result the stress view shows. */
export type StressQuantity = "stress" | "share" | "fe";

/** What a mesh stands for, for picking and colouring. */
interface PartMesh {
  mesh: THREE.Mesh;
  part: GeoPart;
  /** Inside the airframe: shown only in the cut-away. */
  internal: boolean;
  mat: THREE.MeshPhysicalMaterial;
  u: PartUniforms;
  /** The surface it wears for the flight, when the design has no paint of its own. */
  coat?: { mat: THREE.MeshPhysicalMaterial; u: PartUniforms };
  /** Where it sits in the assembled rocket. */
  home: THREE.Vector3;
  /** How it moves when taken apart: along the rocket (y), then outwards. */
  away: THREE.Vector3;
  out: THREE.Vector3;
  /** How far a fin reaches from the axis, m. */
  finTip?: number;
  ghost: THREE.Mesh | null;
  /** 1 solid, 0 gone; eased towards `want`. */
  fade: number;
  want: number;
  ghostWant: number;
  /** A turned part's outer and inner wall lines, for its cut face. */
  section?: { outer: TurnPoint[]; inner: (x: number) => number };
  cap?: THREE.Mesh;
}

/** A point fixed to a part's surface. */
export interface Spot {
  mesh: THREE.Mesh;
  part: number;
  local: THREE.Vector3;
  /** Which way the surface faces there, in the mesh's own frame. */
  normal: THREE.Vector3;
}

/** A point on the rocket and the result there. */
export interface Extreme extends Spot {
  value: number;
}

/** A picked point: the corners of its triangle and their weights. */
export interface Pin extends Spot {
  at: [number, number, number];
  w: [number, number, number];
}

/** The result now shown and its scale. */
export interface Shown {
  lo: number;
  hi: number;
  log: boolean;
  /** Its highest and lowest value on the parts in view now. */
  min: number | null;
  max: number | null;
}

/** Loads a decal image stored in the design file. */
export type DecalLoader = (name: string) => Promise<CanvasImageSource & { width: number; height: number } | null>;

/** The part's surface unrolled (canvas top = the part's front end),
 * painted, with the decal placed as OpenRocket places it: texture
 * coordinates s round and t along from the front, mapped by
 * T(-c) R T(c) S T(offset), then the edge mode; t' = 0 is the image's top
 * row. (Checked against OpenRocket's own render of its simple example.) */
function decalCanvas(img: CanvasImageSource & { width: number; height: number }, d: Decal, paint: [number, number, number, number], W = 1024, H = 512): HTMLCanvasElement {
  const src = document.createElement("canvas");
  src.width = img.width;
  src.height = img.height;
  const sctx = src.getContext("2d")!;
  sctx.drawImage(img, 0, 0);
  const pix = sctx.getImageData(0, 0, img.width, img.height).data;
  const out = document.createElement("canvas");
  out.width = W;
  out.height = H;
  const ctx = out.getContext("2d")!;
  const im = ctx.createImageData(W, H);
  const o = im.data;
  const [cr, cg, cb] = paint;
  const cos = Math.cos(d.rotation), sin = Math.sin(d.rotation);
  const edge = (t: number): number | null => {
    switch (d.edge) {
      case "REPEAT":
        return t - Math.floor(t);
      case "MIRROR": {
        const m = t - 2 * Math.floor(t / 2);
        return m > 1 ? 2 - m : m;
      }
      case "STICKER":
        return t < 0 || t > 1 ? null : t;
      default:
        return Math.min(1, Math.max(0, t));
    }
  };
  for (let py = 0; py < H; py++) {
    const t = (py + 0.5) / H;
    for (let px = 0; px < W; px++) {
      const u = (px + 0.5) / W;
      const su = d.scale[0] * (u + d.offset[0]) + d.center[0];
      const sv = d.scale[1] * (t + d.offset[1]) + d.center[1];
      const ru = edge(cos * su - sin * sv - d.center[0]);
      const rv = edge(sin * su + cos * sv - d.center[1]);
      const k = 4 * (py * W + px);
      let r = cr, g = cg, b = cb;
      if (ru !== null && rv !== null) {
        const ix = Math.min(img.width - 1, Math.floor(ru * img.width));
        const iy = Math.min(img.height - 1, Math.floor(rv * img.height));
        const q = 4 * (iy * img.width + ix);
        const a = pix[q + 3] / 255;
        r = pix[q] * a + r * (1 - a);
        g = pix[q + 1] * a + g * (1 - a);
        b = pix[q + 2] * a + b * (1 - a);
      }
      o[k] = r;
      o[k + 1] = g;
      o[k + 2] = b;
      o[k + 3] = 255;
    }
  }
  ctx.putImageData(im, 0, 0);
  return out;
}

function finShape(outline: [number, number][]): THREE.Shape {
  // Outline is (chord from the root leading edge, span); the fin's plane is
  // x = span outwards, y = down the rocket.
  const s = new THREE.Shape();
  outline.forEach(([c, h], i) => (i ? s.lineTo(h, -c) : s.moveTo(h, -c)));
  s.closePath();
  return s;
}

/** Linear interpolation in a sorted [t, v] table, clamped at the ends. */
function interp(table: [number, number][], t: number): number {
  if (!table.length) return NaN;
  if (t <= table[0][0]) return table[0][1];
  const last = table[table.length - 1];
  if (t >= last[0]) return last[1];
  let lo = 0;
  let hi = table.length - 1;
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if (table[mid][0] <= t) lo = mid;
    else hi = mid;
  }
  const [t0, v0] = table[lo];
  const [t1, v1] = table[hi];
  return v0 + ((v1 - v0) * (t - t0)) / (t1 - t0 || 1);
}


/** The two entries of a sorted list either side of `q`, and how far between them. */
export function bracket(v: ArrayLike<number>, q: number): [number, number, number] {
  const n = v.length - 1;
  if (n < 1 || q <= v[0]) return [0, 0, 0];
  if (q >= v[n]) return [n, n, 0];
  let lo = 0;
  let hi = n;
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if (v[mid] <= q) lo = mid;
    else hi = mid;
  }
  return [lo, hi, (q - v[lo]) / (v[hi] - v[lo] || 1)];
}
const lerpAt = (t: number[], v: number[], q: number) => {
  const [a, b, f] = bracket(t, q);
  return v[a] + (v[b] - v[a]) * f;
};

/** Loads are worked out up to apogee: past the last one there is nothing to show. */
const ended = (time: number[], t: number | null) => t != null && time.length > 0 && t > time[time.length - 1] + 0.05;

/** How each vertex of a part blends its heating stations. */
interface HeatField {
  sp: ScenePart;
  /** (station, around-index or −1) for each source. */
  sources: [number, number][];
  idx: Uint32Array;
  w: Float32Array;
  per: number;
}

type Layer = "surface" | "mid" | "inner" | "flux";

/** A solved quantity at every source at time `t` (peak when null): once per frame, not per vertex. Null when the solver did not report it. */
function sourceValues(f: HeatField, sp: ScenePart, t: number | null, what: Layer): Float64Array | null {
  const out = new Float64Array(f.sources.length);
  const hits = new Map<number, [number, number, number]>();
  for (let j = 0; j < f.sources.length; j++) {
    const [si, k] = f.sources[j];
    const s: Station = sp.stations[si];
    const round = k >= 0 ? s.around?.[k] : undefined;
    const series = round ? round[what] : what === "surface" ? null : s[what];
    if (what !== "surface" && !series) return null;
    if (t == null) {
      if (what === "surface") out[j] = round ? round.peak : s.peak;
      else {
        let m = -Infinity;
        for (const v of series!) if (v > m) m = v;
        out[j] = m;
      }
      continue;
    }
    let hit = hits.get(si);
    if (!hit) {
      hit = bracketTime(s.history, t);
      hits.set(si, hit);
    }
    const [a, b, g] = hit;
    const v0 = series ? series[a] ?? s.history[a][1] : s.history[a][1];
    const v1 = series ? series[b] ?? s.history[b][1] : s.history[b][1];
    out[j] = v0 + (v1 - v0) * g;
  }
  return out;
}

function bracketTime(h: [number, number][], t: number): [number, number, number] {
  const n = h.length - 1;
  if (t <= h[0][0]) return [0, 0, 0];
  if (t >= h[n][0]) return [n, n, 0];
  let lo = 0;
  let hi = n;
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if (h[mid][0] <= t) lo = mid;
    else hi = mid;
  }
  return [lo, hi, (t - h[lo][0]) / (h[hi][0] - h[lo][0] || 1)];
}

function heatAt(f: HeatField, vals: Float64Array, i: number): number {
  let v = 0;
  const o = i * f.per;
  for (let k = 0; k < f.per; k++) v += f.w[o + k] * vals[f.idx[o + k]];
  return v;
}

/** The value a result shows at a point of the model. */
interface Sampler {
  (i: number): number;
}

const ease = (k: number) => k * k * (3 - 2 * k);

export interface RocketOptions {
  details: DetailMaps;
  /** Segments round a tube. */
  roundness: number;
  /** Meshes of parts imported from STEP files, by part index, in rocket
   * coordinates from the part's front end (see step.ts). */
  cad?: Map<number, CadPart>;
  decals?: DecalLoader;
}

export class Rocket {
  readonly group = new THREE.Group();
  readonly length: number;
  readonly radius: number;
  readonly style = new ResultStyle();
  /** The result now shown, for the legend and markers. */
  shown: Shown | null = null;
  heatQuantity: HeatQuantity = "surface";
  stressQuantity: StressQuantity = "share";
  private meshes: PartMesh[] = [];
  private byIndex = new Map<number, PartMesh[]>();
  private byMesh = new Map<THREE.Object3D, PartMesh>();
  private mode: ColourMode = "model";
  private dataWant = 0;
  private xray = false;
  private fullSection = false;
  /** 0 closed to 1 cut to the axis. */
  private cutOpen = 0;
  /** Cut-away: removes the half of the airframe nearer the camera. */
  readonly cut = new THREE.Plane(new THREE.Vector3(1, 0, 0), 1e9);
  /** Keep the cut where it is instead of facing the camera. */
  cutLocked = false;
  private cutNormal = new THREE.Vector3(0, 0, -1);
  private caps = new THREE.Group();
  private explode = 0;
  private explodeWant = 0;
  private solo: Set<number> | null = null;
  private soloGhost = true;
  private selected: number | null = null;
  private hovered: number | null = null;
  private motors: { group: THREE.Group; away: number; ends: [number, number]; home: THREE.Vector3; out: number; wide: number }[] = [];
  private details: DetailMaps;
  private seg: number;
  private deflTex: THREE.DataTexture | null = null;
  /** Motor nozzle exits, in rocket coordinates: [x, y, z, exit radius]. */
  readonly nozzles: [number, number, number, number][] = [];
  /** Aft-most nozzle exit along the rocket. */
  readonly nozzleY: number;

  constructor(readonly geo: Geometry, opts: RocketOptions) {
    this.details = opts.details;
    this.seg = opts.roundness;
    this.length = geo.length;
    this.radius = geo.max_radius;
    this.style.uniforms.uLen.value = geo.length;
    const L = geo.length;
    const byIdx = new Map(geo.parts.map((q) => [q.index, q] as const));
    for (const p of geo.parts) {
      // Mass-only parts (eye bolts, cords, retainers...) get a model from their name.
      const printed = opts.cad?.get(p.index);
      const hw = printed
        ? cadHardware(printed, L - p.x, this.bayRadius(p, byIdx))
        : p.shape === "other"
          ? hardware(p, L, this.bayRadius(p, byIdx), p.parent != null ? byIdx.get(p.parent) ?? null : null)
          : null;
      const built = hw ? { meshes: hw.meshes, section: undefined } : this.build(p, L);
      if (!built) continue;
      // Pods and side boosters: one copy beside the body for each pod.
      const base = built.meshes.map((m) => m.position.clone());
      const all = p.offsets
        ? p.offsets.flatMap(([dx, dz], k) =>
            built.meshes.map((m, j) => {
              const c = k === 0 ? m : m.clone();
              c.position.set(base[j].x + dx, base[j].y, base[j].z + dz);
              return c;
            }),
          )
        : built.meshes;
      const internal = hw ? !hw.external : !(p.shape === "body" || p.shape === "fins" || p.shape === "tubefins" || p.shape === "lug" || p.shape === "railbutton");
      const look: Look = hw ? hw.look : paintOver(p, lookFor(p));
      for (const mesh of all) {
        const mat = this.material(look, mesh);
        mat.side = p.shape === "recovery" || hw ? THREE.DoubleSide : THREE.FrontSide;
        mesh.userData.index = p.index;
        mesh.castShadow = true;
        mesh.receiveShadow = true;
        if (p.shape === "fins") (mat.userData.u as PartUniforms).uRound.value = 0;
        const pm: PartMesh = {
          mesh, part: p, internal, mat, u: mat.userData.u as PartUniforms, home: mesh.position.clone(), away: new THREE.Vector3(), out: new THREE.Vector3(), ghost: null,
          finTip: mesh.userData.fin ? (mesh.userData.fin as { tip: number }).tip : undefined,
          fade: internal ? 0 : 1, want: internal ? 0 : 1, ghostWant: 0, section: p.offsets ? undefined : built.section,
        };
        this.attributes(mesh.geometry);
        if (!hw && opts.decals && (p.shape === "body" || p.shape === "fins") && p.appearance?.decal) void this.decal(pm, p.appearance.decal, opts.decals);
        this.meshes.push(pm);
        this.byMesh.set(mesh, pm);
        const list = this.byIndex.get(p.index) ?? [];
        list.push(pm);
        this.byIndex.set(p.index, list);
        this.group.add(mesh);
      }
    }
    this.nozzleY = this.buildMotors(L);
    this.group.add(this.caps);
    this.planExplode();
    this.place();
    this.refreshVisibility(true);
  }

  private material(look: Look, mesh: THREE.Mesh): THREE.MeshPhysicalMaterial {
    const mat = partMaterial(look, this.details, this.style);
    mesh.material = mat;
    mesh.updateMatrix();
    (mat.userData.u as PartUniforms).uToRocket.value.copy(mesh.matrix);
    // A whole number of repeats round the part, so its seam doesn't show.
    const circ = mesh.geometry.userData.circ as number | undefined;
    if (circ) (mat.userData.u as PartUniforms).uTile.value.x = circ / Math.max(1, Math.round(circ / look.tile[0]));
    return mat;
  }

  private livery: Livery | null = null;
  private dressed = false;

  /** Put the flight paint on, or take it off again. `turn`: which way its lettering faces, rad. */
  setLivery(on: boolean, turn = 0, width = 4096) {
    this.style.uniforms.uTurn.value = turn;
    on &&= !painted(this.geo);
    if (on === this.dressed) return;
    this.dressed = on;
    if (on) this.livery ??= makeLivery(this.geo, width);
    for (const pm of this.meshes) {
      const p = pm.part;
      if (pm.internal || p.offsets || p.appearance || !(p.shape === "body" || p.shape === "fins")) continue;
      if (on && !pm.coat) {
        const mat = partMaterial({ ...LOOKS.gelcoat, color: "#ffffff", bump: 0.05, tint: 0.12, vary: 0.2, roughness: 0.28, clearcoat: 1, clearcoatRoughness: 0.05 }, this.details, this.style, this.livery);
        mat.side = pm.mat.side;
        // Everything but the surface itself is shared, so results, fades and bends carry over.
        const own = mat.userData.u as PartUniforms;
        const u: PartUniforms = { ...pm.u, uDetail: own.uDetail, uTile: own.uTile, uAmt: own.uAmt };
        Object.assign(own, u);
        pm.coat = { mat, u: own };
      }
      if (!pm.coat) continue;
      [pm.mat, pm.coat.mat] = [pm.coat.mat, pm.mat];
      [pm.u, pm.coat.u] = [pm.coat.u, pm.u];
      pm.mesh.material = pm.mat;
    }
    this.refreshVisibility();
  }

  /** Room for results on every vertex (filled when a check is shown). */
  private attributes(g: THREE.BufferGeometry) {
    dress(g);
    const n = g.getAttribute("position").count;
    if (!g.getAttribute("aVal")) g.setAttribute("aVal", new THREE.BufferAttribute(new Float32Array(n).fill(NO_VALUE), 1));
    if (!g.getAttribute("aGrid")) g.setAttribute("aGrid", new THREE.BufferAttribute(new Float32Array(n * 2).fill(0.5), 2));
    if (!g.getAttribute("aFin")) g.setAttribute("aFin", new THREE.BufferAttribute(new Float32Array(n), 1));
  }

  /** Motor cases with their closures and graphite nozzles; the nozzle shows from behind. */
  private buildMotors(L: number): number {
    let aft = Infinity;
    for (const m of this.geo.motors) {
      for (const [dx, dz] of m.offsets ?? [[0, 0]]) {
        const g = new THREE.Group();
        const x1 = m.x + m.length;
        const rt = m.radius * 0.2;
        const re = Math.min(m.radius * 0.62, rt * 2.3);
        const add = (geo: THREE.BufferGeometry, look: Look) => {
          geo.userData.circ = 2 * Math.PI * m.radius;
          this.attributes(geo);
          const mesh = new THREE.Mesh(geo);
          this.material(look, mesh);
          (mesh.material as THREE.MeshPhysicalMaterial).side = THREE.DoubleSide;
          mesh.castShadow = mesh.receiveShadow = true;
          mesh.userData.motor = true;
          g.add(mesh);
        };
        const lip = Math.min(0.006, m.length * 0.04);
        add(sleeve(m.x, x1 - lip, m.radius * 0.995, m.radius * 0.88, L, 64), LOOKS.anodised);
        add(sleeve(x1 - lip * 2.4, x1 - lip * 0.2, m.radius * 1.04, m.radius * 0.72, L, 64), { ...LOOKS.anodised, color: "#7d1712" });
        add(sleeve(m.x - 0.001, m.x + lip * 1.5, m.radius * 0.9, 0, L, 64), LOOKS.aluminium);
        // Nozzle: converges to the throat, then opens to the exit.
        const n: TurnPoint[] = [];
        const back = x1 + lip * 0.5;
        const len = m.radius * 1.5;
        for (let i = 0; i <= 20; i++) {
          const k = i / 20;
          const x = back - len + len * k;
          const r = k < 0.35 ? rt + (m.radius * 0.6 - rt) * (1 - k / 0.35) ** 2 : rt + (re - rt) * ((k - 0.35) / 0.65) ** 0.85;
          n.push({ x, r, d: 0 });
        }
        const inner = [...n].reverse();
        const nozzle = [inner, [{ x: back, r: re, d: 0 }, { x: back, r: m.radius * 0.72, d: 0 }].reverse(), [{ x: back - len, r: m.radius * 0.72, d: 0 }, { x: back, r: m.radius * 0.72, d: 0 }]];
        const ng = turnRuns(nozzle, L, 64, m.radius);
        add(ng, LOOKS.graphite);
        g.position.set(dx, 0, dz);
        this.group.add(g);
        this.motors.push({ group: g, away: 0, ends: [L - back, L - m.x], home: new THREE.Vector3(dx, 0, dz), out: 0, wide: m.radius });
        this.nozzles.push([dx, L - back, dz, re]);
      }
      aft = Math.min(aft, L - (m.x + m.length));
    }
    return Number.isFinite(aft) ? aft : 0;
  }

  /** Wraps a body part in its decal, over its paint. */
  private async decal(pm: PartMesh, d: Decal, load: DecalLoader) {
    const img = await load(d.image).catch(() => null);
    if (!img || !img.width || !img.height) return;
    const p = pm.part;
    const paint = p.appearance?.paint ?? [255, 255, 255, 255];
    const tex = new THREE.CanvasTexture(decalCanvas(img, d, paint));
    tex.colorSpace = THREE.SRGBColorSpace;
    tex.anisotropy = 8;
    // Texture coordinates as OpenRocket's: s, and t from the front (body)
    // or the root (fins); the canvas's top row is t = 0, so v = 1 - t.
    const g = pm.mesh.geometry;
    const uv = g.getAttribute("uv");
    if (!uv) return;
    if (p.shape === "body") {
      // s round the part, as the lathe gives it.
      const pos = g.getAttribute("position");
      const top = this.length - p.x;
      for (let i = 0; i < pos.count; i++) uv.setY(i, p.length > 0 ? 1 - (top - pos.getY(i)) / p.length : 0);
    } else {
      // Fin faces carry their outline coordinates (span, -chord); s runs
      // along the chord from the leading edge, t out from the root.
      const o = p.outline ?? [];
      const cs = o.map(([c]) => c), hs = o.map(([, h]) => h);
      const [c0, c1, h0, h1] = [Math.min(...cs), Math.max(...cs), Math.min(...hs), Math.max(...hs)];
      if (o.length < 3 || c1 - c0 <= 0 || h1 - h0 <= 0) return;
      // Fins of a set share one geometry: map it once.
      if (!g.userData.finUv) {
        g.userData.finUv = true;
        for (let i = 0; i < uv.count; i++) {
          const sc = (-uv.getY(i) - c0) / (c1 - c0);
          const t = (uv.getX(i) - h0) / (h1 - h0);
          uv.setXY(i, sc, 1 - t);
        }
      }
    }
    uv.needsUpdate = true;
    pm.mat.map = tex;
    pm.mat.color.set("#ffffff");
    pm.mat.needsUpdate = true;
  }

  /** Inside radius of the tube a part sits in: its parent's, or the nearest tube's. */
  private bayRadius(p: GeoPart, byIdx: Map<number, GeoPart>): number {
    let q = p.parent != null ? byIdx.get(p.parent) : undefined;
    while (q) {
      if (q.inner_radius && q.inner_radius > 0) return q.inner_radius;
      if (q.profile?.length) {
        // Nose cone or transition: its radius at the part's position, less a wall.
        const r = Math.max(...q.profile.map(([, rr]) => rr));
        return r * 0.85;
      }
      q = q.parent != null ? byIdx.get(q.parent) : undefined;
    }
    return this.radius * 0.85;
  }

  private build(p: GeoPart, L: number): { meshes: THREE.Mesh[]; section?: PartMesh["section"] } | null {
    const seg = this.seg;
    const meshOf = (g: THREE.BufferGeometry, circ?: number) => {
      if (circ) g.userData.circ = circ;
      return new THREE.Mesh(g);
    };
    switch (p.shape) {
      case "body": {
        if (!p.profile || p.profile.length < 2) return null;
        const t = p.thickness ?? 0.001;
        const rmax = Math.max(...p.profile.map((q) => q[1]));
        const { outer } = wall(p.profile, t, 0.008);
        return { meshes: [meshOf(shell(p.profile, t, L, seg), 2 * Math.PI * rmax)], section: { outer, inner: (x) => { const r = radiusIn(outer, x); return r > t * 1.02 ? r - t : 0; } } };
      }
      case "fins": {
        if (!p.outline || !p.count) return null;
        const t = p.thickness ?? 0.002;
        let geom = finSolid(p.outline, t, p.cross_section ?? "square");
        if (!geom) {
          // An outline that folds back on itself: a plain plate.
          geom = new THREE.ExtrudeGeometry(finShape(p.outline), { depth: t, bevelEnabled: false, curveSegments: 24 });
          geom.translate(0, 0, -t / 2);
          dress(geom);
        }
        if (p.tab && p.tab.height > 0 && p.tab.length > 0) {
          // Through-the-wall tab: from the root down into the body, seen in the cut-away.
          const tab: THREE.BufferGeometry = new THREE.BoxGeometry(p.tab.height, p.tab.length, t);
          tab.translate(-p.tab.height / 2, -(p.tab.front + p.tab.length / 2), 0);
          geom = mergeGeometries([geom, dress(tab)]) ?? geom;
        }
        const out: THREE.Mesh[] = [];
        const root = p.root_radius ?? this.radius;
        for (let i = 0; i < p.count; i++) {
          const m = new THREE.Mesh(geom);
          const a = (p.roll ?? 0) + (2 * Math.PI * i) / p.count;
          const pivot = new THREE.Group();
          m.position.set(root, L - p.x, 0);
          m.rotation.x = p.cant ?? 0;
          pivot.rotation.y = a;
          pivot.updateMatrixWorld(true);
          // Bake the pivot into the mesh so each fin is one object.
          m.applyMatrix4(pivot.matrix);
          m.userData.fin = { root, tip: root + Math.max(0, ...(p.outline ?? []).map((o) => o[1])), out: new THREE.Vector3(Math.cos(a), 0, -Math.sin(a)) };
          out.push(m);
        }
        return { meshes: out };
      }
      case "tubefins": {
        const r = p.outer_radius ?? 0.01;
        const ri = p.inner_radius && p.inner_radius < r ? p.inner_radius : r * 0.93;
        const g = sleeve(0, p.length, r, ri, 0, 48);
        g.userData.circ = 2 * Math.PI * r;
        const count = p.count ?? 6;
        const out: THREE.Mesh[] = [];
        for (let i = 0; i < count; i++) {
          const m = new THREE.Mesh(g);
          const a = (p.roll ?? 0) + (2 * Math.PI * i) / count;
          const d = (p.root_radius ?? this.radius) + r;
          m.position.set(Math.cos(a) * d, L - p.x, Math.sin(a) * d);
          m.userData.fin = { root: d, tip: d + r, out: new THREE.Vector3(Math.cos(a), 0, Math.sin(a)) };
          out.push(m);
        }
        return { meshes: out };
      }
      case "tube":
      case "lug": {
        const ro = p.outer_radius ?? 0;
        if (!(ro > 0 && p.length > 0)) return null;
        const ri = p.inner_radius && p.inner_radius < ro ? p.inner_radius : ro * 0.92;
        const lug = p.shape === "lug";
        const m = meshOf(sleeve(p.x, p.x + p.length, ro, ri, L, lug ? 40 : seg), 2 * Math.PI * ro);
        if (lug) m.position.x = this.radius + ro;
        return { meshes: [m], section: lug ? undefined : flatSection(p.x, p.x + p.length, ro, ri) };
      }
      case "ring": {
        const ro = p.outer_radius ?? 0;
        if (!(ro > 0)) return null;
        const h = Math.max(p.length, 0.002);
        const ri = p.inner_radius ?? 0;
        return { meshes: [meshOf(sleeve(p.x, p.x + h, ro, ri, L, seg), 2 * Math.PI * ro)], section: flatSection(p.x, p.x + h, ro, ri) };
      }
      case "recovery": {
        const m = new THREE.Mesh(packedCloth(Math.max(0.004, Math.min(this.radius * 0.8, p.length * 0.35)), p.length));
        m.position.y = L - (p.x + p.length / 2);
        return { meshes: [m] };
      }
      case "railbutton": {
        const m = new THREE.Mesh(railButton(p.outer_radius ?? 0.005, p.height ?? 0.008));
        m.rotation.y = Math.PI;
        m.position.set(-this.radius, L - p.x, 0);
        return { meshes: [m] };
      }
      default:
        return null;
    }
  }

  meshList(): THREE.Mesh[] {
    return this.meshes.filter((m) => m.mesh.visible && m.want > 0.5).map((m) => m.mesh);
  }

  // ---------- moving parts about ----------

  private shift = new Map<number, number>();

  /** A part and everything inside it. */
  family(index: number): number[] {
    const out = [index];
    for (let k = 0; k < out.length; k++) for (const q of this.geo.parts) if (q.parent === out[k]) out.push(q.index);
    return out;
  }

  /** Preview a part (and what's inside it) moved `dy` along the rocket, towards the nose for +dy. */
  previewShift(indices: number[], dy: number) {
    for (const i of indices) this.shift.set(i, dy);
    this.place();
  }

  endShift() {
    this.shift.clear();
    this.place();
  }

  /**
   * Where everything goes when the rocket is taken apart: the airframe opens
   * along its axis, and what was inside is laid out in rows beside it, each
   * part level with the place it came from. Fins and lugs stand off outwards.
   */
  private planExplode() {
    const parts = this.geo.parts;
    const R = this.radius;
    const shells = parts.filter((p) => p.shape === "body").sort((a, b) => a.x - b.x);
    const gap = Math.max(this.length * 0.022, R * 0.55);
    const host = (p: GeoPart): GeoPart | null => {
      let q: GeoPart | undefined = p;
      while (q && q.shape !== "body") q = q.parent != null ? parts.find((r) => r.index === q!.parent) : undefined;
      return q ?? null;
    };
    const outside = (p: GeoPart) => ["fins", "tubefins", "lug", "railbutton"].includes(p.shape);
    // Shells only ever move aft of where they were, just clear of the one before.
    const aft = new Map<number, number>();
    let cursor = -Infinity;
    for (const s of shells) {
      const at = Math.max(s.x, cursor + gap);
      aft.set(s.index, at - s.x);
      cursor = at + s.length;
    }
    const spread = cursor === -Infinity ? 0 : cursor - this.length;
    // Rows beside the axis, filled longest part first so small ones gather round.
    const rows: [number, number][][] = [];
    const reach = Math.max(R, ...this.meshes.filter((m) => m.finTip).map((m) => m.finTip!));
    const lay = (x: number, len: number): number => {
      const pad = R * 0.35;
      const [a, b] = [x - pad, x + Math.max(len, 0.003) + pad];
      let k = rows.findIndex((row) => row.every(([c, d]) => b <= c || a >= d));
      if (k < 0) k = rows.push([]) - 1;
      rows[k].push([a, b]);
      return reach + R * (2.2 + 4 * k);
    };
    const beside = new Map<number, number>();
    const inner = parts.filter((p) => p.shape !== "body" && !outside(p) && this.byIndex.has(p.index) && host(p));
    for (const p of [...inner].sort((a, b) => b.length - a.length)) {
      const slide = aft.get(host(p)!.index)!;
      aft.set(p.index, slide);
      beside.set(p.index, lay(p.x + slide, p.length));
    }
    for (const pm of this.meshes) {
      const p = pm.part;
      const h = host(p);
      const slide = aft.get(p.index) ?? (h ? aft.get(h.index)! : 0);
      pm.away.set(0, spread / 2 - slide, 0);
      pm.out.copy(this.bench).multiplyScalar(beside.get(p.index) ?? 0);
      const fin = pm.mesh.userData.fin as { out: THREE.Vector3 } | undefined;
      if (fin) pm.out.addScaledVector(fin.out, R * 1.1);
      if (p.shape === "lug") pm.out.x += R * 1.2;
      if (p.shape === "railbutton") pm.out.x -= R * 1.2;
    }
    for (const m of this.motors) {
      const x = this.length - m.ends[1];
      const s = shells.filter((q) => q.x <= x + (m.ends[1] - m.ends[0]) / 2).pop();
      const slide = s ? aft.get(s.index)! : 0;
      m.away = spread / 2 - slide;
      m.out = lay(x + slide, m.ends[1] - m.ends[0]);
    }
  }

  /** Which way, in the rocket's frame, is down when it lies on the bench. */
  private bench = new THREE.Vector3(1, 0, 0);
  setBench(down: THREE.Vector3) {
    if (this.bench.distanceToSquared(down) < 1e-8) return;
    this.bench.copy(down);
    this.planExplode();
    this.place();
  }

  /** How far apart it is now, 0 to 1. */
  get apart(): number {
    return this.explode;
  }

  /** The laid-out parts, for their names: where each is now and where it came from, in the rocket's frame. */
  laidOut(): { index: number | null; box: THREE.Box3; from: THREE.Vector3 | null }[] {
    const out: { index: number | null; box: THREE.Box3; from: THREE.Vector3 | null }[] = [];
    const seen = new Map<number, THREE.Box3>();
    const one = new THREE.Vector3(1, 1, 1);
    for (const pm of this.meshes) {
      if (pm.want < 1) continue;
      const g = pm.mesh.geometry;
      if (!g.boundingBox) g.computeBoundingBox();
      const b = g.boundingBox!.clone().applyMatrix4(new THREE.Matrix4().compose(pm.mesh.position, pm.mesh.quaternion, one));
      const have = seen.get(pm.part.index);
      if (have) {
        have.union(b);
        continue;
      }
      seen.set(pm.part.index, b);
      const inside = pm.internal && pm.out.lengthSq() > 0;
      out.push({ index: pm.part.index, box: b, from: inside ? b.getCenter(new THREE.Vector3()).setX(0).setZ(0) : null });
    }
    if (!this.solo) {
      for (const m of this.motors) {
        const b = new THREE.Box3().setFromCenterAndSize(m.group.position.clone().setY(m.group.position.y + (m.ends[0] + m.ends[1]) / 2), new THREE.Vector3(m.wide * 2, m.ends[1] - m.ends[0], m.wide * 2));
        out.push({ index: null, box: b, from: b.getCenter(new THREE.Vector3()).setX(0).setZ(0) });
      }
    }
    return out;
  }

  private place() {
    const n = this.meshes.length;
    // The airframe opens first, then what was inside comes out beside it.
    const open = (k: number) => ease(Math.min(1, k / 0.72));
    const side = (k: number) => ease(Math.min(1, Math.max(0, (k - 0.3) / 0.7)));
    this.meshes.forEach((pm, i) => {
      const lag = 0.12 * (i / Math.max(1, n));
      const k = Math.min(1, Math.max(0, this.explode - lag * (1 - this.explode)));
      pm.mesh.position.copy(pm.home).addScaledVector(pm.away, open(k)).addScaledVector(pm.out, side(k));
      pm.mesh.position.y += this.shift.get(pm.part.index) ?? 0;
      pm.mesh.updateMatrix();
      if (this.explode === 0) pm.u.uToRocket.value.copy(pm.mesh.matrix);
      if (pm.ghost) {
        pm.ghost.position.copy(pm.mesh.position);
        pm.ghost.quaternion.copy(pm.mesh.quaternion);
      }
      if (pm.cap) {
        pm.cap.position.y = pm.mesh.position.y - (pm.part.shape === "recovery" ? 0 : pm.home.y);
        pm.cap.visible &&= this.explode === 0 || pm.out.lengthSq() === 0;
      }
    });
    for (const m of this.motors) m.group.position.copy(m.home).addScaledVector(this.bench, m.out * side(this.explode)).setY(m.away * open(this.explode));
  }

  setExplode(k: number, now = false) {
    this.explodeWant = Math.min(1, Math.max(0, k));
    if (now) this.explode = this.explodeWant;
    this.refreshVisibility(now);
    if (now) this.place();
  }

  get exploded(): number {
    return this.explodeWant;
  }

  /** Show only these parts, the rest gone or as pale outlines. Null shows everything again. */
  isolate(index: number | null, ghost = true) {
    this.solo = index == null ? null : new Set(this.family(index));
    this.soloGhost = ghost;
    this.refreshVisibility();
  }

  get isolated(): boolean {
    return this.solo != null;
  }

  private seeThrough = false;
  /** Turn the airframe to a pale outline, so what is inside shows. */
  setSeeThrough(on: boolean) {
    this.seeThrough = on;
    this.refreshVisibility();
  }

  /** Parts that hide others: the outer skin. */
  private cover(p: GeoPart): boolean {
    return p.shape === "body";
  }

  /** The space parts will take up once every move in progress has finished, in the rocket's own frame. */
  bounds(index: number | null): THREE.Box3 {
    const out = new THREE.Box3();
    const only = index == null ? null : new Set(this.family(index));
    const m = new THREE.Matrix4();
    for (const pm of this.meshes) {
      if (only ? !only.has(pm.part.index) : pm.want < 1 && pm.ghostWant < 1) continue;
      const g = pm.mesh.geometry;
      if (!g.boundingBox) g.computeBoundingBox();
      m.compose(pm.home.clone().addScaledVector(pm.away, this.explodeWant).addScaledVector(pm.out, this.explodeWant), pm.mesh.quaternion, new THREE.Vector3(1, 1, 1));
      out.union(g.boundingBox!.clone().applyMatrix4(m));
    }
    if (!only && !this.solo) {
      for (const q of this.motors) for (const y of q.ends) out.expandByPoint(this.bench.clone().multiplyScalar((q.out + q.wide) * this.explodeWant).setY(y + q.away * this.explodeWant));
    }
    return out;
  }

  // ---------- coming apart ----------

  private split: THREE.Group[] = [];

  /**
   * Put the parts between each pair of heights (from the base, m) into their
   * own group, so sections can move apart under parachutes. `stowed`: parts
   * that have come out and are drawn by the recovery rig instead.
   */
  splitAt(planes: number[]): THREE.Group[] {
    this.rejoin();
    if (!planes.length) return [];
    this.split = [...planes, Infinity].map(() => {
      const g = new THREE.Group();
      g.matrixAutoUpdate = false;
      this.group.add(g);
      return g;
    });
    const owner = (p: GeoPart): number => {
      // A coupler, and what is fixed in it, stays with the section it is listed in.
      let q: GeoPart | undefined = p;
      while (q && q.shape !== "body" && q.parent != null) q = this.geo.parts.find((r) => r.index === q!.parent) ?? undefined;
      const b = q ?? p;
      const y = this.length - (b.x + b.length / 2);
      return planes.filter((v) => y > v).length;
    };
    for (const pm of this.meshes) {
      const g = this.split[owner(pm.part)];
      g.add(pm.mesh);
      if (pm.ghost) g.add(pm.ghost);
    }
    for (const m of this.motors) this.split[0].add(m.group);
    this.refreshVisibility(true);
    return this.split;
  }

  rejoin() {
    if (!this.split.length) return;
    for (const g of this.split) {
      for (const c of [...g.children]) this.group.add(c);
      this.group.remove(g);
    }
    this.split = [];
    this.gone = null;
    this.refreshVisibility(true);
  }

  private gone: Set<number> | null = null;
  /** Hide packed parts once they are out. */
  stow(out: Set<number> | null) {
    if (out === this.gone) return;
    this.gone = out;
    this.refreshVisibility(true);
  }

  // ---------- cut-away ----------

  /**
   * The part a click lands on. In the cut-away, the removed half of the
   * shell can't be hit, and parts inside win over the shell behind them,
   * so motor tubes, rings and recovery gear can be picked; in the normal
   * view only the outside shows, so the outer shell is picked.
   */
  choose(hits: THREE.Intersection[]): THREE.Intersection | null {
    const live = hits.filter((h) => {
      const pm = this.byMesh.get(h.object);
      if (!pm) return false;
      return !(this.isCut(pm) && this.cut.distanceToPoint(h.point) < 0);
    });
    if (this.xray) {
      const inner = live.find((h) => this.byMesh.get(h.object)?.internal);
      if (inner) return inner;
    }
    return live[0] ?? null;
  }

  private isCut(pm: PartMesh): boolean {
    return this.xray && (pm.part.shape === "body" || (this.fullSection && pm.section != null));
  }

  get cutaway(): boolean {
    return this.xray;
  }

  setXray(on: boolean) {
    this.xray = on;
    this.refreshVisibility();
    // What counts as the highest and lowest value changes with what can be seen.
    this.recolour();
  }

  /** Cut everything that is turned (rings, couplers, tubes), not just the airframe. */
  setFullSection(on: boolean) {
    this.fullSection = on;
    this.refreshVisibility();
  }

  private refreshVisibility(now = false) {
    const open = this.xray || this.explodeWant > 0.001 || this.solo != null || this.seeThrough || this.split.length > 0;
    let shown = false;
    for (const pm of this.meshes) {
      const inSolo = !this.solo || this.solo.has(pm.part.index);
      const glass = this.seeThrough && !pm.internal && this.cover(pm.part) && !this.solo;
      const here = !this.gone?.has(pm.part.index);
      const before = pm.want;
      pm.want = inSolo && !glass && (!pm.internal || open) && here ? 1 : 0;
      pm.ghostWant = (glass || (!inSolo && this.soloGhost && !pm.internal)) && here ? 1 : 0;
      if (pm.want > before) shown = true;
      if (now) pm.fade = pm.want;
      const cut = this.isCut(pm);
      const was = pm.mat.clippingPlanes?.length ?? 0;
      pm.mat.clippingPlanes = cut || (was && this.cutOpen > 0.001 && pm.section) ? [this.cut] : null;
      if (was !== (pm.mat.clippingPlanes?.length ?? 0)) pm.mat.needsUpdate = true;
      if (cut && !pm.cap && pm.section) this.addCap(pm);
      if (pm.cap) pm.cap.userData.on = cut;
    }
    for (const m of this.motors) m.group.visible = !this.solo;
    // Parts coming into view need their colours.
    if (shown && this.last.scene) this.recolour();
  }

  private addCap(pm: PartMesh) {
    const s = pm.section!;
    const g = sectionFace(s.outer, s.inner, this.length);
    this.attributes(g);
    const base = pm.mat;
    // The cut face is the raw stock: no paint, no gloss.
    const mat = this.material({ ...lookFor(pm.part), clearcoat: 0, sheen: 0 }, new THREE.Mesh(g));
    mat.side = THREE.DoubleSide;
    mat.roughness = 0.7;
    if (mat.metalness > 0.5) mat.roughness = 0.35;
    mat.color.multiplyScalar(0.9);
    mat.polygonOffset = true;
    mat.polygonOffsetFactor = -1;
    void base;
    pm.cap = new THREE.Mesh(g, mat);
    pm.cap.receiveShadow = true;
    pm.cap.visible = false;
    this.caps.add(pm.cap);
    this.recolour();
    this.place();
  }

  /** Point the cut-away at the camera: the near half of the shell is removed. */
  updateCut(camera: THREE.Camera) {
    if (!this.xray && this.cutOpen <= 0) return;
    const axis = new THREE.Vector3(0, 1, 0).transformDirection(this.group.matrixWorld);
    const origin = new THREE.Vector3().setFromMatrixPosition(this.group.matrixWorld);
    if (!this.cutLocked) {
      const toCam = camera.position.clone().sub(origin);
      const n = toCam.sub(axis.clone().multiplyScalar(toCam.dot(axis)));
      if (n.lengthSq() > 1e-10) {
        const inv = new THREE.Matrix4().copy(this.group.matrixWorld).invert();
        this.cutNormal.copy(n.normalize().negate()).transformDirection(inv);
        this.cutNormal.y = 0;
        this.cutNormal.normalize();
      }
    }
    const n = this.cutNormal.clone().transformDirection(this.group.matrixWorld);
    // The plane slides in from outside the rocket to its axis as it opens.
    const off = (1 - ease(this.cutOpen)) * this.radius * 1.25;
    this.cut.setFromNormalAndCoplanarPoint(n, origin.clone().addScaledVector(n, -off));
    // Section faces turn with the plane (they lie in local x–y).
    this.caps.rotation.y = Math.atan2(-this.cutNormal.x, -this.cutNormal.z);
  }

  /** Turn a locked cut about the rocket's axis, rad. */
  turnCut(angle: number) {
    this.cutLocked = true;
    this.cutNormal.set(Math.sin(angle), 0, Math.cos(angle));
  }

  /** Let the cut face the camera again. */
  freeCut() {
    this.cutLocked = false;
  }

  /** Where the cut plane stands now, rad. */
  get cutAngle(): number {
    return Math.atan2(this.cutNormal.x, this.cutNormal.z);
  }

  // ---------- each frame ----------

  /** How bright the scene's light makes a white surface, how strongly it shapes the result colours, and how much of it fills the shade. */
  setLight(full: number, relief: number, fill = 1) {
    this.style.uniforms.uLight.value = 1 / Math.max(1e-3, full);
    this.style.uniforms.uRelief.value = relief;
    this.style.uniforms.uFill.value = fill;
  }

  /** Ease whatever is changing. True while something still moves. */
  update(dt: number): boolean {
    let busy = false;
    const k = 1 - Math.exp(-dt / 0.11);
    const near = (a: number, b: number) => Math.abs(a - b) < 0.004;
    const u = this.style.uniforms;
    const go = (v: number, w: number) => {
      if (near(v, w)) return w;
      busy = true;
      return v + (w - v) * k;
    };
    // Results sweep on from the nose at an even pace, and off again a little quicker.
    if (u.uData.value !== this.dataWant) {
      const d = u.uData.value;
      u.uData.value = REDUCED ? this.dataWant : this.dataWant > d ? Math.min(1, d + dt / 0.95) : Math.max(0, d - dt / 0.6);
      busy = true;
    }
    if (this.explode !== this.explodeWant) {
      const slow = 1 - Math.exp(-dt / 0.24);
      this.explode = near(this.explode, this.explodeWant) ? this.explodeWant : this.explode + (this.explodeWant - this.explode) * slow;
      this.place();
      busy = true;
    }
    const cutWant = this.xray ? 1 : 0;
    if (this.cutOpen !== cutWant) {
      const step = dt / 0.6;
      this.cutOpen = cutWant > this.cutOpen ? Math.min(1, this.cutOpen + step) : Math.max(0, this.cutOpen - step);
      busy = true;
      if (this.cutOpen === 0) this.refreshVisibility();
    }
    for (const pm of this.meshes) {
      pm.fade = go(pm.fade, pm.want);
      pm.u.uFade.value = pm.fade;
      pm.mesh.visible = pm.fade > 0.01;
      pm.mesh.castShadow = pm.fade > 0.5;
      if (pm.ghostWant > 0 && !pm.ghost) {
        pm.ghost = new THREE.Mesh(pm.mesh.geometry, ghostMaterial());
        pm.ghost.renderOrder = 4;
        pm.ghost.position.copy(pm.mesh.position);
        pm.ghost.quaternion.copy(pm.mesh.quaternion);
        (pm.mesh.parent ?? this.group).add(pm.ghost);
      }
      if (pm.ghost) {
        const a = (pm.ghost.material as THREE.ShaderMaterial).uniforms.uAlpha;
        a.value = go(a.value, pm.ghostWant);
        pm.ghost.visible = a.value > 0.01;
      }
      if (pm.cap) {
        pm.cap.visible = pm.cap.userData.on === true && this.cutOpen > 0.985 && pm.fade > 0.5 && (this.explode === 0 || pm.out.lengthSq() === 0);
      }
    }
    return busy;
  }

  // ---------- results ----------

  private last: { mode: ColourMode; scene: SceneData | null; t: number | null } = { mode: "model", scene: null, t: null };

  private recolour() {
    this.colour(this.last.mode, this.last.scene, this.last.t);
  }

  /** Colour every part for a mode; `t` is the flight time (peaks over the flight when null). */
  colour(mode: ColourMode, scene: SceneData | null, t: number | null = null) {
    this.last = { mode, scene, t };
    this.mode = mode;
    this.dataWant = mode !== "model" && scene ? 1 : 0;
    if (!scene || mode === "model") {
      this.shown = null;
      this.deform(null, null, 0);
      return;
    }
    const byComp = new Map<number, ScenePart>();
    for (const sp of scene.parts) byComp.set(sp.component, sp);
    const u = this.style.uniforms;
    const tmp = new THREE.Color();
    let min = Infinity;
    let max = -Infinity;
    // From outside only the outer face can be seen; the cut-away shows through the wall.
    const skin = !this.xray;
    for (const pm of this.meshes) {
      // Hidden parts are filled in when they come into view.
      if (pm.want < 1 && pm.fade < 0.01) continue;
      const sp = byComp.get(pm.part.index);
      for (const mesh of [pm.mesh, pm.cap]) {
        if (!mesh) continue;
        const pu = (mesh.material as THREE.Material).userData.u as PartUniforms;
        if (mode === "verdict") {
          tmp.set(STATUS[sp?.status ?? "no_data"] ?? STATUS.no_data);
          pu.uFlat.value.set(tmp.r, tmp.g, tmp.b, 1);
          continue;
        }
        pu.uFlat.value.w = 0;
        const val = mesh.geometry.getAttribute("aVal") as THREE.BufferAttribute;
        const f = sp ? this.sampler(pm, sp, mesh, mode, t) : null;
        const arr = val.array as Float32Array;
        const depth = mesh.geometry.getAttribute("aDepth") as THREE.BufferAttribute;
        if (!f) arr.fill(NO_VALUE);
        else {
          for (let i = 0; i < arr.length; i++) {
            const v = f(i);
            if (!Number.isFinite(v)) {
              arr[i] = NO_VALUE;
              continue;
            }
            arr[i] = v;
            if (mesh !== pm.mesh || pm.want < 1 || (skin && depth.getX(i) > 0.001)) continue;
            if (v > max) max = v;
            if (v < min) min = v;
          }
        }
        val.needsUpdate = true;
        if (sp && mesh === pm.mesh) this.grid(pm, sp, mode);
      }
    }
    if (mode === "verdict") {
      this.shown = null;
      return;
    }
    let lo: number;
    let hi: number;
    let log = false;
    if (mode === "heat") {
      this.style.ramp(HEAT);
      if (this.heatQuantity === "flux") {
        hi = Math.max(1, scene.flux_peak ?? (Number.isFinite(max) ? max : 1));
        lo = Math.min(0, t == null ? 0 : scene.flux_min ?? 0);
      } else {
        [lo, hi] = heatSpan(t == null ? scene.peak_range : scene.temperature_range);
        if (t == null && min < lo) lo = min;
        // Whole tens of degrees at both ends, so the scale reads at a glance and holds still.
        const ten = (k: number, up: (v: number) => number) => up((k - 273.15) / 10 - (up === Math.ceil ? 1e-6 : -1e-6)) * 10 + 273.15;
        [lo, hi] = [ten(lo, Math.floor), ten(hi, Math.ceil)];
      }
    } else if (this.stressQuantity === "share") {
      this.style.ramp(STRESS);
      [lo, hi] = utilSpan;
      log = true;
    } else {
      this.style.ramp(TURBO);
      [lo, hi] = this.stressRange(scene, t != null);
    }
    u.uRange.value.set(lo, hi);
    u.uLog.value = log ? 1 : 0;
    this.shown = { lo, hi, log, min: Number.isFinite(min) ? min : null, max: Number.isFinite(max) ? max : null };
  }

  /** Lowest and highest stress of the result over the whole flight, so the scale holds still as it plays. */
  private stressRange(scene: SceneData, live: boolean): [number, number] {
    let lo = 0;
    let hi = 1;
    for (const p of scene.parts) {
      if (this.stressQuantity === "fe") {
        for (const m of p.fe_map ?? []) hi = Math.max(hi, m[2]);
        continue;
      }
      for (const v of p.fin?.stress ?? []) hi = Math.max(hi, v);
      for (const q of p.stress_profile ?? []) hi = Math.max(hi, q[1]);
      if (live) p.stress?.axial.forEach((row, i) => row.forEach((a, k) => (lo = Math.min(lo, a - Math.abs(p.stress!.bending[i][k])))));
    }
    return [lo, hi];
  }

  /** The result at each vertex of a mesh, or null when the solver has none for this part. */
  private sampler(pm: PartMesh, sp: ScenePart, mesh: THREE.Mesh, mode: ColourMode, t: number | null): Sampler | null {
    const pos = mesh.geometry.getAttribute("position") as THREE.BufferAttribute;
    const depth = mesh.geometry.getAttribute("aDepth") as THREE.BufferAttribute;
    if (mode === "heat") {
      if (!sp.stations.length) return null;
      const f = this.heatField(pm, sp, mesh, pos);
      const q = this.heatQuantity;
      if (q === "flux") {
        const v = sourceValues(f, sp, t, "flux");
        return v ? (i) => heatAt(f, v, i) : null;
      }
      const s = sourceValues(f, sp, t, "surface")!;
      const inner = sourceValues(f, sp, t, "inner");
      if (q === "inner") return inner ? (i) => heatAt(f, inner, i) : null;
      const mid = sourceValues(f, sp, t, "mid");
      if (!inner || !mid) return (i) => heatAt(f, s, i);
      // Through the wall: the solver's surface, middle and inside temperatures.
      return (i) => {
        const d = depth.getX(i);
        const a = heatAt(f, s, i);
        if (d <= 0) return a;
        const m = heatAt(f, mid, i);
        return d < 0.5 ? a + (m - a) * d * 2 : m + (heatAt(f, inner, i) - m) * (d - 0.5) * 2;
      };
    }
    // Strength results.
    const L = this.length;
    const share = this.stressQuantity === "share";
    if (this.stressQuantity === "fe") return feSampler(sp, pm, pos, L);
    const allow = sp.allowable ?? null;
    const scale = (v: number) => (share ? (allow != null ? (v * (this.last.scene?.factor_of_safety ?? 1)) / allow : NaN) : v);
    if (pm.part.shape === "fins" && sp.fin) {
      if (ended(sp.fin.time, t)) return null;
      const span = Math.max(...(pm.part.outline ?? [[0, 1]]).map((o) => o[1])) || 1;
      const root = t == null ? Math.max(...sp.fin.stress) : lerpAt(sp.fin.time, sp.fin.stress, t);
      return (i) => scale(root * interp(sp.fin!.along, Math.max(0, pos.getX(i)) / span));
    }
    if (sp.stress && t != null) {
      const { time, x, axial, bending } = sp.stress;
      if (ended(time, t)) return null;
      const [a, b, f] = bracket(time, t);
      const ax = x.map((_, k) => axial[a][k] + (axial[b][k] - axial[a][k]) * f);
      const be = x.map((_, k) => bending[a][k] + (bending[b][k] - bending[a][k]) * f);
      const w = this.stressField(mesh, sp.stress, pos);
      const last = x.length - 1;
      return (i) => {
        const p = w.idx[i];
        const q = Math.min(p + 1, last);
        const g = w.g[i];
        const v = ax[p] + (ax[q] - ax[p]) * g + (be[p] + (be[q] - be[p]) * g) * w.c[i];
        return scale(share ? Math.abs(v) : v);
      };
    }
    // The rest have one figure for the whole flight, which says nothing about this moment.
    if (t != null) return null;
    if (sp.stress_profile?.length) return (i) => scale(interp(sp.stress_profile!, L - pos.getY(i)));
    if (share) {
      if (sp.util_profile.length) return (i) => interp(sp.util_profile, L - pos.getY(i));
      return sp.utilisation != null ? () => sp.utilisation! : null;
    }
    return sp.peak_stress != null ? () => sp.peak_stress! : null;
  }

  private loads = new Map<THREE.Mesh, { from: ScenePart["stress"]; idx: Uint16Array; g: Float32Array; c: Float32Array }>();

  /** Where each vertex falls between the load stations, and its share of the bending there. */
  private stressField(mesh: THREE.Mesh, from: NonNullable<ScenePart["stress"]>, pos: THREE.BufferAttribute) {
    const have = this.loads.get(mesh);
    if (have?.from === from) return have;
    const f = { from, idx: new Uint16Array(pos.count), g: new Float32Array(pos.count), c: new Float32Array(pos.count) };
    for (let i = 0; i < pos.count; i++) {
      const [p, q, g] = bracket(from.x, this.length - pos.getY(i));
      f.idx[i] = p;
      f.g[i] = p === q ? 0 : g;
      const [rx, rz] = [pos.getX(i), pos.getZ(i)];
      const r = Math.hypot(rx, rz);
      const edge = from.radius[p] + (from.radius[q] - from.radius[p]) * g;
      // Compression is positive; it is greatest on the sheltered side.
      f.c[i] = r > 1e-6 ? -Math.cos(this.fromWind(rx, rz)) * Math.min(1, r / edge) : 0;
    }
    this.loads.set(mesh, f);
    return f;
  }

  /** Lines where the solver's own points are: heating stations, load stations or finite elements. */
  private grid(pm: PartMesh, sp: ScenePart, mode: ColourMode) {
    const g = pm.mesh.geometry;
    const key = `${mode}${mode === "stress" ? this.stressQuantity : ""}`;
    if (g.userData.grid === key && g.userData.gridFor === sp) return;
    g.userData.grid = key;
    g.userData.gridFor = sp;
    const pos = g.getAttribute("position") as THREE.BufferAttribute;
    const out = g.getAttribute("aGrid") as THREE.BufferAttribute;
    const L = this.length;
    let xs: number[] = [];
    let ys: number[] = [];
    const fin = pm.part.shape === "fins";
    if (mode === "heat") {
      xs = [...new Set(sp.stations.map((s) => (fin ? round5(s.chord) : s.x)))].sort((a, b) => a - b);
      ys = fin ? [...new Set(sp.stations.map((s) => round5(s.span ?? 0)))].sort((a, b) => a - b) : (sp.stations.find((s) => s.around?.length)?.around ?? []).map((a) => a.azimuth);
    } else if (this.stressQuantity === "fe" && sp.fe_map?.length) {
      const mids = (v: number[]) => {
        const u = [...new Set(v.map(round5))].sort((a, b) => a - b);
        // Lines go between element centres.
        return u.length > 1 ? [...u.map((q, i) => (i ? (q + u[i - 1]) / 2 : q - (u[1] - q) / 2)), u[u.length - 1] + (u[u.length - 1] - u[u.length - 2]) / 2] : u;
      };
      xs = mids(sp.fe_map.map((m) => m[0]));
      ys = mids(sp.fe_map.map((m) => m[1]));
    } else if (!fin && sp.stress) xs = sp.stress.x;
    else if (!fin && sp.stress_profile) xs = sp.stress_profile.map((p) => p[0]);
    const where = (v: number[], q: number) => {
      if (v.length < 2) return 0.5;
      const [a, b, f] = bracket(v, q);
      if (q < v[0]) return -0.5 * Math.min(1, (v[0] - q) / (v[1] - v[0]));
      if (q > v[v.length - 1]) return v.length - 1 + 0.5 * Math.min(1, (q - v[v.length - 1]) / (v[v.length - 1] - v[v.length - 2]));
      return a + (b - a) * f;
    };
    const span = Math.max(...(pm.part.outline ?? [[0, 1]]).map((o) => o[1])) || 1;
    for (let i = 0; i < pos.count; i++) {
      if (fin) {
        out.setXY(i, where(xs, -pos.getY(i) / (pm.part.length || 1)), where(ys, pos.getX(i) / span));
      } else {
        const a = Math.atan2(pos.getZ(i), pos.getX(i));
        const fe = mode === "stress" && this.stressQuantity === "fe";
        out.setXY(i, where(xs, L - pos.getY(i)), ys.length ? where(ys, fe ? (a + 2 * Math.PI) % (2 * Math.PI) : this.fromWind(pos.getX(i), pos.getZ(i))) : 0.5);
      }
    }
    out.needsUpdate = true;
  }

  /**
   * Show the airframe bent as the solver says, magnified `scale` times.
   * Null or 0 puts it straight. Returns the largest real deflection, m.
   */
  deform(scene: SceneData | null, t: number | null, scale: number): { real: number; note?: string } | null {
    const u = this.style.uniforms;
    const d = scene?.deflection;
    this.bent = null;
    for (const pm of this.meshes) pm.u.uFinDefl.value = 0;
    if (!scene || !d || !scale || t == null || !d.time.length || ended(d.time, t)) {
      u.uDeflOn.value = 0;
      return scene && scale ? { real: NaN, note: d?.note ?? "No deflection result for this rocket." } : null;
    }
    const n = 128;
    if (!this.deflTex) {
      this.deflTex = new THREE.DataTexture(new Uint16Array(n * 4), n, 1, THREE.RGBAFormat, THREE.HalfFloatType);
      this.deflTex.minFilter = this.deflTex.magFilter = THREE.LinearFilter;
      u.uDefl.value = this.deflTex;
    }
    const [a, b, f] = bracket(d.time, t);
    const w = d.x.map((_, k) => d.w[a][k] + (d.w[b][k] - d.w[a][k]) * f);
    const arr = this.deflTex.image.data as Uint16Array;
    let real = 0;
    const at1 = (x: number) => {
      const [p, q, g] = bracket(d.x, x);
      return w[p] + (w[q] - w[p]) * g;
    };
    for (let i = 0; i < n; i++) {
      const x = ((i + 0.5) / n) * this.length;
      const h = this.length / n;
      const v = at1(x);
      real = Math.max(real, Math.abs(v));
      arr[i * 4] = THREE.DataUtils.toHalfFloat(v * scale);
      arr[i * 4 + 1] = THREE.DataUtils.toHalfFloat(((at1(Math.min(this.length, x + h)) - at1(Math.max(0, x - h))) / (2 * h)) * scale);
    }
    this.deflTex.needsUpdate = true;
    u.uDeflOn.value = 1;
    this.bent = { x: d.x, w: w.map((v) => v * scale) };
    for (const pm of this.meshes) {
      const fin = pm.part.shape === "fins" ? scene.parts.find((p) => p.component === pm.part.index)?.fin : undefined;
      if (!fin?.bent) continue;
      this.finShape(pm, fin.bent.along);
      const tip = lerpAt(fin.time, fin.bent.tip, t);
      if (!Number.isFinite(tip)) continue;
      // Each fin is drawn as the most loaded one, bending to the sheltered side.
      const side = new THREE.Vector3(0, 0, 1).applyQuaternion(pm.mesh.quaternion).dot(u.uDeflDir.value);
      pm.u.uFinDefl.value = tip * scale * (side < -1e-6 ? -1 : 1);
      real = Math.max(real, Math.abs(tip));
    }
    return { real };
  }

  /** The magnified bend now drawn, for tags that sit on the surface. */
  private bent: { x: number[]; w: number[] } | null = null;

  /** How far out along its span each point of a fin bends, as a share of its tip. */
  private finShape(pm: PartMesh, along: [number, number][]) {
    const g = pm.mesh.geometry;
    if (g.userData.finBent === along) return;
    g.userData.finBent = along;
    const pos = g.getAttribute("position") as THREE.BufferAttribute;
    const out = g.getAttribute("aFin") as THREE.BufferAttribute;
    const span = Math.max(...(pm.part.outline ?? [[0, 1]]).map((o) => o[1])) || 1;
    for (let i = 0; i < pos.count; i++) out.setX(i, interp(along, Math.max(0, pos.getX(i)) / span));
    out.needsUpdate = true;
  }

  /** Angle about the axis of the side the wind meets, rad from +x towards +z. */
  private windward = 0;

  /** Turn the results so their windward side faces the wind. */
  setWindward(angle: number) {
    if (angle === this.windward) return;
    this.windward = angle;
    this.fields.clear();
    this.loads.clear();
    for (const pm of this.meshes) pm.mesh.geometry.userData.grid = undefined;
    this.style.uniforms.uDeflDir.value.set(-Math.cos(angle), 0, -Math.sin(angle));
  }

  /** Angle round the body from the windward side, 0 to π. */
  private fromWind(x: number, z: number): number {
    const a = Math.abs(Math.atan2(z, x) - this.windward) % (2 * Math.PI);
    return a > Math.PI ? 2 * Math.PI - a : a;
  }

  /** How far the drawn airframe is bent sideways at a height, m, towards the sheltered side. */
  bendAt(y: number): number {
    if (!this.bent) return 0;
    const [a, b, f] = bracket(this.bent.x, this.length - y);
    return this.bent.w[a] + (this.bent.w[b] - this.bent.w[a]) * f;
  }

  /** Where a point of a part is drawn in the world, bend included. */
  worldOf(mesh: THREE.Object3D, local: THREE.Vector3): THREE.Vector3 {
    const q = local.clone();
    const pm = this.byMesh.get(mesh);
    const fin = pm && this.bent ? this.last.scene?.parts.find((s) => s.component === pm.part.index)?.fin?.bent : undefined;
    if (pm && fin) q.z += interp(fin.along, Math.max(0, q.x) / (Math.max(...(pm.part.outline ?? [[0, 1]]).map((o) => o[1])) || 1)) * pm.u.uFinDefl.value;
    const p = q.applyMatrix4(mesh.matrix);
    p.addScaledVector(this.style.uniforms.uDeflDir.value, this.bendAt(p.y));
    // Loose sections hang from groups of their own.
    return p.applyMatrix4((mesh.parent ?? this.group).matrixWorld);
  }

  private fields = new Map<THREE.Mesh, HeatField>();

  /** Per-vertex blend of the part's heating stations, worked out once per check. */
  private heatField(pm: PartMesh, sp: ScenePart, mesh: THREE.Mesh, pos: THREE.BufferAttribute): HeatField {
    const have = this.fields.get(mesh);
    if (have && have.sp === sp) return have;
    const st = sp.stations;
    const sources: [number, number][] = [];
    const key = new Map<string, number>();
    const src = (s: number, k: number) => {
      const id = `${s}:${k}`;
      let j = key.get(id);
      if (j == null) {
        j = sources.length;
        sources.push([s, k]);
        key.set(id, j);
      }
      return j;
    };
    const fin = pm.part.shape === "fins";
    const per = fin ? st.length : 4;
    const idx = new Uint32Array(pos.count * per);
    const w = new Float32Array(pos.count * per);
    // Body stations sorted along the rocket for bracketing.
    const order = st.map((_, k) => k).sort((a, b) => st[a].x - st[b].x);
    for (let i = 0; i < pos.count; i++) {
      const o = i * per;
      if (fin) {
        const local = this.finLocal(pm, pos, i);
        let sum = 0;
        st.forEach((s, k) => {
          const d2 = (s.chord - local.chord) ** 2 + ((s.span ?? 0.5) - local.span) ** 2;
          w[o + k] = 1 / (d2 + 1e-4);
          sum += w[o + k];
          idx[o + k] = src(k, -1);
        });
        for (let k = 0; k < per; k++) w[o + k] /= sum;
        continue;
      }
      const x = this.length - pos.getY(i);
      const phi = this.fromWind(pos.getX(i), pos.getZ(i));
      // Bracket in x.
      let a = 0;
      while (a < order.length - 2 && st[order[a + 1]].x < x) a++;
      const sa = order[a];
      const sb = order[Math.min(a + 1, order.length - 1)];
      const fx = sa === sb ? 0 : Math.max(0, Math.min(1, (x - st[sa].x) / (st[sb].x - st[sa].x || 1)));
      [[sa, 1 - fx], [sb, fx]].forEach(([sIdx, wx], n) => {
        const ar = st[sIdx].around;
        if (!ar || ar.length < 2) {
          idx[o + n * 2] = src(sIdx, -1);
          w[o + n * 2] = wx;
          idx[o + n * 2 + 1] = src(sIdx, -1);
          w[o + n * 2 + 1] = 0;
          return;
        }
        let k = 0;
        while (k < ar.length - 2 && ar[k + 1].azimuth < phi) k++;
        const f = Math.max(0, Math.min(1, (phi - ar[k].azimuth) / (ar[k + 1].azimuth - ar[k].azimuth || 1)));
        idx[o + n * 2] = src(sIdx, k);
        w[o + n * 2] = wx * (1 - f);
        idx[o + n * 2 + 1] = src(sIdx, k + 1);
        w[o + n * 2 + 1] = wx * f;
      });
    }
    const field = { sp, sources, idx, w, per };
    this.fields.set(mesh, field);
    return field;
  }

  private finLocal(pm: PartMesh, pos: THREE.BufferAttribute, i: number) {
    // Undo the fin's placement: geometry is in its own frame already (the
    // placement lives in the mesh matrix), x = span, y = −chord.
    const p = pm.part;
    const chordLen = p.length || 1;
    const span = Math.max(...(p.outline ?? [[0, 1]]).map((o) => o[1])) || 1;
    return { chord: -pos.getY(i) / chordLen, span: pos.getX(i) / span };
  }

  /**
   * Where the result is highest and lowest on the parts in view. Many points
   * can share the value (a ring round the tube): take the one facing `eye`.
   */
  extremes(eye: THREE.Vector3): { min: Extreme | null; max: Extreme | null } {
    const s = this.shown;
    if (!s || s.min == null || s.max == null) return { min: null, max: null };
    const tol = Math.max(1e-9, (s.max - s.min) * 0.002);
    const best: { min: [PartMesh, number, number] | null; max: [PartMesh, number, number] | null } = { min: null, max: null };
    const [toEye, n, p] = [new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3()];
    for (const pm of this.meshes) {
      if (pm.want < 1) continue;
      const g = pm.mesh.geometry;
      const val = (g.getAttribute("aVal") as THREE.BufferAttribute).array as Float32Array;
      const pos = g.getAttribute("position") as THREE.BufferAttribute;
      const nor = g.getAttribute("normal") as THREE.BufferAttribute;
      const local = pm.mesh.worldToLocal(eye.clone());
      const depth = g.getAttribute("aDepth") as THREE.BufferAttribute;
      const skin = !this.xray;
      for (let i = 0; i < val.length; i++) {
        const v = val[i];
        if (v <= NO_VALUE * 0.9) continue;
        const hot: boolean = v >= s.max - tol;
        if ((!hot && v > s.min + tol) || (skin && depth.getX(i) > 0.001)) continue;
        p.fromBufferAttribute(pos, i);
        const face: number = n.fromBufferAttribute(nor, i).dot(toEye.copy(local).sub(p).normalize());
        const k: "max" | "min" = hot ? "max" : "min";
        if (!best[k] || face > best[k]![2]) best[k] = [pm, i, face];
      }
    }
    const out = (b: [PartMesh, number, number] | null, value: number): Extreme | null =>
      b && {
        value, part: b[0].part.index, mesh: b[0].mesh,
        local: new THREE.Vector3().fromBufferAttribute(b[0].mesh.geometry.getAttribute("position") as THREE.BufferAttribute, b[1]),
        normal: new THREE.Vector3().fromBufferAttribute(b[0].mesh.geometry.getAttribute("normal") as THREE.BufferAttribute, b[1]),
      };
    return { min: out(best.min, s.min), max: out(best.max, s.max) };
  }

  /** End the sweep of the result colours at once. */
  settle() {
    this.style.uniforms.uData.value = this.dataWant;
  }

  /** The highest reading on each of these parts, at the point that faces `eye`. */
  peaks(parts: number[], eye: THREE.Vector3): Extreme[] {
    const out: Extreme[] = [];
    const [toEye, n, p] = [new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3()];
    for (const index of parts) {
      const list = this.meshes.filter((pm) => pm.part.index === index && pm.want === 1);
      const value = this.spanOf(index)?.[1];
      if (value == null) continue;
      let best: [THREE.Mesh, number, number] | null = null;
      for (const { mesh } of list) {
        const g = mesh.geometry;
        const val = (g.getAttribute("aVal") as THREE.BufferAttribute).array as Float32Array;
        const local = mesh.worldToLocal(eye.clone());
        for (let i = 0; i < val.length; i++) {
          if (val[i] < value - Math.max(1e-9, Math.abs(value) * 1e-4)) continue;
          p.fromBufferAttribute(g.getAttribute("position") as THREE.BufferAttribute, i);
          const face = n.fromBufferAttribute(g.getAttribute("normal") as THREE.BufferAttribute, i).dot(toEye.copy(local).sub(p).normalize());
          if (!best || face > best[2]) best = [mesh, i, face];
        }
      }
      if (!best) continue;
      const g = best[0].geometry;
      out.push({
        value, part: index, mesh: best[0],
        local: new THREE.Vector3().fromBufferAttribute(g.getAttribute("position") as THREE.BufferAttribute, best[1]),
        normal: new THREE.Vector3().fromBufferAttribute(g.getAttribute("normal") as THREE.BufferAttribute, best[1]),
      });
    }
    return out;
  }

  /** Highest and lowest value now shown on one part. */
  spanOf(index: number): [number, number] | null {
    let [lo, hi] = [Infinity, -Infinity];
    for (const pm of this.meshes) {
      if (pm.part.index !== index) continue;
      for (const v of (pm.mesh.geometry.getAttribute("aVal") as THREE.BufferAttribute).array as Float32Array) {
        if (v <= NO_VALUE * 0.9) continue;
        if (v < lo) lo = v;
        if (v > hi) hi = v;
      }
    }
    return lo <= hi ? [lo, hi] : null;
  }

  /** The shown result at a pinned point at every moment the solver has. */
  history(p: Pin): [number, number][] {
    const { mode, scene } = this.last;
    const sp = scene?.parts.find((q) => q.component === p.part);
    const pm = this.byMesh.get(p.mesh) ?? this.meshes.find((m) => m.cap === p.mesh);
    if (!sp || !pm || (mode !== "heat" && mode !== "stress") || (mode === "stress" && this.stressQuantity === "fe")) return [];
    const times = mode === "heat" ? sp.stations[0]?.history.map((h) => h[0]) : pm.part.shape === "fins" ? sp.fin?.time : sp.stress?.time;
    if (!times?.length) return [];
    const step = Math.max(1, Math.floor(times.length / 140));
    const out: [number, number][] = [];
    for (let k = 0; k < times.length; k += step) {
      const f = this.sampler(pm, sp, p.mesh, mode, times[k]);
      if (!f) continue;
      const v = f(p.at[0]) * p.w[0] + f(p.at[1]) * p.w[1] + f(p.at[2]) * p.w[2];
      if (Number.isFinite(v)) out.push([times[k], v]);
    }
    return out;
  }

  /** Pin a point of a part, to read its result again at any moment. */
  pin(hit: THREE.Intersection): Pin | null {
    const mesh = hit.object as THREE.Mesh;
    const pm = this.byMesh.get(mesh);
    if (!hit.face || !pm) return null;
    const pos = mesh.geometry.getAttribute("position") as THREE.BufferAttribute;
    const local = mesh.worldToLocal(hit.point.clone());
    const at3 = [hit.face.a, hit.face.b, hit.face.c] as [number, number, number];
    const [a, b, c] = at3.map((i) => new THREE.Vector3().fromBufferAttribute(pos, i));
    const w = THREE.Triangle.getBarycoord(local, a, b, c, new THREE.Vector3());
    return w ? { mesh, part: pm.part.index, local, normal: hit.face.normal.clone(), at: at3, w: [w.x, w.y, w.z] } : null;
  }

  /** The result now shown at a pinned point, or null where there is none. */
  read(p: Pin): number | null {
    const val = p.mesh.geometry.getAttribute("aVal") as THREE.BufferAttribute | undefined;
    if (!val || !this.shown) return null;
    const v = p.at.map((i) => val.getX(i));
    return v.some((q) => q <= NO_VALUE * 0.9) ? null : v[0] * p.w[0] + v[1] * p.w[1] + v[2] * p.w[2];
  }

  /** The value shown at a point of a mesh (a picked face), or null. */
  valueAt(hit: THREE.Intersection): number | null {
    const m = hit.object as THREE.Mesh;
    const val = m.geometry.getAttribute("aVal") as THREE.BufferAttribute | undefined;
    if (!val || !hit.face || !this.shown) return null;
    const pos = m.geometry.getAttribute("position") as THREE.BufferAttribute;
    const [a, b, c] = [hit.face.a, hit.face.b, hit.face.c];
    const p = m.worldToLocal(hit.point.clone());
    const v = (i: number) => new THREE.Vector3().fromBufferAttribute(pos, i);
    const w = THREE.Triangle.getBarycoord(p, v(a), v(b), v(c), new THREE.Vector3());
    if (!w) return null;
    const out = [a, b, c].map((i) => val.getX(i));
    if (out.some((q) => q <= NO_VALUE * 0.9)) return null;
    return out[0] * w.x + out[1] * w.y + out[2] * w.z;
  }

  /** The mesh that holds a picked object's part. */
  partOf(o: THREE.Object3D): GeoPart | null {
    return this.byMesh.get(o)?.part ?? null;
  }

  /** Mark the selected and hovered parts. */
  select(index: number | null) {
    this.selected = index;
    this.applyHighlight();
  }

  hover(index: number | null) {
    if (index === this.hovered) return;
    this.hovered = index;
    this.applyHighlight();
  }

  /** Meshes of the selected part, or else the hovered one, for the outline. */
  outlined(): THREE.Object3D[] {
    const i = this.hovered ?? this.selected;
    return i == null ? [] : (this.byIndex.get(i) ?? []).filter((pm) => pm.mesh.visible && pm.want > 0.5).map((pm) => pm.mesh);
  }

  private applyHighlight() {
    const i = this.hovered ?? this.selected;
    for (const pm of this.meshes) {
      if (pm.part.index === i) pm.mesh.layers.enable(OUTLINE_LAYER);
      else pm.mesh.layers.disable(OUTLINE_LAYER);
    }
  }

  dispose() {
    this.group.traverse((o) => {
      const m = o as THREE.Mesh;
      if (m.geometry) m.geometry.dispose();
      const mats = m.material ? (Array.isArray(m.material) ? m.material : [m.material]) : [];
      for (const x of mats) {
        (x as THREE.MeshPhysicalMaterial).map?.dispose();
        x.dispose();
      }
    });
    for (const pm of this.meshes) pm.coat?.mat.dispose();
    this.livery?.map.dispose();
    this.deflTex?.dispose();
  }
}

/** A 3D-printed part from CAD, in a matte printed-plastic finish. It shows
 * outside when it is wider than the bay it sits in (a fin can, a nose). */
function cadHardware(part: CadPart, top: number, bayR: number): Hardware {
  const mesh = new THREE.Mesh(part.geometry.clone());
  mesh.position.y = top;
  return { meshes: [mesh], look: LOOKS.printed, external: part.radius > bayR * 1.02 };
}

function flatSection(x0: number, x1: number, ro: number, ri: number): PartMesh["section"] {
  const n = Math.max(2, Math.min(40, Math.ceil((x1 - x0) / 0.01)));
  return { outer: Array.from({ length: n + 1 }, (_, i) => ({ x: x0 + ((x1 - x0) * i) / n, r: ro, d: 0 })), inner: () => ri };
}

function radiusIn(line: TurnPoint[], x: number): number {
  const [a, b, f] = bracket(line.map((q) => q.x), x);
  return line[a].r + (line[b].r - line[a].r) * f;
}

/** A canopy folded into its bay: a soft roll with creases. */
function packedCloth(r: number, len: number): THREE.BufferGeometry {
  const g = new THREE.CapsuleGeometry(r, Math.max(len - 2 * r, 0.001), 24, 72, 24);
  const pos = g.getAttribute("position") as THREE.BufferAttribute;
  for (let i = 0; i < pos.count; i++) {
    const [x, y, z] = [pos.getX(i), pos.getY(i), pos.getZ(i)];
    const a = Math.atan2(z, x);
    const q = y / (len || 1);
    const k = 1 + 0.055 * Math.sin(a * 6 + q * 9) + 0.035 * Math.sin(a * 11 - q * 23) + 0.02 * Math.sin(q * 70 + a * 3) - 0.09 * Math.exp(-((q - 0.12) ** 2) * 900) - 0.09 * Math.exp(-((q + 0.14) ** 2) * 900);
    pos.setXYZ(i, x * k, y, z * k);
  }
  g.computeVertexNormals();
  return g;
}

const round5 = (v: number) => Math.round(v * 1e5) / 1e5;

/** Finite-element stresses, blended between element centres. */
function feSampler(sp: ScenePart, pm: PartMesh, pos: THREE.BufferAttribute, L: number): Sampler | null {
  const map = sp.fe_map;
  if (!map?.length) return null;
  const us = [...new Set(map.map((m) => round5(m[0])))].sort((a, b) => a - b);
  const vs = [...new Set(map.map((m) => round5(m[1])))].sort((a, b) => a - b);
  const iu = new Map(us.map((v, i) => [v, i]));
  const iv = new Map(vs.map((v, i) => [v, i]));
  const grid = new Float64Array(us.length * vs.length).fill(NaN);
  for (const m of map) grid[iu.get(round5(m[0]))! * vs.length + iv.get(round5(m[1]))!] = m[2];
  const fin = pm.part.shape === "fins";
  const span = Math.max(...(pm.part.outline ?? [[0, 1]]).map((o) => o[1])) || 1;
  const get = (a: number, b: number) => grid[a * vs.length + b];
  return (i) => {
    let u: number;
    let v: number;
    if (fin) {
      v = pos.getX(i) / span;
      const e = chordAt(pm.part.outline!, pos.getX(i));
      u = (-pos.getY(i) - e[0]) / (e[1] - e[0] || 1);
    } else {
      u = L - pos.getY(i);
      v = (Math.atan2(pos.getZ(i), pos.getX(i)) + 2 * Math.PI) % (2 * Math.PI);
    }
    const [a, b, f] = bracket(us, u);
    let [c, d, g] = bracket(vs, v);
    if (!fin && vs.length > 2 && (v < vs[0] || v > vs[vs.length - 1])) {
      // Across the seam where the angle wraps round.
      c = vs.length - 1;
      d = 0;
      const gap = vs[0] + 2 * Math.PI - vs[c];
      g = ((v < vs[0] ? v + 2 * Math.PI : v) - vs[c]) / gap;
    }
    const parts = [get(a, c), get(a, d), get(b, c), get(b, d)];
    const good = parts.filter(Number.isFinite);
    if (!good.length) return NaN;
    const mean = good.reduce((s, q) => s + q, 0) / good.length;
    const [p, q, r, s] = parts.map((x) => (Number.isFinite(x) ? x : mean));
    return (p + (q - p) * g) * (1 - f) + (r + (s - r) * g) * f;
  };
}

/** Leading and trailing edge of a fin outline at a height out from the root. */
function chordAt(outline: [number, number][], h: number): [number, number] {
  let lo = Infinity;
  let hi = -Infinity;
  for (let i = 0; i < outline.length; i++) {
    const [c0, h0] = outline[i];
    const [c1, h1] = outline[(i + 1) % outline.length];
    if ((h - h0) * (h - h1) > 1e-12 || h0 === h1) continue;
    const c = c0 + ((c1 - c0) * (h - h0)) / (h1 - h0);
    lo = Math.min(lo, c);
    hi = Math.max(hi, c);
  }
  return Number.isFinite(lo) ? [lo, hi] : [0, 1];
}
