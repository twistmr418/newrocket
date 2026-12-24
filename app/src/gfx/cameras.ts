import * as THREE from "three";
import type { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { filmSide, shotPose, type Frame } from "./shots";

export type CamMode = "director" | "cinematic" | "range" | "chase" | "onboard" | "side" | "free";

/** What the flight cameras film, set by the replay each frame. */
export interface Subject {
  /** Middle of the airframe, m. */
  at: THREE.Vector3;
  /** The rocket's attitude: its long axis is +y. */
  q: THREE.Quaternion;
  velocity: THREE.Vector3;
  time: number;
  length: number;
  radius: number;
  liftoff: number;
  burnout: number;
  apogee: number;
  landing: number;
  /** When each parachute comes out, s. */
  deploys: number[];
  /** Height of the whole recovery rig above the airframe, m (0 while stowed). */
  rig: number;
  /** Centre of the open canopy. */
  canopy: THREE.Vector3 | null;
  /** Where its lines meet. */
  knot: THREE.Vector3 | null;
  /** The same for the last parachute out, packed or not, and its radius. */
  mainKnot: THREE.Vector3 | null;
  mainSpread: number;
  /** Height of its lines above the ground as the rocket lands, m. */
  stack: number;
  /** Radius of that parachute when full, m. */
  spread: number;
  touchdown: THREE.Vector3;
  /** Width of the picture over its height. */
  aspect?: number;
  thrust: number;
  /** The section that carries the onboard camera, as if the whole rocket were still on it. */
  pod: { at: THREE.Vector3; q: THREE.Quaternion };
}

/** A camera placement relative to the subject, so blends keep the rocket in shot at any speed. */
export interface Pose {
  off: THREE.Vector3;
  /** Point looked at, relative to the subject. */
  aim: THREE.Vector3;
  up: THREE.Vector3;
  fov: number;
}

const Y = new THREE.Vector3(0, 1, 0);
const rad = THREE.MathUtils.degToRad;
const deg = THREE.MathUtils.radToDeg;
const lerp = THREE.MathUtils.lerp;
const smooth = (a: number, b: number, x: number) => THREE.MathUtils.smootherstep(x, a, b);
const REDUCED = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

const pose = (): Pose => ({ off: new THREE.Vector3(1, 0, 0), aim: new THREE.Vector3(), up: Y.clone(), fov: 35 });

/** Critically damped follow of a vector: eases in and out, never overshoots. */
class Damped {
  readonly v = new THREE.Vector3();
  private d = new THREE.Vector3();
  live = false;
  set(x: THREE.Vector3) {
    this.v.copy(x);
    this.d.set(0, 0, 0);
    this.live = true;
  }
  to(x: THREE.Vector3, time: number, dt: number): THREE.Vector3 {
    if (!this.live || REDUCED) {
      this.set(x);
      return this.v;
    }
    const w = 2 / time;
    const e = Math.exp(-w * dt);
    const c = this.v.clone().sub(x);
    const t = this.d.clone().addScaledVector(c, w).multiplyScalar(dt);
    this.d.addScaledVector(t, -w).multiplyScalar(e);
    this.v.copy(x).add(c.add(t).multiplyScalar(e));
    return this.v;
  }
}

/** The same for one number. */
class Damped1 {
  v = 0;
  private d = 0;
  live = false;
  to(x: number, time: number, dt: number): number {
    if (!this.live || REDUCED) {
      this.v = x;
      this.d = 0;
      this.live = true;
      return x;
    }
    const w = 2 / time;
    const e = Math.exp(-w * dt);
    const c = this.v - x;
    const t = (this.d + w * c) * dt;
    this.d = (this.d - w * t) * e;
    this.v = x + (c + t) * e;
    return this.v;
  }
}

/** The camera crew for a flight: each view is a pose, and changing view is one smooth move. */
export class FlightCameras {
  mode: CamMode = "cinematic";
  /** The frame of the film to show in the cinematic view; between its shots, null. */
  frame: Frame | null = null;
  /** Set by the replay: `blend` 0 (ground) to 1 (chase), `close` eases in to a paused moment, `hold` lets the user orbit. */
  director = { blend: 0, close: 0, hold: false, free: false };
  /** The operator's place on the ground, m. */
  readonly ground = new THREE.Vector3(60, 1.6, 60);
  /** The user has taken hold of the view. */
  private grabbed = false;
  private from: Pose | null = null;
  private k = 1;
  private span = 1.4;
  private now = pose();
  private aim = new Damped();
  private fov = new Damped1();
  private side = new Damped();
  private wide = new Damped1();
  private mid = new Damped();
  private level = new Damped1();
  private apart = new Damped1();
  private shot = "";
  private lastAt: THREE.Vector3 | null = null;
  private t0 = 0;
  /** How far the chase camera has come on its way up past the nose, 0 to 1. */
  private climb = 0;
  /** Towards the sun. */
  readonly sun = new THREE.Vector3(1, 0.2, 0);

  constructor(private camera: THREE.PerspectiveCamera, private controls: OrbitControls) {}

  start(ground: THREE.Vector3) {
    this.ground.copy(ground);
    this.from = null;
    this.k = 1;
    this.shot = "";
    this.release();
  }

  private release() {
    this.grabbed = false;
    this.aim.live = this.fov.live = this.side.live = this.wide.live = this.mid.live = this.level.live = this.apart.live = false;
    this.lastAt = null;
    this.climb = 0;
  }

  setMode(m: CamMode, live: boolean) {
    if (m === this.mode && !this.grabbed) return;
    this.mode = m;
    this.shot = "";
    if (live) this.glide(1.5);
    this.release();
  }

  /** Move from the present view to whatever comes next over `s` seconds. */
  private glide(s: number) {
    this.from = { off: this.now.off.clone(), aim: this.now.aim.clone(), up: this.now.up.clone(), fov: this.now.fov };
    this.k = REDUCED ? 1 : 0;
    this.span = s;
  }

  /** The user started to drag. True when this view lets them take over. */
  grab(): boolean {
    if (this.mode === "director" && !this.director.hold) return false;
    if (this.mode === "director") this.director.free = true;
    if (this.mode === "onboard" || this.mode === "range" || this.mode === "cinematic" || this.mode === "side") return false;
    this.grabbed = true;
    return true;
  }

  get orbiting(): boolean {
    return this.grabbed || this.mode === "free";
  }

  /** Place the camera for this frame. */
  update(dt: number, s: Subject, aspect: number) {
    const cam = this.camera;
    this.t0 += dt;
    if (this.orbiting && this.k >= 1) {
      // The user orbits; the rocket stays put on screen.
      const d = s.at.clone().sub(this.lastAt ?? this.controls.target);
      if (!this.lastAt) this.controls.target.copy(s.at).sub(d);
      this.controls.target.add(d);
      cam.position.add(d);
      this.lastAt = s.at.clone();
      this.controls.enabled = true;
      cam.up.lerp(Y, 1 - Math.exp(-dt / 0.3)).normalize();
      cam.fov += (38 - cam.fov) * (1 - Math.exp(-dt / 0.4));
      cam.updateProjectionMatrix();
      this.now.off.copy(cam.position).sub(s.at);
      this.now.aim.copy(this.controls.target).sub(s.at);
      this.now.up.copy(cam.up);
      this.now.fov = cam.fov;
      return;
    }
    this.controls.enabled = false;
    s.aspect = aspect;
    let want = this.poseFor(dt, s, aspect);
    if (this.from && this.k < 1) {
      this.k = Math.min(1, this.k + dt / this.span);
      want = mix(this.from, want, smooth(0, 1, this.k));
      if (this.k >= 1) this.from = null;
    }
    this.now = want;
    cam.position.copy(s.at).add(want.off);
    // Never under the ground.
    cam.position.y = Math.max(cam.position.y, 0.12);
    cam.up.copy(want.up);
    const look = s.at.clone().add(want.aim);
    cam.lookAt(look);
    cam.fov = want.fov;
    cam.updateProjectionMatrix();
    this.controls.target.copy(look);
    this.lastAt = s.at.clone();
  }

  private poseFor(dt: number, s: Subject, aspect: number): Pose {
    switch (this.mode) {
      case "director": return this.directed(dt, s);
      case "range": return this.tracking(dt, s, this.ground, 4);
      case "chase": return this.chase(dt, s);
      case "onboard": return this.onboard(s, 0.35);
      case "side": return this.sideOn(dt, s, aspect);
      case "cinematic": return this.filmed(dt, s);
      default: return this.chase(dt, s);
    }
  }

  /** Between the airframe and its open parachute; shifts gently as one fills or the next takes over. */
  private middle(dt: number, s: Subject): THREE.Vector3 {
    return this.mid.to(s.canopy ? s.canopy.clone().sub(s.at).multiplyScalar(0.5) : new THREE.Vector3(), 0.9, dt);
  }

  /**
   * An operator with a long lens on a tripod: pans to the rocket and zooms to
   * hold its size, a little behind fast moves, and pulls out when a parachute opens.
   */
  private tracking(dt: number, s: Subject, from: THREE.Vector3, room: number): Pose {
    const p = pose();
    const off = from.clone().sub(s.at);
    const d = off.length();
    const tall = this.wide.to(Math.log(Math.max(s.length * room, 2.2) + s.rig * 1.5), 0.9, dt);
    const fov = THREE.MathUtils.clamp(deg(2 * Math.atan(Math.exp(tall) / 2 / d)), 0.2, 42);
    // Aim error as an angle seen by the operator, so it means the same at any range.
    const lift = s.canopy ? s.canopy.clone().sub(s.at).multiplyScalar(0.5) : new THREE.Vector3();
    const dir = off.clone().negate().add(lift).normalize();
    const aim = this.aim.to(dir, 0.2, dt).clone().normalize();
    const seen = rad(this.fov.live ? Math.exp(this.fov.v) : fov);
    // However fast the move, the whole rocket stays in the frame, clear of the
    // readings along the top; it nears that limit gently.
    const half = s.length / 2 / d / seen;
    const cap = seen * THREE.MathUtils.clamp(0.36 - half, 0.03, 1 / 6);
    const lag = aim.angleTo(dir);
    if (lag > 1e-6) aim.copy(dir.clone().lerp(aim, (cap * Math.tanh(lag / cap)) / lag).normalize());
    p.fov = Math.exp(this.fov.to(Math.log(fov), 0.35, dt));
    p.off.copy(off);
    p.aim.copy(off).addScaledVector(aim, d);
    return p;
  }

  /** From the ground up into the flying shot above the nose. */
  private directed(dt: number, s: Subject): Pose {
    const d = this.director;
    if (d.hold && d.blend < 1) d.blend = Math.min(1, d.blend + dt / 1.2);
    const e = smooth(0, 1, d.blend);
    const ground = this.tracking(dt, s, this.ground, 4);
    if (e <= 0) return ground;
    const c = this.flying(dt, s, 0.35 + 0.65 * d.blend, 1 - 0.03 * d.close);
    return mix(ground, c, e);
  }

  /**
   * Flying with the rocket: from under the fins, with the flame against the
   * sky, round to its sunlit side with the desert behind, then down until it
   * stands clear against the sky. Under a parachute, beside the rig.
   */
  private chase(dt: number, s: Subject): Pose {
    this.climb = s.time <= s.liftoff ? 0 : Math.min(1, this.climb + dt / (REDUCED ? 0.01 : 4.5));
    return this.flying(dt, s, this.climb, 1);
  }

  /** The flying shot: `u` from under the fins (0) to above the nose (1); `near` brings it closer. */
  private flying(dt: number, s: Subject, u: number, near: number): Pose {
    const p = pose();
    const L = s.length;
    const e1 = smooth(0, 0.5, u);
    const e2 = smooth(0.4, 1, u);
    // Slowing down towards the top, the rocket tips over: straighten the picture.
    const level = this.level.to(s.rig > 0 ? 1 : 1 - smooth(12, 70, s.velocity.length() + (s.time < s.burnout ? 70 : 0)), 1.6, dt);
    // Bearings are taken from the sun, so the light always falls across the body.
    const sun = Math.atan2(this.sun.z, this.sun.x);
    const side = sun + filmSide(this.sun) * (lerp(1.9, 1.05, e1) + 0.14 * e2) - this.t0 * 0.008;
    let up = lerp(lerp(-0.36, 0.14, e1) - 0.26 * e2, -0.04, level);
    p.fov = 36;
    const tall = Math.exp(this.apart.to(Math.log(L * lerp(lerp(1.55, 1.85, e1) - 0.1 * e2, 1.5, level) + s.rig * 1.25), 0.9, dt));
    const reach = (near * tall) / (2 * Math.tan(rad(p.fov / 2)));
    // Stay clear of the ground.
    up = Math.max(up, Math.asin(THREE.MathUtils.clamp((0.35 - s.at.y) / reach, -1, 1)));
    p.aim.copy(this.middle(dt, s)).addScaledVector(Y, -0.1 * L * (1 - level));
    p.off.set(Math.cos(side) * Math.cos(up), Math.sin(up), Math.sin(side) * Math.cos(up)).multiplyScalar(reach).add(p.aim);
    // Lean the picture as the rocket pulls ahead.
    const look = p.aim.clone().sub(p.off).normalize();
    p.up.copy(Y).applyAxisAngle(look, -lerp(0.12, 0.44, e2) * (1 - level));
    return p;
  }

  /** A camera pod on the airframe, looking back past the fins to the ground. */
  private onboard(s: Subject, along: number): Pose {
    const p = pose();
    const g = this.ground.clone().setY(0).normalize();
    const out = g.applyQuaternion(s.pod.q);
    const a = Y.clone().applyQuaternion(s.pod.q);
    const stand = s.radius * 1.9 + 0.035;
    p.off.copy(s.pod.at).sub(s.at).addScaledVector(out, stand).addScaledVector(a, s.length * (0.5 - along));
    p.aim.copy(p.off).addScaledVector(a, -1).addScaledVector(out, 0.13);
    p.up.copy(out);
    p.fov = 78;
    return p;
  }

  /** Level with the rocket, square on to its path, with room ahead of it. */
  private sideOn(dt: number, s: Subject, aspect: number): Pose {
    const p = pose();
    const flat = new THREE.Vector3(s.velocity.x, 0, s.velocity.z);
    const g = this.ground.clone().setY(0).normalize();
    let n = g;
    if (flat.length() > 3) {
      n = flat.normalize().cross(Y);
      if (n.dot(g) < 0) n.negate();
    }
    this.side.to(n, 2, dt);
    p.fov = 30;
    const tall = s.length * 1.75 + s.rig * 1.6;
    const r = Math.exp(this.wide.to(Math.log(tall / (2 * Math.tan(rad(p.fov / 2))) / Math.min(1, aspect)), 0.9, dt));
    p.off.copy(this.side.v).normalize().multiplyScalar(r);
    const lead = s.velocity.clone().multiplyScalar(1 / Math.max(30, s.velocity.length())).multiplyScalar(s.length * 0.12);
    // Under a parachute: from the top of the canopy to the part hanging lowest.
    const mid = s.canopy ? s.canopy.clone().sub(s.at).multiplyScalar(0.5).addScaledVector(Y, -s.length * 0.3) : lead;
    p.aim.copy(this.aim.to(mid, 0.8, dt));
    p.off.add(p.aim);
    return p;
  }

  /** The film's own camera, with hard cuts from shot to shot; between shots, the flying one. */
  private filmed(dt: number, s: Subject): Pose {
    const f = this.frame;
    const name = f?.shot.name ?? "";
    if (name !== this.shot) {
      this.shot = name;
      this.release();
      this.from = null;
    }
    if (f) return shotPose(f, s, this.sun, REDUCED);
    this.climb = 1;
    return this.flying(dt, s, s.time <= s.liftoff ? 0 : 1, 1);
  }
}

/** Between two poses: turn the direction, and change distance and lens by ratio, so nothing swoops. */
function mix(a: Pose, b: Pose, k: number): Pose {
  if (k <= 0) return a;
  if (k >= 1) return b;
  const la = Math.max(1e-3, a.off.length());
  const lb = Math.max(1e-3, b.off.length());
  const da = a.off.clone().divideScalar(la);
  const db = b.off.clone().divideScalar(lb);
  const q = new THREE.Quaternion().setFromUnitVectors(da, db);
  const dir = da.applyQuaternion(new THREE.Quaternion().slerp(q, k));
  // The zoom and the approach happen together, or the rocket would balloon or shrink in between.
  const l = Math.exp(Math.log(la) + (Math.log(lb) - Math.log(la)) * k);
  const size = (p: Pose, d: number) => Math.log(2 * d * Math.tan(rad(p.fov / 2)));
  const h = Math.exp(size(a, la) + (size(b, lb) - size(a, la)) * k);
  return {
    off: dir.multiplyScalar(l),
    aim: a.aim.clone().multiplyScalar(1 - k).addScaledVector(b.aim, k),
    up: a.up.clone().lerp(b.up, k).normalize(),
    fov: THREE.MathUtils.clamp(deg(2 * Math.atan(h / (2 * l))), 0.1, 90),
  };
}
