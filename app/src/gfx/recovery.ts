import * as THREE from "three";
import type { DetailMaps } from "./bake";
import { LOOKS, propMaterial } from "./materials";
import { dress } from "./solids";

/** One parachute coming out of one joint. */
export interface Chute {
  time: number;
  /** Constructed canopy radius, m. */
  radius: number;
  /** Height of the joint that parts, in rocket coordinates (0 at the base). */
  joint: number;
  colours: [string, string];
  streamer: boolean;
}

export interface RigInput {
  length: number;
  radius: number;
  /** Mass (kg) of the airframe between two heights. */
  massBetween(y0: number, y1: number): number;
  /** The simulated flight: the rocket's base, m, and air density, kg/m³. */
  position(t: number, out: THREE.Vector3): THREE.Vector3;
  density(h: number): number;
  wind(h: number): THREE.Vector2;
  /** Attitude at a moment before the first parachute. */
  attitude(t: number): THREE.Quaternion;
  /** Base of the airframe above the carrier's origin. */
  stand: number;
  chutes: Chute[];
  landing: number;
  /** Seconds to go on after touchdown while the canopies fall in. */
  after: number;
}

const FPS = 60;
const CORD = 9;
const G = 9.80665;
const smooth = THREE.MathUtils.smoothstep;

/**
 * How the airframe's sections, shock cords and canopies hang and swing. The
 * flight simulator gives one path for the whole rocket; this works out the
 * loose parts round it once, when the flight is loaded, as weights joined by
 * cords in the same wind, with their common centre held on the simulated path.
 * For the picture only: nothing here feeds back into any number shown.
 */
export class Rig {
  readonly start: number;
  readonly sections: { y0: number; y1: number }[] = [];
  readonly planes: number[];
  private frames = 0;
  /** Per frame and section: centre (3) and attitude (4). */
  private body: Float32Array;
  /** Per frame and cord: CORD points. */
  private cords: Float32Array;
  /** Per frame and chute: canopy (3), confluence (3), fullness (1). */
  private tops: Float32Array;

  constructor(readonly input: RigInput) {
    const { chutes, length: L } = input;
    this.start = Math.min(...chutes.map((c) => c.time));
    const eps = L * 0.02;
    this.planes = [...new Set(chutes.map((c) => c.joint))].filter((y) => y > eps && y < L - eps).sort((a, b) => a - b);
    const cuts = [0, ...this.planes, L];
    for (let i = 0; i + 1 < cuts.length; i++) this.sections.push({ y0: cuts[i], y1: cuts[i + 1] });
    const total = Math.max(0.1, input.landing + input.after - this.start);
    this.frames = Math.ceil(total * FPS) + 2;
    this.body = new Float32Array(this.frames * this.sections.length * 7);
    this.cords = new Float32Array(this.frames * this.planes.length * CORD * 3);
    this.tops = new Float32Array(this.frames * chutes.length * 7);
    this.solve();
  }

  private solve() {
    const I = this.input;
    const S = this.sections;
    const J = this.planes;
    const C = I.chutes;
    const dt = 1 / 180;
    // Points: two for each section, the inside of each cord, then the canopies.
    const nS = S.length * 2;
    const inner = CORD - 2;
    const N = nS + J.length * inner + C.length;
    const x = new Float64Array(N * 3);
    const o = new Float64Array(N * 3);
    const w = new Float64Array(N);
    const mass = new Float64Array(N);
    const q0 = I.attitude(this.start);
    const base = I.position(this.start, new THREE.Vector3());
    const v0 = I.position(this.start, new THREE.Vector3()).sub(I.position(this.start - 0.05, new THREE.Vector3())).multiplyScalar(20);
    const at = (y: number) => new THREE.Vector3(0, I.stand + y, 0).applyQuaternion(q0).add(base);
    const put = (i: number, p: THREE.Vector3) => {
      x[3 * i] = p.x; x[3 * i + 1] = p.y; x[3 * i + 2] = p.z;
      o[3 * i] = p.x - v0.x * dt; o[3 * i + 1] = p.y - v0.y * dt; o[3 * i + 2] = p.z - v0.z * dt;
    };
    let M = 0;
    S.forEach((s, k) => {
      const m = Math.max(0.02, I.massBetween(s.y0, s.y1));
      M += m;
      for (const [i, y] of [[2 * k, s.y0], [2 * k + 1, s.y1]] as const) {
        put(i, at(y));
        mass[i] = m / 2;
      }
    });
    const cordNode = (j: number, k: number) => (k === 0 ? 2 * j + 1 : k === CORD - 1 ? 2 * j + 2 : nS + j * inner + k - 1);
    J.forEach((y, j) => {
      for (let k = 1; k < CORD - 1; k++) {
        put(cordNode(j, k), at(y));
        mass[cordNode(j, k)] = 0.012;
      }
    });
    const top = (c: number) => nS + J.length * inner + c;
    const jointOf = C.map((c) => J.reduce((b, y, j) => (Math.abs(y - c.joint) < Math.abs(J[b] - c.joint) ? j : b), 0));
    C.forEach((c, i) => {
      put(top(i), at(c.joint));
      mass[top(i)] = 0.05;
    });
    const opens = J.map((_, j) => Math.min(...C.filter((_, i) => jointOf[i] === j).map((c) => c.time)));
    const cordLen = THREE.MathUtils.clamp(I.length * 1.15, 1, 7);
    const lines = C.map((c) => (c.streamer ? c.radius * 0.5 : c.radius * 2.3));
    /** The chute is tied into its cord nearer the upper section, so the two hang clear of each other. */
    const knotAt = Math.round((CORD - 1) * 0.68);
    const knot = (i: number) => cordNode(jointOf[i], knotAt);
    const fired = J.map(() => false);
    const out = C.map(() => false);
    const taut = C.map(() => Infinity);
    const fill = C.map(() => 0.1);
    const full = C.map(() => 0);

    const cg = (a: Float64Array, r: THREE.Vector3) => {
      r.set(0, 0, 0);
      for (let i = 0; i < nS; i++) r.set(r.x + a[3 * i] * mass[i], r.y + a[3 * i + 1] * mass[i], r.z + a[3 * i + 2] * mass[i]);
      return r.divideScalar(M);
    };
    const c0 = cg(x, new THREE.Vector3()).sub(base);
    const [now, was, want, tmp] = [new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3()];
    let drop: number | null = null;
    let dropNeed = 0;
    const lift = (t: number) => {
      if (drop == null) return 0;
      return dropNeed * smooth(t, drop, I.landing);
    };
    const target = (t: number, r: THREE.Vector3) => {
      I.position(t, r).add(c0);
      r.y += lift(t);
      return r;
    };
    const link = (a: number, b: number, len: number, slack: boolean, stiff = 1) => {
      const dx = x[3 * b] - x[3 * a];
      const dy = x[3 * b + 1] - x[3 * a + 1];
      const dz = x[3 * b + 2] - x[3 * a + 2];
      const d = Math.sqrt(dx * dx + dy * dy + dz * dz) || 1e-9;
      if (slack && d <= len) return;
      const k = (stiff * (d - len)) / d / (w[a] + w[b]);
      x[3 * a] += dx * k * w[a]; x[3 * a + 1] += dy * k * w[a]; x[3 * a + 2] += dz * k * w[a];
      x[3 * b] -= dx * k * w[b]; x[3 * b + 1] -= dy * k * w[b]; x[3 * b + 2] -= dz * k * w[b];
    };

    const quats = S.map(() => q0.clone());
    const axes = S.map(() => new THREE.Vector3(0, 1, 0).applyQuaternion(q0));
    let frame = 0;
    const steps = Math.ceil((this.frames / FPS) / dt);
    for (let n = 0; n <= steps; n++) {
      const t = this.start + n * dt;
      // Record.
      while (frame < this.frames && this.start + frame / FPS <= t + 1e-9) {
        S.forEach((_, k) => {
          const a = 6 * k;
          tmp.set(x[a + 3] - x[a], x[a + 4] - x[a + 1], x[a + 5] - x[a + 2]).normalize();
          // Carry the roll along with the axis.
          quats[k].premultiply(new THREE.Quaternion().setFromUnitVectors(axes[k], tmp)).normalize();
          axes[k].copy(tmp);
          this.body.set([(x[a] + x[a + 3]) / 2, (x[a + 1] + x[a + 4]) / 2, (x[a + 2] + x[a + 5]) / 2, quats[k].x, quats[k].y, quats[k].z, quats[k].w], (frame * S.length + k) * 7);
        });
        J.forEach((_, j) => {
          for (let k = 0; k < CORD; k++) {
            const i = cordNode(j, k) * 3;
            this.cords.set([x[i], x[i + 1], x[i + 2]], ((frame * J.length + j) * CORD + k) * 3);
          }
        });
        C.forEach((_, i) => {
          const a = top(i) * 3;
          const b = knot(i) * 3;
          this.tops.set([x[a], x[a + 1], x[a + 2], x[b], x[b + 1], x[b + 2], out[i] ? fill[i] : 0], (frame * C.length + i) * 7);
        });
        frame++;
      }
      if (frame >= this.frames) break;

      // Joints part and charges push the halves apart.
      J.forEach((_, j) => {
        if (fired[j] || t < opens[j]) return;
        fired[j] = true;
        const a = axes[j];
        const lower = mass[2 * j];
        const upper = mass[2 * j + 2];
        const kick = 11;
        const push = (i: number, v: number) => {
          o[3 * i] -= a.x * v * dt; o[3 * i + 1] -= a.y * v * dt; o[3 * i + 2] -= a.z * v * dt;
        };
        for (const i of [2 * j, 2 * j + 1]) push(i, (-kick * upper) / (lower + upper));
        for (const i of [2 * j + 2, 2 * j + 3]) push(i, (kick * lower) / (lower + upper));
      });
      C.forEach((c, i) => {
        if (out[i] || t < c.time) return;
        out[i] = true;
        const a = axes[jointOf[i]];
        const side = new THREE.Vector3(0.4, 0.2, 1).cross(a).normalize();
        const k = top(i);
        // The air takes the bag away from the falling rocket, upwards.
        const v = side.multiplyScalar(1.2).addScaledVector(a, 1).setY(14);
        o[3 * k] -= v.x * dt; o[3 * k + 1] -= v.y * dt; o[3 * k + 2] -= v.z * dt;
      });

      const landed = t >= I.landing;
      // Forces, with drag taken implicitly so light cloth in fast air stays steady.
      const h = Math.max(0, x[1]);
      const rho = I.density(h);
      const W = I.wind(h);
      const gust = 1 + 0.16 * Math.sin(t * 0.83 + 0.5) + 0.10 * Math.sin(t * 2.1) + 0.06 * Math.sin(t * 4.7 + 1.1);
      const [wx, wz] = [W.x * gust, W.y * gust];
      C.forEach((c, i) => {
        if (!out[i]) return;
        const a = top(i) * 3;
        const b = knot(i) * 3;
        const d = Math.hypot(x[a] - x[b], x[a + 1] - x[b + 1], x[a + 2] - x[b + 2]);
        const v = Math.hypot((x[a] - o[a]) / dt - wx, (x[a + 1] - o[a + 1]) / dt, (x[a + 2] - o[a + 2]) / dt - wz);
        if (taut[i] === Infinity && d > lines[i] * 0.93) {
          taut[i] = t;
          // A canopy fills over about eight of its own diameters of travel, but no later than the
          // simulated path, which slows down as soon as the parachute is out.
          full[i] = THREE.MathUtils.clamp((8 * 2 * c.radius) / Math.max(4, v), 0.18, 0.6);
        }
        if (landed) fill[i] += (0.16 - fill[i]) * (1 - Math.exp(-dt / 0.9));
        else if (t > taut[i]) {
          const k = (t - taut[i]) / full[i];
          fill[i] = k < 1 ? 0.1 + 0.9 * k * k * (3 - 2 * k) * (0.6 + 0.4 * k) : 1 + 0.13 * Math.exp(-(k - 1) * 2.2) * Math.sin((k - 1) * 5.5);
        }
      });
      for (let i = 0; i < N; i++) {
        let m = mass[i];
        let area = 0;
        if (i < nS) area = (S[i >> 1].y1 - S[i >> 1].y0) * I.radius * 1.1;
        else if (i < nS + J.length * inner) area = 0.002;
        else {
          const c = C[i - nS - J.length * inner];
          const f = fill[i - nS - J.length * inner];
          area = c.streamer ? c.radius * c.radius * 0.35 : 0.78 * Math.PI * c.radius * c.radius * f * f;
          // Air caught in the canopy moves with it.
          m += 0.5 * rho * 1.4 * (c.radius * f) ** 3;
          if (!landed && f > 0.5) {
            // Air spills from one side of the skirt, then the other.
            const p = t * (2 * Math.PI) / (2 * Math.PI * Math.sqrt((lines[i - nS - J.length * inner] + cordLen * 0.6) / G));
            const s = 0.05 * M * G * dt * dt / m;
            x[3 * i] += s * Math.cos(p); x[3 * i + 2] += s * Math.sin(p * 0.93 + 0.6);
          }
        }
        w[i] = 1 / m;
        let vx = (x[3 * i] - o[3 * i]) / dt;
        let vy = (x[3 * i + 1] - o[3 * i + 1]) / dt - G * dt;
        let vz = (x[3 * i + 2] - o[3 * i + 2]) / dt;
        const rx = vx - wx;
        const rz = vz - wz;
        const s = Math.hypot(rx, vy, rz);
        const k = 1 / (1 + (0.5 * rho * area * s * dt) / m);
        vx = wx + rx * k; vy *= k; vz = wz + rz * k;
        o[3 * i] = x[3 * i]; o[3 * i + 1] = x[3 * i + 1]; o[3 * i + 2] = x[3 * i + 2];
        x[3 * i] += vx * dt; x[3 * i + 1] += vy * dt; x[3 * i + 2] += vz * dt;
      }
      // Hold everything together.
      for (let it = 0; it < 16; it++) {
        J.forEach((_, j) => {
          if (fired[j]) for (let k = 0; k + 1 < CORD; k++) link(cordNode(j, k), cordNode(j, k + 1), cordLen / (CORD - 1), true, 0.9);
          else {
            // Still joined: end to end, and in line.
            link(2 * j + 1, 2 * j + 2, 0, false);
            link(2 * j, 2 * j + 3, S[j + 1].y1 - S[j].y0, false);
            for (let k = 1; k < CORD - 1; k++) for (let e = 0; e < 3; e++) x[3 * cordNode(j, k) + e] = x[3 * (2 * j + 1) + e];
          }
        });
        C.forEach((_, i) => {
          if (out[i]) link(knot(i), top(i), lines[i], true);
          else for (let e = 0; e < 3; e++) x[3 * top(i) + e] = x[3 * (2 * jointOf[i] + 1) + e];
        });
        S.forEach((s, k) => link(2 * k, 2 * k + 1, s.y1 - s.y0, false));
      }
      const t1 = t + dt;
      if (!landed) {
        if (drop == null && t > I.landing - 6) {
          // Coming in: ease the whole rig up so its lowest point, not its middle, meets the ground.
          let low = Infinity;
          for (let i = 0; i < nS; i++) low = Math.min(low, x[3 * i + 1]);
          drop = t;
          dropNeed = cg(x, now).y - low - c0.y + I.radius;
        }
        // Keep the common centre on the simulated path, in place and in speed.
        cg(x, now);
        cg(o, was);
        target(t1, want);
        const [dx, dy, dz] = [want.x - now.x, want.y - now.y, want.z - now.z];
        target(t, want);
        const [ex, ey, ez] = [want.x - was.x, want.y - was.y, want.z - was.z];
        for (let i = 0; i < N; i++) {
          x[3 * i] += dx; x[3 * i + 1] += dy; x[3 * i + 2] += dz;
          o[3 * i] += ex; o[3 * i + 1] += ey; o[3 * i + 2] += ez;
        }
      }
      if (x[1] < 60) {
        for (let i = 0; i < N; i++) {
          const floor = i < nS ? I.radius : 0.03;
          if (x[3 * i + 1] < floor) {
            x[3 * i + 1] = floor;
            o[3 * i + 1] = floor;
            // Slides to a stop.
            const grip = landed ? 0.12 : 0.5;
            o[3 * i] += (x[3 * i] - o[3 * i]) * grip;
            o[3 * i + 2] += (x[3 * i + 2] - o[3 * i + 2]) * grip;
          }
        }
      }
    }
  }

  private place(t: number): [number, number, number] {
    const f = THREE.MathUtils.clamp((t - this.start) * FPS, 0, this.frames - 1.001);
    const i = Math.floor(f);
    return [i, i + 1, f - i];
  }

  section(k: number, t: number, p: THREE.Vector3, q: THREE.Quaternion) {
    const [i, j, f] = this.place(t);
    const n = this.sections.length;
    const a = (i * n + k) * 7;
    const b = (j * n + k) * 7;
    const d = this.body;
    p.set(d[a] + (d[b] - d[a]) * f, d[a + 1] + (d[b + 1] - d[a + 1]) * f, d[a + 2] + (d[b + 2] - d[a + 2]) * f);
    q.set(d[a + 3], d[a + 4], d[a + 5], d[a + 6]).slerp(new THREE.Quaternion(d[b + 3], d[b + 4], d[b + 5], d[b + 6]), f);
  }
  cord(j: number, t: number, pts: THREE.Vector3[]) {
    const [i0, i1, f] = this.place(t);
    const n = this.planes.length;
    for (let k = 0; k < CORD; k++) {
      const a = ((i0 * n + j) * CORD + k) * 3;
      const b = ((i1 * n + j) * CORD + k) * 3;
      const d = this.cords;
      (pts[k] ??= new THREE.Vector3()).set(d[a] + (d[b] - d[a]) * f, d[a + 1] + (d[b + 1] - d[a + 1]) * f, d[a + 2] + (d[b + 2] - d[a + 2]) * f);
    }
  }
  top(c: number, t: number, p: THREE.Vector3, knot: THREE.Vector3): number {
    const [i, j, f] = this.place(t);
    const n = this.input.chutes.length;
    const a = (i * n + c) * 7;
    const b = (j * n + c) * 7;
    const d = this.tops;
    const l = (e: number) => d[a + e] + (d[b + e] - d[a + e]) * f;
    p.set(l(0), l(1), l(2));
    knot.set(l(3), l(4), l(5));
    return l(6);
  }
  /** When this joint parts. */
  parted(j: number): number {
    const y = this.planes[j];
    return Math.min(...this.input.chutes.filter((c) => Math.abs(c.joint - y) < 1e-9).map((c) => c.time));
  }
  static readonly cordPoints = CORD;
}

const GORES = 12;
const ACROSS = 5;
const DOWN = 16;

/** A canopy of sewn gores: folded while it streams, then filling, billowing between its lines and rippling at the skirt. */
export class Canopy {
  readonly group = new THREE.Group();
  private cloth: THREE.Mesh;
  private lines: THREE.LineSegments;
  private lineMat: THREE.LineBasicMaterial;
  private clothMat: THREE.MeshPhysicalMaterial;
  private readonly reach: number;

  constructor(private chute: Chute, details: DetailMaps) {
    const cols = GORES * (ACROSS + 1);
    const pos = new Float32Array(cols * (DOWN + 1) * 3);
    const uv = new Float32Array(cols * (DOWN + 1) * 2);
    const m = new Float32Array(cols * (DOWN + 1) * 2);
    const idx: number[] = [];
    const R = chute.radius;
    this.reach = R * 2.3;
    for (let i = 0; i <= DOWN; i++)
      for (let c = 0; c < cols; c++) {
        const k = i * cols + c;
        const g = Math.floor(c / (ACROSS + 1));
        const a = (g + (c % (ACROSS + 1)) / ACROSS) / GORES;
        uv.set([a, 1 - i / DOWN], k * 2);
        m.set([a * 2 * Math.PI * R * 0.7, (i / DOWN) * R], k * 2);
        if (i < DOWN && c % (ACROSS + 1) < ACROSS) idx.push(k, k + cols, k + 1, k + 1, k + cols, k + cols + 1);
      }
    const geo = new THREE.BufferGeometry();
    geo.setAttribute("position", new THREE.BufferAttribute(pos, 3).setUsage(THREE.DynamicDrawUsage));
    geo.setAttribute("normal", new THREE.BufferAttribute(new Float32Array(pos.length), 3).setUsage(THREE.DynamicDrawUsage));
    geo.setAttribute("uv", new THREE.BufferAttribute(uv, 2));
    geo.setAttribute("aM", new THREE.BufferAttribute(m, 2));
    geo.setIndex(idx);
    dress(geo);
    const n = cols * (DOWN + 1);
    geo.setAttribute("aVal", new THREE.BufferAttribute(new Float32Array(n), 1));
    geo.setAttribute("aGrid", new THREE.BufferAttribute(new Float32Array(n * 2), 2));
    geo.setAttribute("aFin", new THREE.BufferAttribute(new Float32Array(n), 1));
    // Panels, doubled seams between them, and tape round the skirt and the vent.
    const cv = document.createElement("canvas");
    cv.width = 1536;
    cv.height = 256;
    const x = cv.getContext("2d")!;
    const gw = cv.width / GORES;
    for (let g = 0; g < GORES; g++) {
      x.fillStyle = chute.colours[g % 2];
      x.fillRect(g * gw, 0, gw + 1, 256);
      x.fillStyle = "rgba(20,20,24,0.34)";
      x.fillRect(g * gw - 3, 0, 6, 256);
      x.fillStyle = "rgba(255,255,255,0.16)";
      x.fillRect(g * gw + 4, 0, 2, 256);
    }
    x.fillStyle = "rgba(20,20,24,0.5)";
    x.fillRect(0, 248, cv.width, 8);
    x.fillRect(0, 0, cv.width, 7);
    const tex = new THREE.CanvasTexture(cv);
    tex.colorSpace = THREE.SRGBColorSpace;
    tex.anisotropy = 8;
    this.clothMat = propMaterial({ ...LOOKS.nylon, color: "#ffffff", sheen: 0.25, sheenColor: new THREE.Color("#ffffff"), side: THREE.DoubleSide }, details);
    this.clothMat.map = tex;
    this.clothMat.emissiveMap = tex;
    this.cloth = new THREE.Mesh(geo, this.clothMat);
    this.cloth.castShadow = this.cloth.receiveShadow = true;
    this.cloth.frustumCulled = false;
    this.lineMat = new THREE.LineBasicMaterial({ color: "#ffffff", transparent: true, opacity: 0.85, toneMapped: false });
    this.lines = new THREE.LineSegments(new THREE.BufferGeometry().setAttribute("position", new THREE.BufferAttribute(new Float32Array(GORES * 6 * 6), 3).setUsage(THREE.DynamicDrawUsage)), this.lineMat);
    this.lines.frustumCulled = false;
    this.group.add(this.cloth, this.lines);
    this.group.visible = false;
  }

  /** `f`: how full it is; `top`: the middle of the skirt; `knot`: where the lines meet. */
  update(t: number, f: number, top: THREE.Vector3, knot: THREE.Vector3, sun: THREE.Color) {
    this.group.visible = f > 0;
    if (f <= 0) return;
    const R = this.chute.radius;
    const axis = top.clone().sub(knot);
    const dist = axis.length() || 1e-6;
    axis.divideScalar(dist);
    this.group.position.copy(top);
    this.group.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), axis);
    const age = t - this.chute.time;
    const open = THREE.MathUtils.clamp(f, 0, 1.2);
    const breathe = open > 0.9 ? 0.018 * Math.sin(t * 5.1) + 0.010 * Math.sin(t * 8.7 + 1) : 0;
    const a = R * (0.05 + 0.74 * open + breathe);
    const slack = Math.max(0, 1 - open);
    // The cloth keeps its length from vent to skirt as the mouth opens.
    const h = Math.sqrt(Math.max(0.05 * R * R, 2 * ((2 * R) / Math.PI) ** 2 - a * a) * (1 + 0.5 * slack));
    const geo = this.cloth.geometry;
    const p = geo.getAttribute("position") as THREE.BufferAttribute;
    const d = p.array as Float32Array;
    const cols = GORES * (ACROSS + 1);
    const inv = new THREE.Matrix4().compose(this.group.position, this.group.quaternion, new THREE.Vector3(1, 1, 1));
    const e = inv.elements;
    const skirt: number[] = [];
    for (let i = 0; i <= DOWN; i++) {
      const s = 0.06 + (0.94 * i) / DOWN;
      const phi = (s * Math.PI) / 2;
      const [sn, cs] = [Math.sin(phi), Math.cos(phi)];
      for (let c = 0; c < cols; c++) {
        const u = (Math.floor(c / (ACROSS + 1)) + (c % (ACROSS + 1)) / ACROSS) / GORES;
        const th = u * Math.PI * 2;
        const across = Math.abs(Math.sin((GORES * th) / 2));
        let r = a * sn * (1 + 0.075 * open * across * s) * (1 + slack * s * (0.30 * across - 0.10 + 0.07 * Math.cos(3 * th + 0.4)));
        // Ripples run up from the skirt, stronger while it is still loose.
        const rip = (0.008 + 0.022 * slack) * R * s * s * (0.5 + across);
        r += rip * Math.sin(4 * th - t * 9 + s * 5) + rip * 0.6 * Math.sin(3 * th + t * 7 - s * 6);
        let y = h * cs + rip * 0.8 * Math.sin(5 * th + t * 8);
        const sway = slack * R * 0.05 * (1 - s);
        let px = Math.cos(th) * r + sway * Math.sin(t * 9 + s * 4);
        const pz = Math.sin(th) * r + sway * Math.cos(t * 7.3 + s * 3);
        // On the ground the cloth lies over it, not through it.
        const wy = e[1] * px + e[5] * y + e[9] * pz + e[13];
        if (wy < 0.015) {
          const up = 0.015 + 0.02 * across * R - wy;
          px += e[1] * up;
          y += e[5] * up;
        }
        const k = (i * cols + c) * 3;
        d[k] = px;
        d[k + 1] = y;
        d[k + 2] = pz;
        if (i === DOWN && c % (ACROSS + 1) === 0) skirt.push(px, y, pz);
      }
    }
    p.needsUpdate = true;
    geo.computeVertexNormals();
    this.join(geo, cols);
    // Suspension lines: straight under load, bowed and shivering while slack.
    const lp = this.lines.geometry.getAttribute("position") as THREE.BufferAttribute;
    const q = lp.array as Float32Array;
    const sag = Math.max(0, 1 - dist / this.reach);
    let k = 0;
    for (let g = 0; g < GORES; g++) {
      const [x0, y0, z0] = [skirt[3 * g], skirt[3 * g + 1], skirt[3 * g + 2]];
      const bow = (sag * this.reach * 0.45 + 0.004 * R) * Math.sin(g * 2.4 + t * (3 + (g % 3)));
      const pt = (v: number) => {
        const b = Math.sin(v * Math.PI) * bow;
        q[k++] = x0 * (1 - v) + b * Math.cos(g * 1.7);
        q[k++] = y0 * (1 - v) - dist * v;
        q[k++] = z0 * (1 - v) + b * Math.sin(g * 1.7);
      };
      for (let j = 0; j < 6; j++) {
        pt(j / 6);
        pt((j + 1) / 6);
      }
    }
    lp.needsUpdate = true;
    // Sunlight comes through the cloth, and catches the lines.
    this.clothMat.emissive.copy(sun).multiplyScalar(0.075 * (0.4 + 0.6 * open));
    this.lineMat.color.copy(sun).multiplyScalar(0.2);
    void age;
  }

  /** Gore edges are doubled for the pattern; share their normals so seams stay smooth. */
  private join(geo: THREE.BufferGeometry, cols: number) {
    const n = geo.getAttribute("normal") as THREE.BufferAttribute;
    const a = n.array as Float32Array;
    for (let i = 0; i <= DOWN; i++)
      for (let g = 0; g < GORES; g++) {
        const l = (i * cols + g * (ACROSS + 1) + ACROSS) * 3;
        const r = (i * cols + ((g + 1) % GORES) * (ACROSS + 1)) * 3;
        for (let e = 0; e < 3; e++) a[l + e] = a[r + e] = (a[l + e] + a[r + e]) / 2;
      }
    n.needsUpdate = true;
  }

  dispose() {
    this.cloth.geometry.dispose();
    this.lines.geometry.dispose();
    this.clothMat.map?.dispose();
    this.clothMat.dispose();
    this.lineMat.dispose();
  }
}

/** A length of shock cord drawn through its points. */
export class Cord {
  readonly mesh: THREE.Mesh;
  private pts: THREE.Vector3[] = [];
  private static ALONG = 48;
  private static ROUND = 7;
  constructor(private r: number, details: DetailMaps) {
    const [A, B] = [Cord.ALONG, Cord.ROUND];
    const n = (A + 1) * (B + 1);
    const g = new THREE.BufferGeometry();
    g.setAttribute("position", new THREE.BufferAttribute(new Float32Array(n * 3), 3).setUsage(THREE.DynamicDrawUsage));
    g.setAttribute("normal", new THREE.BufferAttribute(new Float32Array(n * 3), 3).setUsage(THREE.DynamicDrawUsage));
    const m = new Float32Array(n * 2);
    const idx: number[] = [];
    for (let i = 0; i <= A; i++)
      for (let j = 0; j <= B; j++) {
        const k = i * (B + 1) + j;
        m.set([(j / B) * 0.012, i * 0.05], k * 2);
        if (i < A && j < B) idx.push(k, k + B + 1, k + 1, k + 1, k + B + 1, k + B + 2);
      }
    g.setAttribute("aM", new THREE.BufferAttribute(m, 2));
    g.setAttribute("uv", new THREE.BufferAttribute(new Float32Array(n * 2), 2));
    g.setIndex(idx);
    dress(g);
    g.setAttribute("aVal", new THREE.BufferAttribute(new Float32Array(n), 1));
    g.setAttribute("aGrid", new THREE.BufferAttribute(new Float32Array(n * 2), 2));
    g.setAttribute("aFin", new THREE.BufferAttribute(new Float32Array(n), 1));
    this.mesh = new THREE.Mesh(g, propMaterial({ ...LOOKS.kevlar, side: THREE.DoubleSide }, details));
    this.mesh.castShadow = true;
    this.mesh.frustumCulled = false;
    this.mesh.visible = false;
  }
  get points(): THREE.Vector3[] {
    return this.pts;
  }
  /** Redraw through `points`, relative to `origin` (kept near the rocket so nothing loses precision). */
  update(origin: THREE.Vector3, cam: THREE.PerspectiveCamera) {
    // Never thinner than about a pixel, or it breaks into dashes far away.
    const r = Math.max(this.r, cam.position.distanceTo(origin) * Math.tan(THREE.MathUtils.degToRad(cam.fov / 2)) * 0.0019);
    const [A, B] = [Cord.ALONG, Cord.ROUND];
    const c = new THREE.CatmullRomCurve3(this.pts.map((p) => p.clone().sub(origin)), false, "centripetal");
    const p = this.mesh.geometry.getAttribute("position") as THREE.BufferAttribute;
    const n = this.mesh.geometry.getAttribute("normal") as THREE.BufferAttribute;
    const at = new THREE.Vector3();
    const tg = new THREE.Vector3();
    const u = new THREE.Vector3(0.3, 0.1, 1);
    const v = new THREE.Vector3();
    for (let i = 0; i <= A; i++) {
      c.getPoint(i / A, at);
      c.getTangent(i / A, tg);
      if (!Number.isFinite(tg.x) || tg.lengthSq() < 0.5) tg.set(0, 1, 0);
      u.addScaledVector(tg, -u.dot(tg));
      if (u.lengthSq() < 1e-6) u.set(1, 0, 0);
      u.normalize();
      v.crossVectors(tg, u);
      for (let j = 0; j <= B; j++) {
        const a = (j / B) * Math.PI * 2;
        const [cs, sn] = [Math.cos(a), Math.sin(a)];
        const k = i * (B + 1) + j;
        const [nx, ny, nz] = [u.x * cs + v.x * sn, u.y * cs + v.y * sn, u.z * cs + v.z * sn];
        n.setXYZ(k, nx, ny, nz);
        p.setXYZ(k, at.x + nx * r, at.y + ny * r, at.z + nz * r);
      }
    }
    p.needsUpdate = n.needsUpdate = true;
    this.mesh.position.copy(origin);
  }
  dispose() {
    this.mesh.geometry.dispose();
    (this.mesh.material as THREE.Material).dispose();
  }
}
