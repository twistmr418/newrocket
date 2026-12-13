// Recovery and mounting hardware that designs store only as a mass (eye
// bolts, quick links, retainers, shock cords, chute protectors, electronics):
// a recognisable model for each, sized to the bay it sits in.

import * as THREE from "three";
import type { GeoPart } from "./types";

export interface Hardware {
  meshes: THREE.Mesh[];
  look: THREE.MeshPhysicalMaterialParameters;
  /** Seen from outside the rocket (a motor retainer), not only in the cut-away. */
  external: boolean;
}

const STEEL: THREE.MeshPhysicalMaterialParameters = { color: "#b9bec6", metalness: 1, roughness: 0.32, clearcoat: 0.3 };
const ZINC: THREE.MeshPhysicalMaterialParameters = { color: "#d6d2c4", metalness: 1, roughness: 0.38 };

/** A loop with a threaded shank and a nut: the loop's centre at the origin, shank along −y. */
function eyeBolt(r: number): THREE.BufferGeometry[] {
  const wire = r * 0.22;
  const loop = new THREE.TorusGeometry(r, wire, 16, 48);
  const shankLen = r * 3.2;
  const shank = new THREE.CylinderGeometry(wire * 0.95, wire * 0.95, shankLen, 20);
  shank.translate(0, -r - shankLen / 2, 0);
  // Collar where the loop meets the shank, as on a forged bolt.
  const collar = new THREE.CylinderGeometry(wire * 1.7, wire * 1.7, wire * 0.8, 24);
  collar.translate(0, -r - wire * 0.6, 0);
  const nut = new THREE.CylinderGeometry(wire * 2.1, wire * 2.1, wire * 1.6, 6);
  nut.translate(0, -r - shankLen * 0.75, 0);
  const washer = new THREE.CylinderGeometry(wire * 2.6, wire * 2.6, wire * 0.3, 32);
  washer.translate(0, -r - shankLen * 0.75 + wire * 0.95, 0);
  return [loop, shank, collar, nut, washer];
}

/** An oval screw-link: its long axis along y, centred on the origin. */
function quickLink(len: number): THREE.BufferGeometry[] {
  const w = len * 0.42;
  const wire = len * 0.07;
  const r = w / 2;
  const straight = len / 2 - r;
  const pts: THREE.Vector3[] = [];
  // The outline: two straights and two half circles.
  for (let i = 0; i <= 12; i++) pts.push(new THREE.Vector3(-r, -straight + (2 * straight * i) / 12, 0));
  for (let i = 1; i <= 16; i++) {
    const a = Math.PI - (Math.PI * i) / 16;
    pts.push(new THREE.Vector3(r * Math.cos(a), straight + r * Math.sin(a), 0));
  }
  for (let i = 1; i <= 12; i++) pts.push(new THREE.Vector3(r, straight - (2 * straight * i) / 12, 0));
  for (let i = 1; i < 16; i++) {
    const a = -(Math.PI * i) / 16;
    pts.push(new THREE.Vector3(r * Math.cos(a), -straight + r * Math.sin(a), 0));
  }
  const curve = new THREE.CatmullRomCurve3(pts, true);
  const ring = new THREE.TubeGeometry(curve, 96, wire, 12, true);
  // The screw sleeve on one side.
  const sleeve = new THREE.CylinderGeometry(wire * 1.6, wire * 1.6, straight * 0.9, 6);
  sleeve.translate(r, 0, 0);
  return [ring, sleeve];
}

/** A bundle of cord folded back and forth (a "Z-fold"), filling a bay. */
function cordBundle(len: number, bayR: number, thick: number): THREE.BufferGeometry[] {
  const folds = Math.max(4, Math.min(14, Math.round(len / (thick * 2.4))));
  const pts: THREE.Vector3[] = [];
  const w = bayR * 0.62;
  for (let i = 0; i <= folds; i++) {
    const y = -len / 2 + (len * i) / folds;
    const s = i % 2 ? 1 : -1;
    const a = (i * 2.399) % (Math.PI * 2); // each fold turned a little, like a real bundle
    pts.push(new THREE.Vector3(s * w * Math.cos(a), y, s * w * Math.sin(a)));
    pts.push(new THREE.Vector3(-s * w * Math.cos(a) * 0.9, y + len / folds / 2, -s * w * Math.sin(a) * 0.9));
  }
  const curve = new THREE.CatmullRomCurve3(pts);
  return [new THREE.TubeGeometry(curve, folds * 24, thick, 10, false)];
}

/** A folded blanket: a soft rounded slab wrapped part way round the bay. */
function blanket(len: number, bayR: number): THREE.BufferGeometry[] {
  const r = bayR * 0.78;
  const g = new THREE.CylinderGeometry(r, r, len, 40, 8, true, 0, Math.PI * 1.7);
  const pos = g.getAttribute("position") as THREE.BufferAttribute;
  // Gentle folds in the fabric.
  for (let i = 0; i < pos.count; i++) {
    const x = pos.getX(i);
    const z = pos.getZ(i);
    const y = pos.getY(i);
    const k = 1 + 0.04 * Math.sin(y * 90 + Math.atan2(z, x) * 5);
    pos.setXYZ(i, x * k, y, z * k);
  }
  g.computeVertexNormals();
  return [g];
}

function box(w: number, h: number, d: number): THREE.BufferGeometry {
  return new THREE.BoxGeometry(w, h, d);
}

/** Hardware model for a mass-only part, or null when the name says nothing about it. */
export function hardware(p: GeoPart, L: number, bayR: number, parent: GeoPart | null): Hardware | null {
  const n = p.name.toLowerCase();
  const len = p.length > 0 ? p.length : 0;
  const centre = L - (p.x + len / 2);
  const place = (geos: THREE.BufferGeometry[], y: number, flip = false) =>
    geos.map((g) => {
      if (flip) g.rotateZ(Math.PI);
      const m = new THREE.Mesh(g);
      m.position.y = y;
      return m;
    });
  // Nose-side anchors point aft (towards the parachute bay below), others forward.
  const pointsAft = /nose/.test(n) || parent?.kind === "nosecone";
  if (/eye ?bolt|u-?bolt|eye ?nut/.test(n)) {
    const r = Math.min(bayR * 0.3, 0.012);
    const meshes = place(eyeBolt(r), centre, pointsAft);
    return { meshes, look: STEEL, external: false };
  }
  if (/quick ?link|maillon|carabiner|shackle/.test(n)) {
    const size = Math.min(bayR * 0.9, 0.05);
    return { meshes: place(quickLink(size), centre), look: ZINC, external: false };
  }
  if (/swivel/.test(n)) {
    const size = Math.min(bayR * 0.6, 0.03);
    return { meshes: place(quickLink(size), centre), look: STEEL, external: false };
  }
  if (/retainer|motor ?clip|motor ?hook/.test(n)) {
    // A threaded ring on the aft end of the motor tube, with its cap.
    const ro = (parent?.outer_radius ?? bayR * 0.5) + 0.003;
    const ri = parent?.inner_radius ?? ro * 0.8;
    const h = Math.max(len, 0.012);
    const aft = parent ? L - (parent.x + parent.length) : centre - h / 2;
    const body = new THREE.CylinderGeometry(ro, ro, h, 48, 1, true);
    const lip = new THREE.RingGeometry(ri * 0.85, ro, 48);
    lip.rotateX(Math.PI / 2);
    lip.translate(0, -h / 2, 0);
    const knurl = new THREE.CylinderGeometry(ro * 1.04, ro * 1.04, h * 0.5, 24, 1, true);
    knurl.translate(0, -h * 0.15, 0);
    const meshes = place([body, lip, knurl], aft + h / 2);
    return { meshes, look: { color: "#c5372e", metalness: 0.9, roughness: 0.35, clearcoat: 0.6 }, external: true };
  }
  if (/nomex|blanket|protector|deployment ?bag|d-?bag/.test(n)) {
    const l = Math.max(len, bayR * 2.2);
    return { meshes: place(blanket(l, bayR), L - (p.x + l / 2)), look: { color: "#e8a33b", roughness: 0.85, sheen: 1, sheenColor: new THREE.Color("#ffd28a") }, external: false };
  }
  if (p.kind === "shockcord" || /kevlar|aramid|tubular nylon|shock ?cord|harness|tether|elastic/.test(n)) {
    const kevlar = /kevlar|aramid/.test(`${n} ${p.material ?? ""}`.toLowerCase());
    const l = Math.max(len, bayR * 3);
    const look: THREE.MeshPhysicalMaterialParameters = kevlar
      ? { color: "#e3c04a", roughness: 0.7, sheen: 0.8, sheenColor: new THREE.Color("#fff0a8") }
      : { color: "#2c3038", roughness: 0.75, sheen: 0.5, sheenColor: new THREE.Color("#8890a0") };
    return { meshes: place(cordBundle(l, bayR, Math.min(bayR * 0.09, 0.004)), L - (p.x + l / 2)), look, external: false };
  }
  if (/altimeter|flight ?computer|avionics|tracker|gps|telemetry|stratologger|easymini|eggtimer|raven|sled|e-?bay|av-?bay/.test(n)) {
    const l = Math.max(len, bayR * 1.6);
    const board = box(bayR * 1.1, l, 0.0016);
    const chip = box(bayR * 0.35, l * 0.25, 0.003);
    chip.translate(0, l * 0.1, 0.0022);
    return { meshes: place([board, chip], L - (p.x + l / 2)), look: { color: "#1f6b45", roughness: 0.45, clearcoat: 0.8 }, external: false };
  }
  if (/battery|lipo|9 ?v/.test(n)) {
    const l = Math.max(len, bayR * 1.2);
    return { meshes: place([box(bayR * 0.7, l, bayR * 0.45)], L - (p.x + l / 2)), look: { color: "#2c5fa8", roughness: 0.4, clearcoat: 0.6 }, external: false };
  }
  if (/nose ?weight|ballast|clay|lead|weight/.test(n)) {
    const l = Math.max(len, bayR * 0.6);
    return { meshes: place([new THREE.CylinderGeometry(bayR * 0.6, bayR * 0.6, l, 32)], L - (p.x + l / 2)), look: { color: "#6d7178", metalness: 0.6, roughness: 0.55 }, external: false };
  }
  // Anything else stored as a mass: a neutral capsule so it can still be
  // seen and picked in the cut-away.
  const l = Math.max(len, bayR * 0.8);
  const r = Math.min(bayR * 0.5, l / 2);
  return {
    meshes: place([new THREE.CapsuleGeometry(r, Math.max(l - 2 * r, 0.001), 6, 20)], L - (p.x + l / 2)),
    look: { color: "#9aa0aa", roughness: 0.6 },
    external: false,
  };
}
