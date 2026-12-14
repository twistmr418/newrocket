// Parts from CAD: a STEP file is meshed with OpenCascade (occt-import-js,
// WebAssembly, LGPL-2.1), turned so that the chosen CAD axis runs along the
// rocket, and measured: volume, length, radius and centre of volume.

import * as THREE from "three";

/** A CAD axis along the rocket, pointing at the nose; "-z" is reversed. */
export type Axis = "x" | "y" | "z" | "-x" | "-y" | "-z";
export const AXES: Axis[] = ["z", "-z", "x", "-x", "y", "-y"];

export interface RawMesh {
  /** Vertex positions, mm, as triplets. */
  position: ArrayLike<number>;
  /** Triangles as vertex index triplets. */
  index: ArrayLike<number>;
}

export interface CadPart {
  /** Merged triangles in rocket coordinates, m: the front end at y = 0,
   * the part running down −y, centred on the rocket axis. */
  geometry: THREE.BufferGeometry;
  /** m³ */
  volume: number;
  /** Along the rocket axis, m. */
  length: number;
  /** Largest distance from the rocket axis, m. */
  radius: number;
  /** Centre of volume from the front end, m. */
  cg: number;
  /** The mesh has open edges, so its volume may be wrong. */
  open: boolean;
  triangles: number;
}

const COMPONENT: Record<string, number> = { x: 0, y: 1, z: 2 };

/** The CAD axis with the largest extent: most parts are longest along the rocket. */
export function longestAxis(meshes: RawMesh[]): Axis {
  const lo = [Infinity, Infinity, Infinity];
  const hi = [-Infinity, -Infinity, -Infinity];
  for (const m of meshes) {
    for (let i = 0; i < m.position.length; i += 3) {
      for (let k = 0; k < 3; k++) {
        lo[k] = Math.min(lo[k], m.position[i + k]);
        hi[k] = Math.max(hi[k], m.position[i + k]);
      }
    }
  }
  const ext = hi.map((h, k) => h - lo[k]);
  return (["x", "y", "z"] as const)[ext.indexOf(Math.max(...ext))];
}

/**
 * Turn CAD meshes (mm) into a part along the rocket: `axis` names the CAD
 * axis that points at the nose. The section is centred on the middle of
 * the part's bounding box, so off-axis CAD origins don't matter.
 */
export function measure(meshes: RawMesh[], axis: Axis): CadPart {
  const sign = axis.startsWith("-") ? -1 : 1;
  const a = COMPONENT[axis.replace("-", "")];
  // The two axes across the rocket.
  const [b, c] = [(a + 1) % 3, (a + 2) % 3];
  let n = 0;
  for (const m of meshes) n += m.position.length / 3;
  const pos = new Float32Array(n * 3);
  const idx: number[] = [];
  let base = 0;
  let top = -Infinity;
  const lo = [Infinity, Infinity];
  const hi = [-Infinity, -Infinity];
  for (const m of meshes) {
    const count = m.position.length / 3;
    for (let i = 0; i < count; i++) {
      const p = [m.position[3 * i], m.position[3 * i + 1], m.position[3 * i + 2]].map((v) => v / 1000);
      const along = sign * p[a];
      // Reversing the axis mirrors one cross axis too, keeping the handedness.
      // (c, a, b) is a cyclic order of (x, y, z), so this is a rotation.
      const u = p[c];
      const v = sign * p[b];
      top = Math.max(top, along);
      lo[0] = Math.min(lo[0], u);
      hi[0] = Math.max(hi[0], u);
      lo[1] = Math.min(lo[1], v);
      hi[1] = Math.max(hi[1], v);
      // Three.js rocket frame: y along the rocket (nose up), x and z across.
      pos.set([u, along, v], 3 * (base + i));
    }
    for (let i = 0; i < m.index.length; i++) idx.push(m.index[i] + base);
    base += count;
  }
  const cu = (lo[0] + hi[0]) / 2;
  const cv = (lo[1] + hi[1]) / 2;
  let bottom = Infinity;
  let radius = 0;
  for (let i = 0; i < n; i++) {
    pos[3 * i] -= cu;
    pos[3 * i + 1] -= top;
    pos[3 * i + 2] -= cv;
    bottom = Math.min(bottom, pos[3 * i + 1]);
    radius = Math.max(radius, Math.hypot(pos[3 * i], pos[3 * i + 2]));
  }
  // Volume and its centre from the divergence theorem, one tetrahedron per
  // triangle to the origin. A closed, consistently wound mesh is exact.
  let vol = 0;
  let my = 0;
  for (let t = 0; t < idx.length; t += 3) {
    const [i, j, k] = [idx[t], idx[t + 1], idx[t + 2]];
    const ax = pos[3 * i], ay = pos[3 * i + 1], az = pos[3 * i + 2];
    const bx = pos[3 * j], by = pos[3 * j + 1], bz = pos[3 * j + 2];
    const cx = pos[3 * k], cy = pos[3 * k + 1], cz = pos[3 * k + 2];
    const v6 = ax * (by * cz - bz * cy) - ay * (bx * cz - bz * cx) + az * (bx * cy - by * cx);
    vol += v6;
    my += v6 * (ay + by + cy);
  }
  const volume = Math.abs(vol / 6);
  const cy = vol !== 0 ? my / (4 * vol) : bottom / 2;
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute("position", new THREE.BufferAttribute(pos, 3));
  geometry.setIndex(idx);
  geometry.computeVertexNormals();
  return {
    geometry,
    volume,
    length: -bottom,
    radius,
    cg: Math.min(-bottom, Math.max(0, -cy)),
    open: openEdges(idx, pos) > 0,
    triangles: idx.length / 3,
  };
}

/** Edges used by only one triangle, with vertices merged by position
 * (CAD meshes repeat vertices along face seams). */
function openEdges(idx: number[], pos: Float32Array): number {
  const key = new Map<string, number>();
  const weld: number[] = [];
  for (let i = 0; i < pos.length / 3; i++) {
    const k = `${Math.round(pos[3 * i] * 1e6)},${Math.round(pos[3 * i + 1] * 1e6)},${Math.round(pos[3 * i + 2] * 1e6)}`;
    let w = key.get(k);
    if (w == null) {
      w = key.size;
      key.set(k, w);
    }
    weld.push(w);
  }
  const edges = new Map<string, number>();
  for (let t = 0; t < idx.length; t += 3) {
    for (let e = 0; e < 3; e++) {
      const p = weld[idx[t + e]];
      const q = weld[idx[t + ((e + 1) % 3)]];
      if (p === q) continue;
      const k = p < q ? `${p},${q}` : `${q},${p}`;
      edges.set(k, (edges.get(k) ?? 0) + 1);
    }
  }
  let open = 0;
  for (const c of edges.values()) if (c === 1) open++;
  return open;
}

interface Occt {
  ReadStepFile(content: Uint8Array, params: object | null): {
    success: boolean;
    meshes: { name: string; attributes: { position: { array: number[] } }; index: { array: number[] } }[];
  };
}

let occt: Promise<Occt> | null = null;

/** OpenCascade, loaded the first time a STEP file is read (about 7 MB). */
function opencascade(): Promise<Occt> {
  occt ??= (async () => {
    const [{ default: init }, { default: wasm }] = await Promise.all([
      import("occt-import-js"),
      import("occt-import-js/dist/occt-import-js.wasm?url"),
    ]);
    return (await init({ locateFile: () => wasm })) as Occt;
  })();
  return occt;
}

/** Mesh a STEP file. Lengths come back in mm whatever the file's unit. */
export async function readStep(bytes: Uint8Array): Promise<RawMesh[]> {
  const o = await opencascade();
  const r = o.ReadStepFile(bytes, { linearUnit: "millimeter", linearDeflectionType: "bounding_box_ratio", linearDeflection: 0.001, angularDeflection: 0.35 });
  if (!r.success || !r.meshes.length) throw new Error("this file has no solid parts OpenCascade can read");
  return r.meshes.map((m) => ({ position: m.attributes.position.array, index: m.index.array }));
}

/**
 * The outside radius along a measured part, from its front end: the
 * largest distance from the axis in each of `bins` slices (at the point
 * where it was found), sampling along
 * every triangle edge so long faces with few vertices still count. Pairs
 * of (distance from the front, radius), m; empty slices are left out.
 */
export function radiusProfile(part: CadPart, bins = 160): [number, number][] {
  const pos = part.geometry.getAttribute("position");
  const index = part.geometry.getIndex();
  const L = part.length;
  if (!index || !(L > 0)) return [];
  const best = new Float64Array(bins).fill(-1);
  const at = new Float64Array(bins);
  const step = L / bins / 4;
  const add = (x: number, r: number) => {
    const k = Math.min(bins - 1, Math.max(0, Math.floor((x / L) * bins)));
    if (r > best[k]) {
      best[k] = r;
      at[k] = x;
    }
  };
  const ix = index.array;
  for (let t = 0; t < ix.length; t += 3) {
    for (let e = 0; e < 3; e++) {
      const i = ix[t + e], j = ix[t + ((e + 1) % 3)];
      const ax = pos.getX(i), ay = -pos.getY(i), az = pos.getZ(i);
      const bx = pos.getX(j), by = -pos.getY(j), bz = pos.getZ(j);
      const n = Math.max(1, Math.ceil(Math.abs(by - ay) / step));
      for (let s = 0; s <= n; s++) {
        const f = s / n;
        add(ay + (by - ay) * f, Math.hypot(ax + (bx - ax) * f, az + (bz - az) * f));
      }
    }
  }
  const out: [number, number][] = [];
  // Each slice's widest point, where it was found.
  for (let k = 0; k < bins; k++) if (best[k] >= 0) out.push([at[k], best[k]]);
  return out;
}
