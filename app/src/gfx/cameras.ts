import * as THREE from "three";
import type { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";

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
  touchdown: THREE.Vector3;
  thrust: number;
  /** The section that carries the onboard camera, as if the whole rocket were still on it. */
  pod: { at: THREE.Vector3; q: THREE.Quaternion };
}

/** A camera placement relative to the subject, so blends keep the rocket in shot at any speed. */
interface Pose {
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
  mode: CamMode = "director";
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
      case "cinematic": return this.cinematic(dt, s, aspect);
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
   * light, round and up until the camera looks down past the nose at the
   * trail and the ground. Under a parachute, beside the rig.
   */
  private chase(dt: number, s: Subject): Pose {
    this.climb = s.time <= s.liftoff ? 0 : Math.min(1, this.climb + dt / (REDUCED ? 0.01 : 4.5));
    return this.flying(dt, s, this.climb, 1);
  }

  /** The flying shot: `u` from under the fins (0) to above the nose (1); `near` brings it closer. */
  private flying(dt: number, s: Subject, u: number, near: number): Pose {
    const p = pose();
    const L = s.length;
    const e1 = smooth(0, 0.42, u);
    const e2 = smooth(0.14, 1, u);
    // Slowing down towards the top, the rocket tips over: come down level with it.
    const level = this.level.to(s.rig > 0 ? 1 : 1 - smooth(12, 70, s.velocity.length() + (s.time < s.burnout ? 70 : 0)), 1.6, dt);
    // Bearings are taken from the sun, so the light always falls across the body.
    const sun = Math.atan2(this.sun.z, this.sun.x);
    const side = sun + lerp(2.67, 1.36, e1) - 0.64 * e2 - this.t0 * 0.012;
    let up = lerp(lerp(-0.46, 0.78, e1) + 0.40 * e2, s.rig > 0 ? 0.08 : 0.42, level);
    const apart = L * (lerp(1.26, 0.97, e1) - 0.07 * e2);
    const reach = near * Math.exp(this.apart.to(Math.log(lerp(apart, L * 1.15, level) + s.rig * 1.25), 0.9, dt));
    // Stay clear of the ground.
    up = Math.max(up, Math.asin(THREE.MathUtils.clamp((0.35 - s.at.y) / reach, -1, 1)));
    p.off.set(Math.cos(side) * Math.cos(up), Math.sin(up), Math.sin(side) * Math.cos(up)).multiplyScalar(reach);
    p.aim.copy(this.middle(dt, s)).addScaledVector(Y, L * lerp(-0.115, 0.06 + 0.09 * e2, e1) * (1 - level));
    if (s.rig > 0) p.off.add(p.aim);
    p.fov = lerp(57, 60, e1) - 14 * level;
    // Lean the picture a little as the view steepens.
    const look = p.aim.clone().sub(p.off).normalize();
    p.up.copy(Y).applyAxisAngle(look, -lerp(0.06, 0.34, e1) * (1 - level));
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

  /** The flight cut together like launch coverage: each stage of flight has its own camera. */
  private cinematic(dt: number, s: Subject, aspect: number): Pose {
    const t = s.time;
    const L = s.length;
    const burn = Math.max(0.3, s.burnout - s.liftoff);
    const first = s.deploys[0] ?? s.apogee + 1;
    const last = s.deploys[s.deploys.length - 1] ?? first;
    const cuts: [string, number][] = [
      ["pad", -1e9],
      ["track", s.liftoff + Math.min(0.35, burn * 0.2)],
      ["onboard", s.liftoff + burn * 0.55],
      ["side", s.burnout + Math.max(1.2, (s.apogee - s.burnout) * 0.16)],
      ["track2", s.burnout + (s.apogee - s.burnout) * 0.5],
      ["over", s.apogee - Math.min(2.6, (s.apogee - s.burnout) * 0.25)],
      ["deploy", first - 0.6],
      ["drift", first + 7],
    ];
    if (last > first + 12) cuts.push(["deploy2", last - 0.8], ["drift2", last + 8]);
    cuts.push(["land", Math.max(s.landing - 9, last + 4)]);
    let shot = "pad";
    for (const [n, at] of cuts) if (t >= at) shot = n;
    if (shot !== this.shot) {
      this.shot = shot;
      this.release();
      this.from = null;
      this.t0 = 0;
    }
    const g = this.ground.clone().setY(0).normalize();
    const p = pose();
    switch (shot) {
      case "pad": {
        // Low on the ground beside the stand, looking up the airframe.
        const at = g.clone().applyAxisAngle(Y, 0.5).multiplyScalar(L * 1.35 + 0.6).setY(0.16 + L * 0.04);
        const off = at.sub(s.at);
        p.off.copy(off);
        p.aim.copy(this.aim.to(new THREE.Vector3(0, -L * 0.12, 0), 0.5, dt));
        p.fov = 46;
        return p;
      }
      case "track": return this.tracking(dt, s, this.ground, 5);
      case "track2": return this.tracking(dt, s, this.ground.clone().applyAxisAngle(Y, 1.1), 7);
      case "onboard": return this.onboard(s, 0.3);
      case "side": return this.sideOn(dt, s, aspect);
      case "land": {
        const near = s.touchdown.clone().addScaledVector(g, 9 + L * 4).setY(1.5);
        return this.tracking(dt, s, near, 4);
      }
      case "over": {
        // High above the arc, the ground spread out below.
        const r = L * 3.4;
        p.off.copy(g).applyAxisAngle(Y, 0.9 + this.t0 * 0.05).multiplyScalar(r).addScaledVector(Y, r * 0.55);
        p.fov = 48;
        return p;
      }
      default: {
        const wide = shot.startsWith("drift");
        const r = Math.exp(this.wide.to(Math.log(L * (wide ? 2.2 : 2.6) + s.rig * (wide ? 1.35 : 1.1)), 0.9, dt));
        p.off.copy(g).applyAxisAngle(Y, (shot.endsWith("2") ? -0.8 : 0.3) + this.t0 * 0.05).multiplyScalar(r).addScaledVector(Y, r * (wide ? -0.18 : 0.12));
        p.aim.copy(this.aim.to(s.canopy ? s.canopy.clone().sub(s.at).multiplyScalar(0.5) : new THREE.Vector3(0, L * 0.3, 0), 0.7, dt));
        p.off.add(p.aim);
        p.fov = 44;
        return p;
      }
    }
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
