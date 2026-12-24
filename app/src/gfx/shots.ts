import * as THREE from "three";
import type { Pose, Subject } from "./cameras";

/**
 * The flight as a short film: each stage has its own camera and its own speed,
 * slow where things happen fast. Distances follow the size of the rocket and
 * its parachutes, times follow the flight, and bearings are taken from the
 * sun, so the light falls the same way on every design.
 */

export type ShotName = "stand" | "wide" | "liftoff" | "above" | "chase" | "apogee" | "main" | "landing";

export interface Shot {
  name: ShotName;
  /** What the readings call this camera. */
  camera: string;
  /** Flight time at its first and last frame, s. Before lift-off is negative. */
  from: number;
  to: number;
  /** How long it is on screen, s. */
  seconds: number;
}

/** A moment of the film. */
export interface Frame {
  shot: Shot;
  /** How far through the shot, 0 to 1. */
  u: number;
  /** Flight time, s. */
  time: number;
}

export interface FilmedFlight {
  ignition: number;
  burnout: number;
  apogee: number;
  landing: number;
  deploys: number[];
  /** Rocket length, m. */
  length: number;
  /** Height above the pad at a flight time, m. */
  height: (t: number) => number;
}

/** Length of the rocket the shots were first framed on, m. */
const MODEL = 1.477;
/** Radius of its main parachute, m. */
const MODEL_CANOPY = 0.533;

export class Reel {
  readonly shots: Shot[] = [];
  readonly length: number;
  private starts: number[] = [];

  constructor(f: FilmedFlight) {
    const t0 = f.ignition;
    const burn = Math.max(0.2, f.burnout - t0);
    const pad = f.height(t0);
    // The lift-off shot ends once the rocket has climbed out of the picture.
    let clear = t0 + 0.02;
    while (clear < t0 + burn * 0.45 && f.height(clear) - pad < f.length * 5.9) clear += 0.005;
    const first = f.deploys[0];
    const top = first != null && Math.abs(first - f.apogee) < 4 ? first : f.apogee;
    const last = f.deploys[f.deploys.length - 1];
    const plan: Shot[] = [
      { name: "stand", camera: "Pad", from: t0 - 6.4, to: t0 - 2.2, seconds: 4.2 },
      { name: "wide", camera: "Pad", from: t0 - 2.2, to: t0 - 0.1, seconds: 2.8 },
      { name: "liftoff", camera: "Pad", from: t0 - 0.035, to: clear, seconds: 4.4 },
      { name: "above", camera: "Chase", from: clear + 0.015 * burn, to: clear + 0.46 * (f.burnout - clear), seconds: 3.8 },
      { name: "chase", camera: "Chase", from: t0 + 0.663 * burn, to: t0 + 1.028 * burn, seconds: 8.4 },
      { name: "apogee", camera: "Chase", from: top - 0.9, to: top + 1.3, seconds: 4.4 },
    ];
    if (last != null && last > top + 4) plan.push({ name: "main", camera: "Chase", from: last - 0.02, to: last + 1.65, seconds: 5 });
    plan.push({ name: "landing", camera: "Landing", from: f.landing - 1.35, to: f.landing + (f.deploys.length ? 1.1 : -0.02), seconds: 6 });
    let at = 0;
    let end = -Infinity;
    for (const s of plan) {
      // Short flights have no room for every shot.
      s.from = Math.max(s.from, end);
      if (s.to - s.from < 0.02) continue;
      end = s.to;
      this.shots.push(s);
      this.starts.push(at);
      at += s.seconds;
    }
    this.length = at;
  }

  /** The frame `film` seconds in. */
  at(film: number): Frame {
    let i = this.shots.length - 1;
    while (i > 0 && film < this.starts[i]) i--;
    const shot = this.shots[i];
    const u = THREE.MathUtils.clamp((film - this.starts[i]) / shot.seconds, 0, 1);
    return { shot, u, time: shot.from + (shot.to - shot.from) * u };
  }

  /** Where in the film a flight time is, or null when no shot shows it. */
  find(time: number): number | null {
    const i = this.shots.findIndex((s) => time >= s.from - 1e-6 && time < s.to);
    if (i < 0) return null;
    const s = this.shots[i];
    return this.starts[i] + (s.seconds * Math.max(0, time - s.from)) / (s.to - s.from);
  }

  /** The start of the first shot after a flight time, in film seconds, or null after the last. */
  next(time: number): number | null {
    const i = this.shots.findIndex((s) => s.from >= time);
    return i < 0 ? null : this.starts[i];
  }
}

const Y = new THREE.Vector3(0, 1, 0);
const V = (x = 0, y = 0, z = 0) => new THREE.Vector3(x, y, z);
const lerp = THREE.MathUtils.lerp;
const ss = (a: number, b: number, x: number) => THREE.MathUtils.smoothstep(x, a, b);
const e3 = (u: number) => ss(0, 1, u);

/** A held camera's small unsteadiness. */
const hand = (t: number, k: number) => V(
  Math.sin(t * 1.9 + k) + 0.6 * Math.sin(t * 4.3 + 2 * k) + 0.25 * Math.sin(t * 9.1 + k),
  Math.sin(t * 2.3 + k * 3) + 0.5 * Math.sin(t * 5.1 + k),
  Math.sin(t * 1.7 + k * 5),
);

/** `up` for a camera looking along `look`, turned by `roll`. */
const rolled = (look: THREE.Vector3, roll: number) => {
  const r = look.clone().cross(Y).normalize();
  const u = r.clone().cross(look);
  return u.multiplyScalar(Math.cos(roll)).addScaledVector(r, -Math.sin(roll));
};

/** Which side of the sun the film is shot from: the one that keeps the launch rail (towards -x) from hiding the rocket. */
export const filmSide = (sun: THREE.Vector3): 1 | -1 => {
  const az = Math.atan2(sun.z, sun.x);
  // How squarely the rail stands before the camera in the opening shots.
  const hidden = (k: number) => Math.max(...[2.42, 2.29, 2.16, 1.45, 1.08].map((a) => -Math.cos(az + k * (Math.PI / 10 + a))));
  return hidden(1) <= hidden(-1) ? 1 : -1;
};
/** The bearing the film is shot around, rad from +x; the paint's lettering faces it. */
export const filmBearing = (sun: THREE.Vector3) => Math.atan2(sun.z, sun.x) + (filmSide(sun) * Math.PI) / 10;

/** How far round from the film's bearing its cameras stand, rad: the sun falls on one side of the body, a little from the front, and the far side goes into shade. */
export const LIT = 0.87;

/** Where the camera stands for a frame of the film. `still` leaves out the shake. */
export function shotPose(f: Frame, s: Subject, sun: THREE.Vector3, still: boolean): Pose {
  const { u, time: t } = f;
  const L = s.length;
  const K = L / MODEL;
  const bearing = filmBearing(sun);
  const side = filmSide(sun);
  const dir = (an: number, el = 0) => V(Math.cos(bearing + side * an) * Math.cos(el), Math.sin(el), Math.sin(bearing + side * an) * Math.cos(el));
  const shake = (rate: number, k: number, size: number) => (still ? V() : hand(t * rate, k).multiplyScalar(size));
  const axis = Y.clone().applyQuaternion(s.q);
  /** From places in the world to places seen from the rocket. */
  const world = (eye: THREE.Vector3, target: THREE.Vector3, fov: number, roll = 0): Pose => {
    eye.y = Math.max(eye.y, 0.1);
    return { off: eye.clone().sub(s.at), aim: target.clone().sub(s.at), up: rolled(target.clone().sub(eye).normalize(), roll), fov };
  };
  const nozzle = s.at.clone().addScaledVector(axis, -L / 2);
  const wideView = (s.aspect ?? 1.78) > 1.2;
  /** Turn the picture so what it looks at stands `k` of the way from the middle to the right edge, clear of the words on the left. */
  const aside = (p: Pose, k: number): Pose => {
    if (!wideView) return p;
    const look = p.aim.clone().sub(p.off);
    const [far, ahead] = [look.length(), look.normalize()];
    const right = ahead.clone().cross(p.up).normalize();
    // The same tilt of the horizon after the turn as before it.
    const flat = ahead.clone().cross(Y).normalize();
    const roll = Math.atan2(-p.up.dot(flat), p.up.dot(flat.clone().cross(ahead)));
    p.aim.addScaledVector(right, -k * far * Math.tan(THREE.MathUtils.degToRad(p.fov / 2)) * (s.aspect ?? 1.78));
    p.up = rolled(p.aim.clone().sub(p.off).normalize(), roll);
    return p;
  };
  /** How far off a lens sees `tall` metres from top to bottom. */
  const back = (tall: number, fov: number) => tall / (2 * Math.tan(THREE.MathUtils.degToRad(fov / 2)));
  switch (f.shot.name) {
    case "stand": {
      // Close by the airframe with a long lens, rising from the fins to the nose against the sky.
      const e = 0.3 * u + 0.7 * e3(u);
      const fov = 26;
      const y = nozzle.y + lerp(0.2, 1.2, e) * K;
      const eye = dir(lerp(LIT + 0.25, LIT - 0.05, e)).multiplyScalar(back(0.74 * K, fov));
      eye.y = Math.max(0.14 * K, y - lerp(0.1, 0.42, e) * K);
      return aside(world(eye, V(0, y, 0), fov), 0.28);
    }
    case "wide": {
      const fov = 30;
      const eye = dir(lerp(LIT + 0.1, LIT - 0.05, u)).multiplyScalar(back(lerp(2.5, 2.35, u) * K, fov));
      eye.y = 0.2 * K;
      return aside(world(eye, V(0, nozzle.y + 0.62 * K, 0), fov), 0.3);
    }
    case "liftoff": {
      const fov = lerp(30, 34, e3(u));
      const eye = dir(lerp(LIT + 0.1, LIT, u)).multiplyScalar(back(2.6 * K, 30));
      eye.y = 0.24 * K;
      const j = shake(30, 1, 0.004 * K * ss(0.05, 0.2, u) * (1 - 0.5 * u));
      const y = Math.min(nozzle.y + 0.42 * K, (1.1 + 5.2 * ss(0.12, 1, u) ** 1.1) * K);
      return aside(world(eye.add(j), V(0, y, 0).addScaledVector(j, 1.5), fov), 0.24);
    }
    case "above": {
      // Climbing just ahead of the nose and looking back down: the smoke leads to the pad, the mountains stand along the top.
      const e = e3(u);
      const fov = 60;
      const j = shake(14, 6, 0.0025 * K);
      const an = lerp(LIT + 0.1, LIT - 0.1, e);
      const tip = lerp(0.42, 0.36, e);
      const off = dir(an).multiplyScalar(lerp(1.3, 1.42, e) * K).add(V(0, L / 2 + lerp(0.3, 0.12, e) * K, 0)).add(j);
      const look = dir(an, 0).negate().multiplyScalar(Math.cos(tip)).setY(-Math.sin(tip));
      return aside({ off, aim: off.clone().addScaledVector(look, 2 * K).addScaledVector(j, 2), up: rolled(look, lerp(0.02, 0.12, e)), fov }, 0.3);
    }
    case "chase": {
      // From over the shoulder, with the desert behind, round and down until the rocket stands against the sky.
      const e = e3(Math.min(1, u / 0.5));
      const fov = 34;
      const j = shake(6, 3, 0.002 * K);
      const aim = V(0, lerp(-0.2, -0.16, e) * K, 0).addScaledVector(j, 0.6);
      const off = dir(lerp(LIT - 0.7, LIT + 0.12 * u, e), lerp(0.13, -0.16, e)).multiplyScalar(back(lerp(1.95, 1.72, e) * K, fov)).add(j).add(aim);
      return aside({ off, aim, up: rolled(aim.clone().sub(off).normalize(), lerp(0.12, 0.34, e)), fov }, 0.2);
    }
    case "apogee": {
      // Level with the top of the arc, the whole sky behind.
      const e = e3(u);
      const fov = 36;
      const aim = s.canopy ? s.canopy.clone().sub(s.at).multiplyScalar(0.42 * ss(0.4, 0.75, u)) : V();
      const off = dir(lerp(LIT - 0.15, LIT + 0.15, e), -0.05).multiplyScalar(back((lerp(1.75, 2.1, ss(0.3, 0.7, u)) * K + s.rig * 0.85), fov)).add(aim);
      return aside({ off, aim, up: Y.clone(), fov }, 0.2);
    }
    case "main": {
      // Under the rocket's shoulder, looking up as the canopy fills against the sky.
      const e = e3(u);
      const fov = 42;
      const knot = (s.mainKnot ?? s.at).clone().sub(s.at);
      const S = Math.max(K, s.mainSpread / MODEL_CANOPY);
      const aim = knot.clone().addScaledVector(Y, lerp(0.05, 0.6, ss(0.03, 0.4, u)) * S);
      const off = dir(lerp(LIT + 0.35, LIT, e), lerp(-0.42, -0.28, e)).multiplyScalar(back(2.9 * S, fov)).add(aim);
      return aside({ off, aim, up: Y.clone(), fov }, 0.2);
    }
    case "landing": {
      // From low on the lake bed, closing in as it comes down: the ground, the whole train and the canopy.
      const S = Math.max(K, s.mainSpread / MODEL_CANOPY);
      const fov = 28;
      const down = Math.min(1, Math.max(0, s.landing - t) / 1.35);
      const tall = (s.stack + 1.5 * S + 6.4 * down * S) * 1.22;
      const eye = s.touchdown.clone().setY(0).add(dir(lerp(LIT + 0.15, LIT, u)).multiplyScalar(back((s.stack + 1.5 * S) * 1.22, fov)));
      eye.y = 0.3 * S;
      const far = back((s.stack + 1.5 * S) * 1.22, fov);
      const aim = s.touchdown.clone().setY(0.4 * tall);
      return aside(world(eye, aim.add(shake(1, 4, 0.01 * S)), THREE.MathUtils.radToDeg(2 * Math.atan(tall / (2 * far)))), 0.42);
    }
  }
}
