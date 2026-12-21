import * as THREE from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { HEAT, STRESS, STATUS, heatGlow, heatSpan, sample, stressPosition } from "./ramps";
import type { CadPart } from "./step";
import type { Decal, Geometry, GeoPart, SceneData, ScenePart, Station } from "./types";
import { hardware, type Hardware } from "./hardware";

export type ColourMode = "model" | "heat" | "stress" | "verdict";

/** What a mesh stands for, for picking and colouring. */
interface PartMesh {
  mesh: THREE.Mesh;
  part: GeoPart;
  /** Inside the airframe: shown only in the cut-away. */
  internal: boolean;
  look: THREE.MeshPhysicalMaterial;
  data: THREE.MeshStandardMaterial;
}

/** A look for each kind of material, picked from the library id or name. */
function lookFor(p: GeoPart): THREE.MeshPhysicalMaterialParameters {
  const key = `${p.library_id ?? ""} ${p.material ?? ""}`.toLowerCase();
  if (p.shape === "recovery") {
    return { color: p.kind === "streamer" ? "#e8d34a" : "#e2622c", roughness: 0.9, sheen: 1, sheenColor: new THREE.Color("#ffb38a") };
  }
  if (/al-|alumin|steel|titan|brass|metal/.test(key)) {
    return { color: "#cdd1d8", metalness: 1, roughness: 0.3, clearcoat: 0.2 };
  }
  if (/carbon/.test(key)) {
    return { color: "#26282e", metalness: 0.2, roughness: 0.35, clearcoat: 1, clearcoatRoughness: 0.15 };
  }
  if (/glass|g10|fr4|fw251|fibre|fiber/.test(key)) {
    return { color: "#ece6d6", roughness: 0.42, clearcoat: 0.7, clearcoatRoughness: 0.25, sheen: 0.3 };
  }
  if (/phenolic/.test(key)) {
    return { color: "#7a5434", roughness: 0.55, clearcoat: 0.3 };
  }
  if (/paper|card|kraft|quantum/.test(key)) {
    return { color: "#c9a675", roughness: 0.85 };
  }
  if (/balsa|ply|wood|basswood|birch|spruce|hardwood/.test(key)) {
    return { color: "#d9b27c", roughness: 0.75 };
  }
  if (/nylon|ripstop|kevlar|elastic|spectra/.test(key)) {
    return { color: "#e2622c", roughness: 0.9 };
  }
  return { color: "#eef0f4", roughness: 0.5, clearcoat: 0.4 };
}

/** The designer's paint, over the material's own look. */
function paintLook(p: GeoPart): THREE.MeshPhysicalMaterialParameters {
  const a = p.appearance;
  if (!a) return {};
  const [r, g, b, al] = a.paint;
  return {
    color: new THREE.Color(`rgb(${r},${g},${b})`),
    metalness: 0,
    roughness: 0.85 - 0.7 * a.shine,
    clearcoat: a.shine,
    clearcoatRoughness: 0.1,
    sheen: 0,
    ...(al < 255 ? { transparent: true, opacity: al / 255 } : {}),
  };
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

/**
 * A share of the data colours that every map shows by its own light, so heat,
 * stress and verdict maps still read in a low sun or at night (set by the stage).
 */
export const dataFloor = { value: 0 };

/** Heat-glow material: vertex colours, plus an emissive share set per vertex. */
function dataMaterial(): THREE.MeshStandardMaterial {
  const m = new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.55, metalness: 0.05 });
  const glow = { value: 0 };
  m.userData.glow = glow;
  m.onBeforeCompile = (shader) => {
    shader.uniforms.uGlow = glow;
    shader.uniforms.uFloor = dataFloor;
    shader.vertexShader = shader.vertexShader
      .replace("#include <common>", "#include <common>\nattribute float heat;\nvarying float vHeat;")
      .replace("#include <begin_vertex>", "#include <begin_vertex>\nvHeat = heat;");
    shader.fragmentShader = shader.fragmentShader
      .replace("#include <common>", "#include <common>\nuniform float uGlow;\nuniform float uFloor;\nvarying float vHeat;")
      .replace(
        "#include <emissivemap_fragment>",
        "#include <emissivemap_fragment>\ntotalEmissiveRadiance += vColor.rgb * (uGlow * vHeat * vHeat + uFloor);",
      );
  };
  return m;
}

/** Points for a lathe, bottom to top, in rocket coordinates (y up from the base). */
function lathe(profile: [number, number][], L: number, inset = 0): THREE.Vector2[] {
  const pts = profile.map(([x, r]) => new THREE.Vector2(Math.max(0, r - inset), L - x));
  pts.sort((a, b) => a.y - b.y);
  return pts;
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

function stationTemp(s: Station, t: number | null): number {
  return t == null ? s.peak : interp(s.history, t);
}

/** How each vertex of a part blends its heating stations. */
interface HeatField {
  sp: ScenePart;
  /** (station, around-index or −1) for each source. */
  sources: [number, number][];
  idx: Uint32Array;
  w: Float32Array;
  per: number;
}

/** Temperature of every source at time `t` (peak when null): once per frame, not per vertex. */
function sourceValues(f: HeatField, sp: ScenePart, t: number | null): Float64Array {
  const out = new Float64Array(f.sources.length);
  const hits = new Map<number, [number, number, number]>();
  f.sources.forEach(([si, k], j) => {
    const s = sp.stations[si];
    if (k < 0 || !s.around) {
      out[j] = stationTemp(s, t);
      return;
    }
    const ar = s.around[k];
    if (t == null) {
      out[j] = ar.peak;
      return;
    }
    let hit = hits.get(si);
    if (!hit) {
      const h = s.history;
      let lo = 0;
      let hi = h.length - 1;
      if (t <= h[0][0]) hit = [0, 0, 0];
      else if (t >= h[hi][0]) hit = [hi, hi, 0];
      else {
        while (hi - lo > 1) {
          const mid = (lo + hi) >> 1;
          if (h[mid][0] <= t) lo = mid;
          else hi = mid;
        }
        hit = [lo, hi, (t - h[lo][0]) / (h[hi][0] - h[lo][0] || 1)];
      }
      hits.set(si, hit);
    }
    const [lo, hi, f] = hit;
    const v0 = ar.surface[lo] ?? s.history[lo][1];
    const v1 = ar.surface[hi] ?? s.history[hi][1];
    out[j] = v0 + (v1 - v0) * f;
  });
  return out;
}

function heatAt(f: HeatField, vals: Float64Array, i: number): number {
  let v = 0;
  const o = i * f.per;
  for (let k = 0; k < f.per; k++) v += f.w[o + k] * vals[f.idx[o + k]];
  return v;
}

export class Rocket {
  readonly group = new THREE.Group();
  readonly length: number;
  readonly radius: number;
  private meshes: PartMesh[] = [];
  private byIndex = new Map<number, PartMesh[]>();
  private mode: ColourMode = "model";
  private xray = false;
  /** Cut-away: removes the half of the airframe nearer the camera. */
  readonly cut = new THREE.Plane();
  private selected: number | null = null;
  private hovered: number | null = null;
  private plume: THREE.Mesh | null = null;
  /** Motor nozzle exit, in rocket coordinates. */
  readonly nozzleY: number;

  /** `cad`: meshes of parts imported from STEP files, by part index, in
   * rocket coordinates from the part's front end (see step.ts). */
  constructor(readonly geo: Geometry, cad: Map<number, CadPart> = new Map(), decals?: DecalLoader) {
    this.length = geo.length;
    this.radius = geo.max_radius;
    const L = geo.length;
    const byIdx = new Map(geo.parts.map((q) => [q.index, q] as const));
    for (const p of geo.parts) {
      // Mass-only parts (eye bolts, cords, retainers...) get a model from their name.
      const printed = cad.get(p.index);
      const hw = printed ? cadHardware(printed, L - p.x, this.bayRadius(p, byIdx)) : p.shape === "other" ? hardware(p, L, this.bayRadius(p, byIdx), p.parent != null ? byIdx.get(p.parent) ?? null : null) : null;
      const built = hw ? hw.meshes : this.build(p, L);
      if (!built) continue;
      // Pods and side boosters: one copy beside the body for each pod.
      const base = built.map((m) => m.position.clone());
      const g = p.offsets
        ? p.offsets.flatMap(([dx, dz], k) =>
            built.map((m, j) => {
              const c = k === 0 ? m : m.clone();
              c.position.set(base[j].x + dx, base[j].y, base[j].z + dz);
              return c;
            }),
          )
        : built;
      const internal = hw ? !hw.external : !(p.shape === "body" || p.shape === "fins" || p.shape === "tubefins" || p.shape === "lug" || p.shape === "railbutton");
      for (const mesh of g) {
        const look = new THREE.MeshPhysicalMaterial({ ...(hw ? hw.look : { ...lookFor(p), ...paintLook(p) }), side: p.shape === "recovery" || hw ? THREE.DoubleSide : THREE.FrontSide });
        const data = dataMaterial();
        mesh.material = look;
        mesh.castShadow = true;
        mesh.receiveShadow = true;
        mesh.userData.index = p.index;
        mesh.visible = !internal;
        // Heat attribute for the glow (0 until a check is shown).
        const n = mesh.geometry.getAttribute("position").count;
        mesh.geometry.setAttribute("color", new THREE.BufferAttribute(new Float32Array(n * 3).fill(0.85), 3));
        mesh.geometry.setAttribute("heat", new THREE.BufferAttribute(new Float32Array(n), 1));
        const pm = { mesh, part: p, internal, look, data };
        if (!hw && decals && (p.shape === "body" || p.shape === "fins") && p.appearance?.decal) void this.decal(pm, p.appearance.decal, decals);
        this.meshes.push(pm);
        const list = this.byIndex.get(p.index) ?? [];
        list.push(pm);
        this.byIndex.set(p.index, list);
        this.group.add(mesh);
      }
    }
    // Motors: dark casing with a nozzle; shown in the cut-away.
    let nozzle = 0;
    for (const m of geo.motors) {
      for (const [dx, dz] of m.offsets ?? [[0, 0]]) {
        const casing = new THREE.Mesh(
          new THREE.CylinderGeometry(m.radius, m.radius, m.length, 32),
          new THREE.MeshPhysicalMaterial({ color: "#3a3d45", metalness: 0.6, roughness: 0.4 }),
        );
        casing.position.set(dx, L - (m.x + m.length / 2), dz);
        casing.userData.motor = true;
        casing.visible = false;
        this.group.add(casing);
      }
      nozzle = Math.min(nozzle === 0 ? Infinity : nozzle, L - (m.x + m.length));
    }
    this.nozzleY = Number.isFinite(nozzle) ? nozzle : 0;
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
    pm.look.map = tex;
    pm.look.color.set("#ffffff");
    pm.look.needsUpdate = true;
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

  private build(p: GeoPart, L: number): THREE.Mesh[] | null {
    const seg = 96;
    switch (p.shape) {
      case "body": {
        if (!p.profile || p.profile.length < 2) return null;
        const outer = new THREE.LatheGeometry(lathe(p.profile, L), seg);
        return [new THREE.Mesh(outer)];
      }
      case "fins": {
        if (!p.outline || !p.count) return null;
        const t = p.thickness ?? 0.002;
        const bevel = p.cross_section === "square" ? 0 : Math.min(t * 0.45, 0.004);
        const geom = new THREE.ExtrudeGeometry(finShape(p.outline), {
          depth: Math.max(t - 2 * bevel, t * 0.1),
          bevelEnabled: bevel > 0,
          bevelThickness: bevel,
          bevelSize: bevel * 0.6,
          bevelSegments: 3,
          curveSegments: 24,
        });
        geom.translate(0, 0, -t / 2 + bevel);
        geom.computeVertexNormals();
        let finGeom: THREE.BufferGeometry = geom;
        if (p.tab && p.tab.height > 0 && p.tab.length > 0) {
          // Through-the-wall tab: from the root down into the body, seen in the cut-away.
          const tab = new THREE.BoxGeometry(p.tab.height, p.tab.length, t).toNonIndexed();
          tab.translate(-p.tab.height / 2, -(p.tab.front + p.tab.length / 2), 0);
          finGeom = mergeGeometries([geom.index ? geom.toNonIndexed() : geom, tab]) ?? geom;
        }
        const out: THREE.Mesh[] = [];
        const root = p.root_radius ?? this.radius;
        for (let i = 0; i < p.count; i++) {
          const m = new THREE.Mesh(finGeom);
          const a = (p.roll ?? 0) + (2 * Math.PI * i) / p.count;
          const pivot = new THREE.Group();
          m.position.set(root, L - p.x, 0);
          m.rotation.x = p.cant ?? 0;
          pivot.add(m);
          pivot.rotation.y = a;
          pivot.updateMatrixWorld(true);
          // Bake the pivot into the mesh so each fin is one object.
          m.applyMatrix4(pivot.matrix);
          m.userData.fin = { root: root };
          out.push(m);
        }
        return out;
      }
      case "tubefins": {
        const r = p.outer_radius ?? 0.01;
        const out: THREE.Mesh[] = [];
        const count = p.count ?? 6;
        for (let i = 0; i < count; i++) {
          const m = new THREE.Mesh(new THREE.CylinderGeometry(r, r, p.length, 32, 1, true));
          const a = (p.roll ?? 0) + (2 * Math.PI * i) / count;
          const d = (p.root_radius ?? this.radius) + r;
          m.position.set(Math.cos(a) * d, L - (p.x + p.length / 2), Math.sin(a) * d);
          out.push(m);
        }
        return out;
      }
      case "tube":
      case "lug": {
        const ro = p.outer_radius ?? 0;
        if (!(ro > 0 && p.length > 0)) return null;
        const m = new THREE.Mesh(new THREE.CylinderGeometry(ro, ro, p.length, 48, 1, false));
        m.position.y = L - (p.x + p.length / 2);
        if (p.shape === "lug") m.position.x = this.radius + ro;
        return [m];
      }
      case "ring": {
        const ro = p.outer_radius ?? 0;
        const ri = p.inner_radius ?? 0;
        if (!(ro > 0)) return null;
        const shape = new THREE.Shape().absarc(0, 0, ro, 0, Math.PI * 2, false);
        if (ri > 0) shape.holes.push(new THREE.Path().absarc(0, 0, ri, 0, Math.PI * 2, true));
        const g = new THREE.ExtrudeGeometry(shape, { depth: Math.max(p.length, 0.002), bevelEnabled: false, curveSegments: 48 });
        g.rotateX(Math.PI / 2);
        const m = new THREE.Mesh(g);
        m.position.y = L - p.x;
        return [m];
      }
      case "recovery": {
        // Packed: a soft bundle the length of the bay space it takes.
        const r = Math.max(0.004, Math.min(this.radius * 0.8, p.length * 0.35));
        const g = new THREE.CapsuleGeometry(r, Math.max(p.length - 2 * r, 0.001), 8, 24);
        const m = new THREE.Mesh(g);
        m.position.y = L - (p.x + p.length / 2);
        return [m];
      }
      case "railbutton": {
        const r = p.outer_radius ?? 0.005;
        const h = p.height ?? 0.008;
        const g = new THREE.CylinderGeometry(r, r * 0.7, h, 24);
        g.rotateZ(Math.PI / 2);
        const m = new THREE.Mesh(g);
        m.position.set(-(this.radius + h / 2), L - p.x, 0);
        return [m];
      }
      default:
        return null;
    }
  }

  meshList(): THREE.Mesh[] {
    return this.meshes.filter((m) => m.mesh.visible).map((m) => m.mesh);
  }

  private shiftBase = new Map<THREE.Object3D, number>();

  /** A part and everything inside it. */
  family(index: number): number[] {
    const out = [index];
    for (let k = 0; k < out.length; k++) for (const q of this.geo.parts) if (q.parent === out[k]) out.push(q.index);
    return out;
  }

  /** Preview a part (and what's inside it) moved `dy` along the rocket, towards the nose for +dy. */
  previewShift(indices: number[], dy: number) {
    for (const i of indices)
      for (const pm of this.byIndex.get(i) ?? []) {
        if (!this.shiftBase.has(pm.mesh)) this.shiftBase.set(pm.mesh, pm.mesh.position.y);
        pm.mesh.position.y = this.shiftBase.get(pm.mesh)! + dy;
      }
  }

  endShift() {
    for (const [m, y] of this.shiftBase) m.position.y = y;
    this.shiftBase.clear();
  }

  /**
   * The part a click lands on. In the cut-away, the removed half of the
   * shell can't be hit, and parts inside win over the shell behind them,
   * so motor tubes, rings and recovery gear can be picked; in the normal
   * view only the outside shows, so the outer shell is picked.
   */
  choose(hits: THREE.Intersection[]): THREE.Intersection | null {
    const byMesh = new Map(this.meshes.map((pm) => [pm.mesh as THREE.Object3D, pm]));
    const live = hits.filter((h) => {
      const pm = byMesh.get(h.object);
      if (!pm) return false;
      return !(this.xray && pm.part.shape === "body" && this.cut.distanceToPoint(h.point) < 0);
    });
    if (this.xray) {
      const inner = live.find((h) => byMesh.get(h.object)?.internal);
      if (inner) return inner;
    }
    return live[0] ?? null;
  }

  setXray(on: boolean) {
    this.xray = on;
    this.refreshVisibility();
  }

  private refreshVisibility() {
    for (const pm of this.meshes) {
      pm.mesh.visible = !pm.internal || this.xray;
      // Only the airframe shell is cut; fins and parts inside stay whole.
      const cut = this.xray && pm.part.shape === "body";
      for (const mat of [pm.look, pm.data]) {
        const was = mat.clippingPlanes?.length ?? 0;
        mat.clippingPlanes = cut ? [this.cut] : null;
        mat.side = cut || pm.part.shape === "recovery" ? THREE.DoubleSide : THREE.FrontSide;
        if (was !== (cut ? 1 : 0)) mat.needsUpdate = true;
      }
    }
    this.group.traverse((o) => {
      if (o.userData.motor) o.visible = this.xray;
    });
  }

  /** Point the cut-away at the camera: the near half of the shell is removed. */
  updateCut(camera: THREE.Camera) {
    if (!this.xray) return;
    const axis = new THREE.Vector3(0, 1, 0).transformDirection(this.group.matrixWorld);
    const origin = new THREE.Vector3().setFromMatrixPosition(this.group.matrixWorld);
    const toCam = camera.position.clone().sub(origin);
    const n = toCam.sub(axis.multiplyScalar(toCam.dot(axis))).normalize().negate();
    if (n.lengthSq() < 0.5) return;
    this.cut.setFromNormalAndCoplanarPoint(n, origin);
  }

  /** Colour every part for a mode; `t` is the flight time for heat (peak when null). */
  colour(mode: ColourMode, scene: SceneData | null, t: number | null = null) {
    this.mode = mode;
    const byComp = new Map<number, ScenePart>();
    for (const sp of scene?.parts ?? []) byComp.set(sp.component, sp);
    const [lo, hi] = scene ? heatSpan(t == null ? scene.peak_range : scene.temperature_range) : [0, 1];
    const tmp = new THREE.Color();
    for (const pm of this.meshes) {
      const sp = byComp.get(pm.part.index);
      const useData = mode !== "model" && scene != null;
      pm.mesh.material = useData ? pm.data : pm.look;
      pm.data.userData.glow.value = mode === "heat" ? 2.2 : 0;
      if (!useData) continue;
      const pos = pm.mesh.geometry.getAttribute("position") as THREE.BufferAttribute;
      const colour = pm.mesh.geometry.getAttribute("color") as THREE.BufferAttribute;
      const heat = pm.mesh.geometry.getAttribute("heat") as THREE.BufferAttribute;
      const heatField = sp && mode === "heat" && sp.stations.length ? this.heatField(pm, sp, pos) : null;
      const srcVals = heatField ? sourceValues(heatField, sp!, t) : null;
      for (let i = 0; i < pos.count; i++) {
        let c: THREE.Color;
        let h = 0;
        if (!sp) {
          c = tmp.set(STATUS.no_data);
        } else if (mode === "verdict") {
          c = tmp.set(STATUS[sp.status] ?? STATUS.no_data);
        } else if (mode === "stress") {
          const x = this.length - pos.getY(i);
          const u = sp.util_profile.length ? interp(sp.util_profile, x) : sp.utilisation ?? NaN;
          c = Number.isFinite(u) ? sample(STRESS, stressPosition(u), tmp) : tmp.set(STATUS.no_data);
        } else {
          const temp = heatField ? heatAt(heatField, srcVals!, i) : NaN;
          if (Number.isFinite(temp)) {
            c = sample(HEAT, (temp - lo) / (hi - lo || 1), tmp);
            h = heatGlow(temp);
          } else {
            c = tmp.set(STATUS.no_data);
          }
        }
        colour.setXYZ(i, c.r, c.g, c.b);
        heat.setX(i, Math.max(0, Math.min(1, h)));
      }
      colour.needsUpdate = true;
      heat.needsUpdate = true;
    }
    this.refreshVisibility();
    this.applyHighlight();
  }

  private fields = new WeakMap<PartMesh, HeatField>();

  /** Per-vertex blend of the part's heating stations, worked out once per check. */
  private heatField(pm: PartMesh, sp: ScenePart, pos: THREE.BufferAttribute): HeatField {
    const have = this.fields.get(pm);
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
      const phi = Math.abs(Math.atan2(pos.getZ(i), pos.getX(i)));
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
    this.fields.set(pm, field);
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
    const i = this.selected ?? this.hovered;
    return i == null ? [] : this.meshes.filter((pm) => pm.part.index === i && pm.mesh.visible).map((pm) => pm.mesh);
  }

  private applyHighlight() {
    for (const pm of this.meshes) {
      const m = pm.mesh.material as THREE.MeshStandardMaterial;
      const on = pm.part.index === this.selected;
      const hov = pm.part.index === this.hovered;
      if (this.mode === "model") {
        m.emissive.set(on ? "#f2551d" : hov ? "#7a3412" : "#000000");
        m.emissiveIntensity = on ? 0.35 : hov ? 0.25 : 0;
      } else {
        m.emissive.set(on ? "#f2551d" : "#000000");
        m.emissiveIntensity = on ? 0.25 : 0;
      }
    }
  }

  /** Exhaust plume under the nozzle, scaled 0 (off) to 1 (full thrust). */
  /**
   * Exhaust plume: a hot white core at the nozzle fading through yellow and
   * orange, with the bright shock diamonds of an under-expanded motor.
   * `level` is thrust over peak thrust.
   */
  setPlume(level: number, time: number) {
    if (!this.plume) {
      const rn = this.radius * 0.6;
      const len = Math.max(this.length * 0.55, this.radius * 14);
      const prof: THREE.Vector2[] = [];
      for (let i = 0; i <= 40; i++) {
        const s = i / 40;
        // Bulges out of the nozzle, then necks down to a ragged tail.
        const r = rn * (0.9 + 1.1 * Math.sin(Math.min(1, s * 2.2) * Math.PI * 0.5)) * Math.pow(1 - s, 0.6) + 1e-4;
        prof.push(new THREE.Vector2(r, -s * len));
      }
      const g = new THREE.LatheGeometry(prof, 32);
      const m = new THREE.ShaderMaterial({
        transparent: true,
        depthWrite: false,
        blending: THREE.AdditiveBlending,
        side: THREE.DoubleSide,
        uniforms: { level: { value: 1 }, time: { value: 0 }, len: { value: len } },
        vertexShader: `varying float vS; varying vec3 vN; varying vec3 vV;
          uniform float len;
          void main(){ vS = -position.y / len; vN = normalize(normalMatrix * normal);
            vec4 mv = modelViewMatrix * vec4(position, 1.0); vV = normalize(-mv.xyz); gl_Position = projectionMatrix * mv; }`,
        fragmentShader: `varying float vS; varying vec3 vN; varying vec3 vV; uniform float level; uniform float time;
          void main(){
            float s = clamp(vS, 0.0, 1.0);
            // Brighter where we look through more of the gas (the middle).
            float body = pow(abs(dot(vN, vV)), 1.5);
            vec3 core = vec3(1.0, 0.97, 0.9), mid = vec3(1.0, 0.72, 0.28), tail = vec3(0.95, 0.32, 0.08);
            vec3 c = mix(core, mid, smoothstep(0.0, 0.25, s));
            c = mix(c, tail, smoothstep(0.25, 0.8, s));
            float diamonds = 0.55 + 0.45 * pow(0.5 + 0.5 * cos(s * 34.0 - time * 3.0), 6.0) * (1.0 - s);
            float flicker = 0.85 + 0.15 * sin(time * 60.0 + s * 20.0) * sin(time * 37.0);
            float a = (1.0 - smoothstep(0.35, 1.0, s)) * body * diamonds * flicker * level;
            gl_FragColor = vec4(c * a * 3.0, a);
          }`,
      });
      this.plume = new THREE.Mesh(g, m);
      this.plume.position.y = this.nozzleY;
      this.plume.renderOrder = 10;
      this.group.add(this.plume);
      // A point of light at the nozzle so the fins and smoke catch the glow.
      const glow = new THREE.PointLight("#ffb060", 0, this.length * 3, 1.6);
      glow.position.y = this.nozzleY - this.radius * 2;
      glow.name = "plumeLight";
      this.plume.add(glow);
    }
    const on = level > 0.01;
    this.plume.visible = on;
    const m = this.plume.material as THREE.ShaderMaterial;
    m.uniforms.level.value = Math.min(1, 0.35 + 0.65 * level);
    m.uniforms.time.value = time;
    this.plume.scale.set(1, 0.55 + 0.45 * level, 1);
    const light = this.plume.getObjectByName("plumeLight") as THREE.PointLight | undefined;
    if (light) light.intensity = on ? 6 * level : 0;
  }

  dispose() {
    this.group.traverse((o) => {
      const m = o as THREE.Mesh;
      if (m.geometry) m.geometry.dispose();
    });
    for (const pm of this.meshes) {
      pm.look.map?.dispose();
      pm.look.dispose();
      pm.data.dispose();
    }
  }
}

/** A 3D-printed part from CAD, in a matte printed-plastic finish. It shows
 * outside when it is wider than the bay it sits in (a fin can, a nose). */
function cadHardware(part: CadPart, top: number, bayR: number): Hardware {
  const mesh = new THREE.Mesh(part.geometry.clone());
  mesh.position.y = top;
  return {
    meshes: [mesh],
    look: { color: "#ebe7dc", roughness: 0.62, metalness: 0, sheen: 0.4, sheenRoughness: 0.8, sheenColor: "#ffffff" },
    external: part.radius > bayR * 1.02,
  };
}
