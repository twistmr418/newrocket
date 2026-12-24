import * as THREE from "three";
import type { DetailMaps } from "./bake";
import type { Gfx } from "./quality";
import { LOOKS, propMaterial, type Look } from "./materials";
import { dress } from "./solids";

const Y = new THREE.Vector3(0, 1, 0);

/** Adds what the part shader expects, so pad hardware shares its materials. */
function finish(g: THREE.BufferGeometry): THREE.BufferGeometry {
  dress(g);
  const n = g.getAttribute("position").count;
  g.setAttribute("aVal", new THREE.BufferAttribute(new Float32Array(n), 1));
  g.setAttribute("aGrid", new THREE.BufferAttribute(new Float32Array(n * 2), 2));
  g.setAttribute("aFin", new THREE.BufferAttribute(new Float32Array(n), 1));
  return g;
}

class Shop {
  private mats = new Map<string, THREE.Material>();
  constructor(private details: DetailMaps) {}
  mat(name: string, l: Look): THREE.Material {
    let m = this.mats.get(name);
    if (!m) this.mats.set(name, (m = propMaterial(l, this.details)));
    return m;
  }
  mesh(g: THREE.BufferGeometry, m: THREE.Material, at?: THREE.Vector3): THREE.Mesh {
    const o = new THREE.Mesh(finish(g), m);
    if (at) o.position.copy(at);
    o.castShadow = o.receiveShadow = true;
    return o;
  }
  /** A round or square bar between two points. */
  bar(a: THREE.Vector3, b: THREE.Vector3, w: number, m: THREE.Material, square = false): THREE.Mesh {
    const len = a.distanceTo(b);
    const g = square ? bevelBox(w, len, w, w * 0.12) : new THREE.CylinderGeometry(w / 2, w / 2, len, 18);
    const o = this.mesh(g, m, a.clone().add(b).multiplyScalar(0.5));
    o.quaternion.setFromUnitVectors(Y, b.clone().sub(a).normalize());
    return o;
  }
  dispose() {
    for (const m of this.mats.values()) m.dispose();
  }
}

/** A box with its edges rounded over, long axis y. */
function bevelBox(w: number, h: number, d: number, r: number): THREE.BufferGeometry {
  const s = new THREE.Shape();
  const [x, y] = [w / 2 - r, d / 2 - r];
  s.absarc(x, y, r, 0, Math.PI / 2, false);
  s.absarc(-x, y, r, Math.PI / 2, Math.PI, false);
  s.absarc(-x, -y, r, Math.PI, Math.PI * 1.5, false);
  s.absarc(x, -y, r, Math.PI * 1.5, Math.PI * 2, false);
  const g = new THREE.ExtrudeGeometry(s, { depth: h, bevelEnabled: false, curveSegments: 4 });
  g.translate(0, 0, -h / 2);
  g.rotateX(-Math.PI / 2);
  return g;
}

/** A 1010 aluminium extrusion: inch square with a T-slot in each face. */
function rail1010(h: number): THREE.BufferGeometry {
  const a = 0.0127;
  const slot = 0.0033; // half the slot's mouth
  const lip = 0.0021;
  const tee = 0.0073; // half the T's width
  const deep = 0.0066;
  // One quarter, mouth of the slot to mouth of the next, then turned four times.
  const q: [number, number][] = [
    [a, -a + 0.0009], [a, -slot - 0.0003], [a - 0.0003, -slot], [a - lip, -slot], [a - lip, -tee], [a - lip - 0.0012, -tee], [a - deep, -0.0042],
    [a - deep, 0.0042], [a - lip - 0.0012, tee], [a - lip, tee], [a - lip, slot], [a - 0.0003, slot], [a, slot + 0.0003], [a, a - 0.0009],
  ];
  const s = new THREE.Shape();
  for (let k = 0; k < 4; k++)
    for (const [i, [x, y]] of q.entries()) {
      const [c, n] = [[1, 0], [0, 1], [-1, 0], [0, -1]][k];
      const px = x * c - y * n;
      const py = x * n + y * c;
      if (k === 0 && i === 0) s.moveTo(px, py);
      else s.lineTo(px, py);
    }
  s.closePath();
  s.holes.push(new THREE.Path().absarc(0, 0, 0.0026, 0, Math.PI * 2, true));
  const g = new THREE.ExtrudeGeometry(s, { depth: h, bevelEnabled: false, curveSegments: 10 });
  g.rotateX(-Math.PI / 2);
  return g;
}

/** The middle of the flight line, x and z, before it is turned. */
export const LINE = new THREE.Vector2(-88, -130);
/** Where the shade canopies stand on the flight line: x, z (m) and turn. */
export const CANOPIES: [number, number, number][] = Array.from({ length: 6 }, (_, i) => [-96 + i * 5.6, -122 + Math.sin(i * 2.3) * 2.4, 0.65 + Math.sin(i * 5.1) * 0.12]);
/** The cars and trucks parked behind it, the same way. */
export const CARS: [number, number, number][] = Array.from({ length: 13 }, (_, i) => [-122 + i * 5.1 + Math.sin(i * 4.7) * 0.9, -141 + i * 0.7 + Math.sin(i * 7.9) * 1.6, 0.42 + Math.sin(i * 3.3) * 0.16]);

const padScale = (L: number) => THREE.MathUtils.clamp(L / 1.477, 0.5, 1.4);

/** How high the pad holds the back end of a rocket this long, m. */
export const standHeight = (L: number) => 0.52 * padScale(L);

/** The pad: a 1010 rail on a tripod with a blast deflector, sized to the rocket. */
export class LaunchSite {
  readonly group = new THREE.Group();
  /** Leans with the launch angle; the rail and hinge plate are in here. */
  readonly tilt = new THREE.Group();
  private shop: Shop;
  private pad = new THREE.Group();
  private sock: { mesh: THREE.Mesh; base: Float32Array; root: THREE.Vector3 } | null = null;
  private flags: { mesh: THREE.Mesh; base: Float32Array }[] = [];

  constructor(details: DetailMaps, private gfx: Gfx) {
    this.shop = new Shop(details);
    this.group.add(this.pad);
    this.surroundings();
  }

  /** Rebuild the pad for a rocket of this length whose rail buttons sit `x` from its axis. */
  build(height: number, L: number, x: number) {
    for (const c of [...this.pad.children]) {
      this.pad.remove(c);
      c.traverse((o) => (o as THREE.Mesh).geometry?.dispose());
    }
    this.tilt.clear();
    const k = padScale(L);
    const s = this.shop;
    const painted = s.mat("steelwork", { ...LOOKS.gelcoat, color: "#3f464d", roughness: 0.46, clearcoat: 0.35, clearcoatRoughness: 0.4 });
    const bare = s.mat("bare", { ...LOOKS.steel, color: "#8f9296", roughness: 0.46 });
    const alu = s.mat("rail", { ...LOOKS.aluminium, color: "#a9adb2", roughness: 0.36 });
    const bolt = s.mat("bolt", LOOKS.zinc);
    const rubber = s.mat("rubber", { ...LOOKS.black, roughness: 0.85 });
    const v = (a: number, b: number, c: number) => new THREE.Vector3(a, b, c);

    // The rail, held low down in a hub, with a stop that carries the rocket's weight.
    const hx = x - 0.0127;
    const stand = standHeight(L);
    const foot = 0.16 * k;
    this.tilt.add(s.mesh(rail1010(height), alu, v(hx, foot, 0)));
    this.tilt.add(s.mesh(bevelBox(0.044 * k, 0.012 * k, 0.026 * k, 0.002), bare, v(hx + 0.026 * k, stand - 0.033 * k, 0)));
    const clamp = s.mesh(bevelBox(0.052, 0.024 * k, 0.052, 0.003), painted, v(hx, 0.335 * k, 0));
    this.tilt.add(clamp);
    for (const z of [-1, 1]) {
      const head = s.mesh(new THREE.CylinderGeometry(0.0062, 0.0062, 0.0052, 6), bolt, v(hx, 0.335 * k, z * 0.0286));
      head.rotation.x = Math.PI / 2;
      this.tilt.add(head);
    }
    this.pad.add(this.tilt);

    // Hub and tripod: three square tubes on round feet that screw up and down.
    this.pad.add(s.mesh(new THREE.CylinderGeometry(0.034 * k, 0.034 * k, 0.15 * k, 40), painted, v(hx, 0.2 * k, 0)));
    for (const y of [0.13, 0.27]) this.pad.add(s.mesh(new THREE.CylinderGeometry(0.038 * k, 0.038 * k, 0.012 * k, 40), bare, v(hx, y * k, 0)));
    for (let i = 0; i < 3; i++) {
      const a = (i * Math.PI * 2) / 3 + 0.5;
      const at = (r: number, y: number) => v(hx + Math.cos(a) * r * k, y * k, Math.sin(a) * r * k);
      this.pad.add(s.bar(at(0.02, 0.235), at(0.9, 0.032), 0.034 * k, painted, true));
      this.pad.add(s.mesh(new THREE.CylinderGeometry(0.006 * k, 0.006 * k, 0.075 * k, 16), bare, at(0.875, 0.045)));
      this.pad.add(s.mesh(new THREE.CylinderGeometry(0.04 * k, 0.046 * k, 0.013 * k, 32), rubber, at(0.875, 0.0065)));
      const pin = s.mesh(new THREE.CylinderGeometry(0.0075 * k, 0.0075 * k, 0.05 * k, 6), bolt, at(0.062, 0.226));
      pin.rotation.set(Math.PI / 2, 0, a);
      this.pad.add(pin);
    }

    // Blast deflector: a tilted steel plate, blued and sooted by earlier flights.
    const n = 26;
    const w = 0.3 * k;
    const g = new THREE.PlaneGeometry(w, w, n, n);
    g.rotateX(-Math.PI / 2);
    const p = g.getAttribute("position") as THREE.BufferAttribute;
    // Heat has bowed it a little.
    for (let i = 0; i < p.count; i++) p.setY(i, 0.006 * k * Math.cos((p.getX(i) / w) * Math.PI) * Math.cos((p.getZ(i) / w) * Math.PI));
    g.computeVertexNormals();
    const steel = s.mat("deflector", { ...LOOKS.steel, detail: "paint", tile: [0.3, 0.3], bump: 0.7, color: "#8a8480", roughness: 0.5 }) as THREE.MeshPhysicalMaterial;
    steel.side = THREE.DoubleSide;
    const defl = s.mesh(g, steel, v(0.02 * k, 0.33 * k, 0));
    defl.rotation.z = -0.42;
    this.pad.add(defl);
    // Igniter leads, running away over the ground to the launch relay.
    const lead = new THREE.CatmullRomCurve3([v(0, stand + 0.02 * k, 0), v(0.012 * k, 0.44 * k, 0.03 * k), v(0.05 * k, 0.24 * k, 0.16 * k), v(0.30 * k, 0.008, 0.34 * k), v(0.5, 0.004, 0.42), v(1.3, 0.003, 0.7), v(2.2, 0.003, 1.9), v(3.1, 0.004, 2.2)]);
    this.pad.add(s.mesh(new THREE.TubeGeometry(lead, 160, 0.0018, 8), s.mat("lead", { ...LOOKS.plastic, color: "#a3231a", roughness: 0.5 })));
    const box = new THREE.Group();
    box.position.set(3.2, 0, 2.28);
    box.rotation.y = 0.5;
    box.add(s.mesh(bevelBox(0.3, 0.19, 0.21, 0.018), s.mat("case", { ...LOOKS.plastic, color: "#24272b", roughness: 0.6 }), v(0, 0.095, 0)));
    box.add(s.mesh(bevelBox(0.31, 0.012, 0.22, 0.018), s.mat("lid", { ...LOOKS.plastic, color: "#d2491a", roughness: 0.5 }), v(0, 0.13, 0)));
    for (const dx of [-0.09, 0.09]) box.add(s.mesh(bevelBox(0.03, 0.03, 0.008, 0.002), bolt, v(dx, 0.13, 0.111)));
    this.pad.add(box);
  }

  /** Lean the rail along the rocket's axis on the pad. */
  lean(q: THREE.Quaternion) {
    this.tilt.quaternion.copy(q);
  }

  /** What stands about on a launch day: a windsock, pennants, and the flight line well back. */
  private surroundings() {
    const s = this.shop;
    const white = s.mat("pole", { ...LOOKS.gelcoat, color: "#d9dadb" });
    const grey = s.mat("poleGrey", { ...LOOKS.aluminium, roughness: 0.45 });
    const v = (a: number, b: number, c: number) => new THREE.Vector3(a, b, c);
    const cloth = (stripes: [string, string], n: number, axis: "u" | "v") => {
      const c = document.createElement("canvas");
      c.width = axis === "u" ? 256 : 8;
      c.height = axis === "u" ? 8 : 256;
      const x = c.getContext("2d")!;
      for (let i = 0; i < n; i++) {
        x.fillStyle = stripes[i % 2];
        if (axis === "u") x.fillRect((i * 256) / n, 0, 256 / n + 1, 8);
        else x.fillRect(0, (i * 256) / n, 8, 256 / n + 1);
      }
      const t = new THREE.CanvasTexture(c);
      t.colorSpace = THREE.SRGBColorSpace;
      const m = propMaterial({ ...LOOKS.nylon, color: "#ffffff", sheen: 0.2, side: THREE.DoubleSide }, this.detailsOf());
      m.map = t;
      return m;
    };
    // Windsock, 5 m up, guyed.
    const at = v(-13, 0, -17);
    const mast = new THREE.Group();
    mast.position.copy(at);
    mast.add(s.mesh(new THREE.CylinderGeometry(0.024, 0.034, 5.2, 24), white, v(0, 2.6, 0)));
    mast.add(s.mesh(new THREE.CylinderGeometry(0.16, 0.18, 0.03, 32), grey, v(0, 0.015, 0)));
    for (let i = 0; i < 3; i++) {
      const a = (i / 3) * Math.PI * 2 + 0.4;
      mast.add(s.bar(v(0, 3.6, 0), v(Math.cos(a) * 1.9, 0, Math.sin(a) * 1.9), 0.006, grey));
    }
    this.group.add(mast);
    const len = 1.7;
    const sockGeo = new THREE.CylinderGeometry(0.1, 0.2, len, 32, 40, true);
    sockGeo.translate(0, len / 2, 0);
    const sock = s.mesh(sockGeo, cloth(["#e4501b", "#f3f1ec"], 5, "v"));
    sock.position.copy(at).add(v(0, 5.1, 0));
    sock.frustumCulled = false;
    this.group.add(sock);
    this.sock = { mesh: sock, base: (sockGeo.getAttribute("position").array as Float32Array).slice(), root: sock.position.clone() };

    // Pennants along the safety line.
    const flagMat = cloth(["#e4501b", "#e4501b"], 1, "u");
    for (let i = 0; i < 7; i++) {
      const p = v(-34 + i * 9.5, 0, -46 - Math.sin(i * 1.7) * 1.6);
      this.group.add(s.mesh(new THREE.CylinderGeometry(0.012, 0.016, 2.1, 12), white, p.clone().setY(1.05)));
      const g = new THREE.PlaneGeometry(0.62, 0.42, 18, 8);
      g.translate(0.31, 0, 0);
      const f = s.mesh(g, flagMat, p.clone().setY(1.86));
      f.frustumCulled = false;
      this.group.add(f);
      this.flags.push({ mesh: f, base: (g.getAttribute("position").array as Float32Array).slice() });
    }
    this.group.add(this.line);
    this.parked();
    if (this.gfx.tier === "low") return;
    // The flight line: shade canopies and tables 120 m off.
    const tops = ["#e9e7e1", "#2d4a6e", "#e9e7e1", "#9c2a1e", "#e9e7e1", "#3b5a3e"];
    tops.forEach((colour, i) => {
      const g = new THREE.Group();
      const [x, z, turn] = CANOPIES[i];
      g.position.set(x, 0, z);
      g.rotation.y = turn;
      const w = 1.5;
      const roof = new THREE.BufferGeometry();
      const e = [[-w, 2.15, -w], [w, 2.15, -w], [w, 2.15, w], [-w, 2.15, w]];
      const tri: number[] = [];
      e.forEach((a, k) => {
        const b = e[(k + 1) % 4];
        tri.push(...b, ...a, 0, 2.95, 0);
        tri.push(...a, ...b, b[0], 1.92, b[2], ...a, b[0], 1.92, b[2], a[0], 1.92, a[2]);
      });
      roof.setAttribute("position", new THREE.Float32BufferAttribute(tri, 3));
      roof.computeVertexNormals();
      const rm = s.mat(`roof${colour}`, { ...LOOKS.nylon, color: colour, sheen: 0, side: THREE.DoubleSide });
      g.add(s.mesh(roof, rm));
      for (const [x, , z] of e) g.add(s.mesh(new THREE.CylinderGeometry(0.018, 0.018, 2.15, 8), grey, v(x, 1.075, z)));
      g.add(s.mesh(bevelBox(1.8, 0.04, 0.7, 0.01), white, v(0, 0.74, 0.3)));
      this.line.add(g);
    });
  }

  /** The trucks and cars people came in, behind the flight line. */
  /** The flight line, turned about the pad by `line.rotation.y`. */
  readonly line = new THREE.Group();

  private parked() {
    const side = (pts: [number, number][], wide: number, bevel: number) => {
      const g = new THREE.ExtrudeGeometry(new THREE.Shape(pts.map(([a, b]) => new THREE.Vector2(a, b))), { depth: wide - 2 * bevel, bevelEnabled: true, bevelSize: bevel, bevelThickness: bevel, bevelSegments: 2, steps: 1 });
      g.translate(0, 0, -(wide - 2 * bevel) / 2);
      g.rotateY(-Math.PI / 2);
      return g;
    };
    const body = side([[-2.3, 0.42], [2.25, 0.42], [2.3, 0.78], [2.15, 1.0], [1.0, 1.1], [-2.3, 1.12]], 1.84, 0.07);
    const roof = side([[0.55, 1.72], [-1.0, 1.76], [-1.25, 1.70], [-1.2, 1.80], [0.35, 1.80]], 1.5, 0.05);
    const glass = side([[1.0, 1.1], [0.5, 1.74], [-1.15, 1.74], [-1.5, 1.1]], 1.56, 0.05);
    const wheel = new THREE.CylinderGeometry(0.36, 0.36, 0.24, 20);
    wheel.rotateZ(Math.PI / 2);
    const paint = new THREE.MeshPhysicalMaterial({ color: "#ffffff", roughness: 0.42, clearcoat: 1, clearcoatRoughness: 0.08 });
    const dark = new THREE.MeshPhysicalMaterial({ color: "#0b0e12", roughness: 0.08, metalness: 0, clearcoat: 1 });
    const rubber = new THREE.MeshStandardMaterial({ color: "#17181a", roughness: 0.9 });
    const n = CARS.length;
    const make = (g: THREE.BufferGeometry, m: THREE.Material, count: number) => {
      const i = new THREE.InstancedMesh(g, m, count);
      i.frustumCulled = false;
      this.line.add(i);
      return i;
    };
    const [b, r, w, t] = [make(body, paint, n), make(roof, paint, n), make(glass, dark, n), make(wheel, rubber, n * 4)];
    const colours = ["#d9d8d4", "#1b1d20", "#8d9196", "#e6e4de", "#5a1713", "#c9c7c1", "#22324a", "#6b6f73"];
    const m = new THREE.Matrix4();
    CARS.forEach(([x, z, turn], i) => {
      m.makeRotationY(turn).setPosition(x, 0, z);
      const c = new THREE.Color(colours[(i * 5) % colours.length]);
      for (const k of [b, r]) {
        k.setMatrixAt(i, m);
        k.setColorAt(i, c);
      }
      w.setMatrixAt(i, m);
      [[-0.8, 1.42], [0.8, 1.42], [-0.8, -1.4], [0.8, -1.4]].forEach(([a, e], q) => t.setMatrixAt(i * 4 + q, m.clone().multiply(new THREE.Matrix4().makeTranslation(a, 0.36, e))));
    });
    this.loose.push(paint, dark, rubber);
  }
  private loose: THREE.Material[] = [];

  private detailsOf(): DetailMaps {
    return (this.shop as unknown as { details: DetailMaps }).details;
  }

  /** Move cloth for this wind (m/s, x east and z south) at time `t`. */
  animate(t: number, wind: THREE.Vector2) {
    const v = wind.length();
    const yaw = v > 0.05 ? Math.atan2(-wind.y, wind.x) : 0;
    // A windsock stands straight out at about 15 knots and hangs below 3.
    const out = Math.min(1, v / 7.7);
    if (this.sock) {
      const { mesh, base } = this.sock;
      const p = mesh.geometry.getAttribute("position") as THREE.BufferAttribute;
      const a = p.array as Float32Array;
      const gust = 0.06 * Math.sin(t * 1.3) + 0.04 * Math.sin(t * 2.9 + 1);
      const rise = -Math.PI / 2 + (Math.PI / 2 - 0.06) * Math.pow(out, 0.7) + gust * out;
      for (let i = 0; i < p.count; i++) {
        const [x, y, z] = [base[3 * i], base[3 * i + 1], base[3 * i + 2]];
        const s = y / 1.7;
        const fill = 0.35 + 0.65 * Math.min(1, out * 1.6 + (1 - s) * 0.7);
        const angle = rise - s * (1 - out) * 0.35 + Math.sin(t * 7.5 - s * 6) * 0.07 * s * (0.3 + out);
        const sway = Math.sin(t * 4.1 - s * 5) * 0.09 * s * (0.4 + out);
        const r = x * fill;
        a[3 * i] = Math.cos(angle) * y - Math.sin(angle) * r;
        a[3 * i + 1] = Math.sin(angle) * y + Math.cos(angle) * r;
        a[3 * i + 2] = z * (2 - fill) * 0.95 + sway;
      }
      p.needsUpdate = true;
      mesh.geometry.computeVertexNormals();
      mesh.rotation.y = yaw + 0.12 * Math.sin(t * 0.37);
    }
    this.flags.forEach(({ mesh, base }, k) => {
      const p = mesh.geometry.getAttribute("position") as THREE.BufferAttribute;
      const a = p.array as Float32Array;
      const o = k * 1.9;
      for (let i = 0; i < p.count; i++) {
        const s = base[3 * i] / 0.62;
        const w = Math.sin(t * (4 + v * 1.1) - s * 8.5 + o) * 0.075 * s * (0.35 + out);
        const drop = (1 - out) * s * s * 0.42;
        a[3 * i] = base[3 * i] * (1 - (1 - out) * 0.55 * s);
        a[3 * i + 1] = base[3 * i + 1] - drop;
        a[3 * i + 2] = w + Math.sin(t * 2.3 - s * 4 + base[3 * i + 1] * 5 + o) * 0.03 * s;
      }
      p.needsUpdate = true;
      mesh.geometry.computeVertexNormals();
      mesh.rotation.y = yaw + 0.1 * Math.sin(t * 0.5 + o);
    });
  }

  dispose() {
    this.group.traverse((o) => (o as THREE.Mesh).geometry?.dispose());
    this.shop.dispose();
    for (const m of this.loose) m.dispose();
  }
}
