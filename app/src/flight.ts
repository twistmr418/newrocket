import * as THREE from "three";
import type { Flight, FlightBranch, GeoPart } from "./types";
import { BODY_COLOURS, type Stage } from "./stage";

/** One sample of the replay. */
export interface Telemetry {
  time: number;
  altitude: number;
  speed: number;
  mach: number;
  thrust: number;
  distance: number;
  phase: string;
  /** Outside air temperature, K (NaN when the flight has none). */
  air: number;
}

function col(b: FlightBranch, k: keyof FlightBranch["columns"]): number[] {
  return b.columns[k] ?? [];
}

function at(ts: number[], vs: number[], t: number): number {
  if (!vs.length) return 0;
  if (t <= ts[0]) return vs[0];
  const n = ts.length - 1;
  if (t >= ts[n]) return vs[n];
  let lo = 0;
  let hi = n;
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if (ts[mid] <= t) lo = mid;
    else hi = mid;
  }
  const k = (t - ts[lo]) / (ts[hi] - ts[lo] || 1);
  return vs[lo] + (vs[hi] - vs[lo]) * k;
}

/** Event kinds as the simulator names them, with or without underscores. */
const norm = (k: string) => k.replace(/_/g, "").toLowerCase();

const PHASES: [string, string][] = [
  ["launch", "On the pad"],
  ["liftoff", "Lift-off"],
  ["launchrod", "Powered flight"],
  ["burnout", "Coasting"],
  ["apogee", "Apogee"],
  ["recoverydevicedeployment", "Under parachute"],
  ["groundhit", "Landed"],
];

/** Replays a stored or simulated flight with the rocket model. */
export class Replay {
  readonly duration: number;
  private t: number[];
  private pos: THREE.Vector3[];
  private branchPaths: THREE.Vector3[][];
  private branchTimes: number[][];
  /** One canopy per deployment, in the order they open. */
  private canopies: { at: number; group: THREE.Group }[] = [];
  private deployAt: number | null = null;
  private apogeeAt: number;
  private last = new THREE.Quaternion();
  // Columns split once, not every frame.
  private px: number[] = [];
  private py: number[] = [];
  private pz: number[] = [];
  private maxThrust = 1;

  constructor(
    readonly flight: Flight,
    private stage: Stage,
    recovery: GeoPart[],
  ) {
    const main = flight.branches[0];
    this.t = col(main, "time");
    const east = col(main, "east");
    const north = col(main, "north");
    const alt = col(main, "altitude");
    this.pos = this.t.map((_, i) => new THREE.Vector3(east[i] ?? 0, alt[i] ?? 0, -(north[i] ?? 0)));
    this.duration = this.t[this.t.length - 1] ?? 0;
    this.px = this.pos.map((p) => p.x);
    this.py = this.pos.map((p) => p.y);
    this.pz = this.pos.map((p) => p.z);
    this.maxThrust = Math.max(1, ...col(main, "thrust"));
    this.branchPaths = flight.branches.map((b) => {
      const e = col(b, "east");
      const n = col(b, "north");
      const a = col(b, "altitude");
      return col(b, "time").map((_, i) => new THREE.Vector3(e[i] ?? 0, a[i] ?? 0, -(n[i] ?? 0)));
    });
    this.branchTimes = flight.branches.map((b) => col(b, "time"));
    const apo = main.events.find((e) => norm(e.kind) === "apogee");
    this.apogeeAt = apo?.time ?? this.t[alt.indexOf(Math.max(...alt))] ?? this.duration;
    const deploys = main.events.filter((e) => norm(e.kind) === "recoverydevicedeployment");
    this.deployAt = deploys[0]?.time ?? null;
    if (stage.rocket) {
      const L = stage.rocket.length;
      let reach = 0;
      deploys.forEach((d, i) => {
        const chute = recovery.find((p) => p.index === d.part) ?? recovery.find((p) => p.kind === "parachute");
        if (!chute) return;
        const r = chute.canopy_radius ?? 0.3;
        // Later canopies ride higher on the harness, a little to the side.
        reach += Math.max(r * 2.4, L * 0.7);
        const g = this.buildCanopy(r, L, reach, i === 0 ? 0 : r * 0.6, i === deploys.length - 1 ? "#e2622c" : "#e3a83c");
        this.canopies.push({ at: d.time, group: g });
      });
    }
    // Exhaust smoke from lift-off to burn-out.
    const burnout = main.events.find((e) => norm(e.kind) === "burnout")?.time ?? 0;
    const smoke = this.t.findIndex((v) => v > burnout);
    stage.setTrails(this.branchPaths, BODY_COLOURS, smoke < 0 ? 0 : smoke);
    stage.revealTrails(this.branchPaths.map(() => 0));
  }

  private buildCanopy(radius: number, L: number, height: number, side: number, colour: string): THREE.Group {
    const g = new THREE.Group();
    const dome = new THREE.Mesh(
      new THREE.SphereGeometry(radius, 48, 16, 0, Math.PI * 2, 0, Math.PI / 2.4),
      new THREE.MeshPhysicalMaterial({ color: colour, roughness: 0.85, sheen: 1, sheenColor: new THREE.Color("#ffd0b0"), side: THREE.DoubleSide }),
    );
    dome.scale.y = 0.6;
    dome.castShadow = true;
    dome.position.set(side, L + height, 0);
    g.add(dome);
    // Shroud lines from the skirt to the nose.
    const pts: THREE.Vector3[] = [];
    const skirt = radius * Math.sin(Math.PI / 2.4);
    for (let i = 0; i < 12; i++) {
      const a = (i / 12) * Math.PI * 2;
      pts.push(new THREE.Vector3(side + Math.cos(a) * skirt, L + height + radius * 0.6 * Math.cos(Math.PI / 2.4), Math.sin(a) * skirt));
      pts.push(new THREE.Vector3(0, L, 0));
    }
    g.add(new THREE.LineSegments(new THREE.BufferGeometry().setFromPoints(pts), new THREE.LineBasicMaterial({ color: "#f3ede2", transparent: true, opacity: 0.7 })));
    g.visible = false;
    return g;
  }

  /** Put the rocket where it was at time `time` and return the readouts. */
  seek(time: number): Telemetry {
    const s = this.stage;
    const r = s.rocket;
    const main = this.flight.branches[0];
    const t = Math.max(0, Math.min(this.duration, time));
    const x = at(this.t, this.px, t);
    const y = at(this.t, this.py, t);
    const z = at(this.t, this.pz, t);
    s.carrier.position.set(x, y, z);
    // Point along the velocity while climbing; hang under the canopy after.
    const deployed = this.deployAt != null && t >= this.deployAt;
    const dt = 0.05;
    const ahead = new THREE.Vector3(
      at(this.t, this.px, t + dt) - x,
      at(this.t, this.py, t + dt) - y,
      at(this.t, this.pz, t + dt) - z,
    );
    const target = new THREE.Quaternion();
    if (!deployed && t < this.apogeeAt + 1 && ahead.length() > 0.02) {
      target.setFromUnitVectors(new THREE.Vector3(0, 1, 0), ahead.normalize());
    } else if (!deployed && t >= this.apogeeAt) {
      // Arcing over at apogee before the parachute opens.
      const k = Math.min(1, (t - this.apogeeAt) / 2);
      target.setFromAxisAngle(new THREE.Vector3(0, 0, 1), (Math.PI / 2) * k);
    } else if (deployed) {
      // Swinging gently under the canopy.
      const since = t - (this.deployAt ?? t);
      const swing = 0.16 * Math.exp(-since / 6) + 0.05;
      target.setFromEuler(new THREE.Euler(swing * 0.6 * Math.sin(t * 0.9 + 1), 0, swing * Math.sin(t * 1.3)));
    }
    this.last.slerp(target, t === 0 ? 1 : 0.25);
    s.carrier.quaternion.copy(this.last);
    for (const c of this.canopies) {
      if (!r) break;
      if (!c.group.parent) r.group.add(c.group);
      c.group.visible = t >= c.at;
      if (c.group.visible) {
        // Inflates over about a second; scaled about the nose.
        const open = Math.min(1, (t - c.at) / 1.2);
        const k = 0.15 + 0.85 * (1 - Math.pow(1 - open, 3));
        c.group.scale.set(k, k, k);
        c.group.position.y = r.length * (1 - k);
      }
    }
    const thrust = at(this.t, col(main, "thrust"), t);
    r?.setPlume(thrust / this.maxThrust, performance.now() / 1000);
    s.showRail(t < 1.5 || y < 2);
    const counts = this.branchTimes.map((ts) => {
      const i = ts.findIndex((v) => v > t);
      return i === -1 ? ts.length : i;
    });
    // The smoke only reaches the rocket while the motor burns.
    s.revealTrails(counts, new THREE.Vector3(x, y, z));
    let phase = "On the pad";
    for (const [kind, label] of PHASES) {
      const e = main.events.find((ev) => norm(ev.kind) === kind);
      if (e && e.time <= t) phase = label;
    }
    if (this.canopies.length > 1 && phase === "Under parachute") {
      phase = t >= this.canopies[this.canopies.length - 1].at ? "Under main" : "Under drogue";
    }
    return {
      time: t,
      altitude: y,
      speed: at(this.t, col(main, "speed"), t),
      mach: at(this.t, col(main, "mach"), t),
      thrust,
      distance: Math.hypot(x, z),
      phase,
      air: col(main, "air").length ? at(this.t, col(main, "air"), t) : NaN,
    };
  }

  /** Back on the pad, trails hidden. */
  reset() {
    this.stage.carrier.position.set(0, 0, 0);
    this.stage.carrier.quaternion.identity();
    this.last.identity();
    this.stage.rocket?.setPlume(0, 0);
    for (const c of this.canopies) {
      c.group.visible = false;
      c.group.parent?.remove(c.group);
    }
    this.stage.setTrails([], []);
    this.stage.showRail(true);
  }
}
