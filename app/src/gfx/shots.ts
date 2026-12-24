import * as THREE from "three";
import type { Pose, Subject } from "./cameras";

/**
 * The flight as a short film: each stage has its own camera and its own speed,
 * slow where things happen fast. Distances follow the size of the rocket and
 * its parachutes, times follow the flight, and bearings are taken from the
 * sun, so the light falls the same way on every design.
 */

export type ShotName = "stand" | "wide" | "liftoff" | "onboard" | "chase" | "apogee" | "main" | "landing";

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
      { name: "onboard", camera: "Onboard", from: clear + 0.015 * burn, to: clear + 0.46 * (f.burnout - clear), seconds: 3.8 },
      { name: "chase", camera: "Chase", from: t0 + 0.663 * burn, to: t0 + 1.028 * burn, seconds: 8.4 },
      { name: "apogee", camera: "Chase", from: top - 0.9, to: top + 1.3, seconds: 4.4 },
    ];
    if (last != null && last > top + 4) plan.push({ name: "main", camera: "Chase", from: last - 0.02, to: last + 1.65, seconds: 5 });
    plan.push({ name: "landing", camera: "Landing", from: f.landing - 2.29, to: f.landing - 0.02, seconds: 5.2 });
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
  switch (f.shot.name) {
    case "stand": {
      // Close by the airframe, rising from the fins to the nose.
      const e = 0.35 * u + 0.65 * e3(u);
      const eye = dir(lerp(1.45, 0.55, e)).multiplyScalar(Math.max(lerp(0.72, 0.52, e) * K, s.radius * 9));
      eye.y = nozzle.y + lerp(0.01, 1.5, e) * K;
      return world(eye, V(0, nozzle.y + lerp(0.5, 1.28, e) * K, 0), lerp(56, 50, e));
    }
    case "wide": {
      const eye = dir(lerp(2.42, 2.16, e3(u))).multiplyScalar(lerp(5, 3.9, u) * K);
      eye.y = lerp(0.16, 0.3, u) * K;
      return world(eye, V(0, nozzle.y + lerp(1.03, 1.23, u) * K, 0), 50);
    }
    case "liftoff": {
      const eye = dir(lerp(1.45, 1.08, e3(u))).multiplyScalar(lerp(1.75, 3.1, e3(u)) * K);
      eye.y = lerp(0.34, 0.62, u) * K;
      const j = shake(30, 1, 0.004 * K * ss(0.05, 0.2, u) * (1 - 0.5 * u));
      const y = Math.min(nozzle.y + 0.55 * K, (1 + 5.2 * ss(0.18, 1, u) ** 1.2) * K);
      return world(eye.add(j), V(0, y, 0).addScaledVector(j, 1.5), lerp(56, 66, e3(u)));
    }
    case "onboard": {
      // On the airframe above the fins, looking back at the ground falling away.
      const b = dir(0);
      b.addScaledVector(axis, -b.dot(axis)).normalize();
      const out = b.clone().multiplyScalar(Math.cos(1)).addScaledVector(axis.clone().cross(b), side * Math.sin(1));
      const j = shake(22, 6, 0.0011 * K);
      const eye = nozzle.clone().addScaledVector(axis, L * lerp(0.609, 0.657, u)).addScaledVector(out, s.radius * 2.4 + 0.066 * K).add(j);
      const look = axis.clone().multiplyScalar(-Math.cos(0.66)).addScaledVector(out, Math.sin(0.66));
      const over = out.clone().addScaledVector(look, -out.dot(look)).normalize();
      const lean = lerp(0.16, 0.34, e3(u));
      const up = over.clone().multiplyScalar(Math.sin(lean)).addScaledVector(over.clone().cross(look), Math.cos(lean));
      return { off: eye.clone().sub(s.at), aim: eye.clone().addScaledVector(look, 2).addScaledVector(j, 7).sub(s.at), up, fov: 86 };
    }
    case "chase": {
      // From under the flame, round and up until it looks down past the nose at the trail and the ground.
      const e = 0.25 * u + 0.75 * e3(Math.min(1, u * 1.08));
      const e1 = e3(Math.min(1, u / 0.4));
      const e2 = e3(Math.max(0, (u - 0.15) / 0.85));
      const j = shake(6, 3, 0.003 * K);
      const off = dir(lerp(2.35, 1.05, e1) - 0.65 * e2, lerp(-0.48, 0.8, e1) + 0.44 * e2).multiplyScalar((lerp(1.92, 1.3, e1) - 0.17 * e2) * K).add(j);
      const aim = V(0, lerp(-0.17, 0.075, e3(Math.min(1, u / 0.5))) * K, 0).addScaledVector(j, 0.6);
      return { off, aim, up: rolled(aim.clone().sub(off).normalize(), lerp(0.06, 0.34, e3(Math.min(1, u / 0.6)))), fov: lerp(57, 60, e) };
    }
    case "apogee": {
      const e = e3(u);
      const aim = s.canopy ? s.canopy.clone().sub(s.at).multiplyScalar(0.3 * ss(0.4, 0.75, u)) : V();
      aim.y += 0.12 * u * K;
      const off = dir(lerp(0.25, 1.15, e), lerp(0.1, 0.42, e)).multiplyScalar(lerp(2, 2.65, ss(0.3, 0.7, u)) * K + s.rig * 0.22).add(aim);
      return { off, aim, up: Y.clone(), fov: 60 };
    }
    case "main": {
      // Under the rocket's shoulder, looking up as the canopy fills against the sky.
      const e = e3(u);
      const knot = (s.mainKnot ?? s.at).clone().sub(s.at);
      const S = Math.max(K, s.mainSpread / MODEL_CANOPY);
      const off = dir(lerp(2.95, 2.05, e)).multiplyScalar(1.12 * S).add(knot);
      off.y += lerp(-1.55, -1.02, e) * S;
      const aim = knot.clone().addScaledVector(Y, lerp(0.05, 0.62, ss(0.03, 0.4, u)) * S);
      return { off, aim, up: rolled(aim.clone().sub(off).normalize(), lerp(0.1, -0.1, e)), fov: 76 };
    }
    case "landing": {
      // Far enough back to hold the ground, the whole train and the canopy.
      const S = Math.max(K, s.mainSpread / MODEL_CANOPY);
      const top = s.mainKnot ?? s.at;
      const train = Math.max(3 * S, top.y - (s.pod.at.y - (L / 2) * Math.abs(axis.y)));
      const eye = s.touchdown.clone().setY(0).add(dir(lerp(2.75, 2.5, u)).multiplyScalar(Math.max(7.4 * S, 1.45 * (train + 2.3 * S))));
      eye.y = lerp(0.3, 0.75, u) * S;
      // To the right of the middle, clear of the flight's results at the foot.
      const aim = top.clone().addScaledVector(Y, -lerp(0.4, 0.3, u) * train);
      const right = aim.clone().sub(eye).cross(Y).normalize();
      const aside = (s.aspect ?? 1.78) > 1.2 ? 0.27 * eye.distanceTo(aim) * e3(Math.min(1, u * 1.6)) : 0;
      return world(eye, aim.addScaledVector(right, -aside).add(shake(1, 4, 0.015 * S)), lerp(46, 43, e3(u)));
    }
  }
}
