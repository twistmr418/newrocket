import * as THREE from "three";
import type { Flight, FlightBranch, GeoPart, LaunchSite } from "./types";
import { BODY_COLOURS, type Stage } from "./stage";
import { Flame } from "./gfx/flame";
import { burnFor } from "./gfx/propellant";
import { Canopy, Cord, Rig, type Chute } from "./gfx/recovery";
import { Smoke, Sparks, type Puff } from "./gfx/smoke";
import { Trail, type TrailSource } from "./gfx/trail";
import { Reel } from "./gfx/shots";

/** One sample of the replay. */
export interface Telemetry {
  time: number;
  altitude: number;
  speed: number;
  mach: number;
  thrust: number;
  distance: number;
  phase: string;
  /** How hard it is pushed, m/s², or NaN when the flight has none. */
  acceleration: number;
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

/** Repeatable random numbers, so a flight looks the same every time it is replayed. */
function dice(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Wind (m/s, x east, z south) at a height above the site, as the simulator reads the launch settings. */
export function windProfile(site: LaunchSite | null): (h: number) => THREE.Vector2 {
  const vec = (speed: number, from: number) => new THREE.Vector2(-speed * Math.sin(from), speed * Math.cos(from));
  if (!site) return () => new THREE.Vector2(-2, 0);
  const l = site.wind_levels.map(([h, v, d]) => [h, v, (d * Math.PI) / 180] as const);
  if (!l.length) {
    const w = vec(site.wind_speed, ((site.wind_direction ?? 90) * Math.PI) / 180);
    return () => w;
  }
  return (h) => {
    if (h <= l[0][0]) return vec(l[0][1], l[0][2]);
    const n = l.length;
    if (h >= l[n - 1][0]) return vec(l[n - 1][1], l[n - 1][2]);
    const i = l.findIndex((x) => x[0] > h) - 1;
    return vec(l[i][1], l[i][2]).lerp(vec(l[i + 1][1], l[i + 1][2]), (h - l[i][0]) / (l[i + 1][0] - l[i][0] || 1));
  };
}

const UP = new THREE.Vector3(0, 1, 0);
/** Seconds shown after touchdown, while the parachutes fall in. */
const AFTER = 5;

/**
 * Replays a stored or simulated flight with the rocket model. The path,
 * attitude, thrust and events are the simulator's; smoke, flame and the
 * swing of loose parts are drawn from them. All of it follows from the
 * flight time alone, so any moment can be shown in any order.
 */
export class Replay {
  readonly duration: number;
  /** The flight cut together as a film. */
  readonly reel: Reel;
  /** Height of the last parachute's lines above the ground as the rocket lands, m. */
  private stack = 0;
  private t: number[];
  /** The simulator's path and its slope at each sample, for smooth curves between samples. */
  private path: [number[], number[], number[]];
  private slope: [number[], number[], number[]];
  private axes: THREE.Vector3[] = [];
  private branchPaths: THREE.Vector3[][];
  private branchTimes: number[][];
  readonly landing: number;
  private apogeeAt: number;
  private ignition: number;
  private liftoff: number;
  private burnout: number;
  private maxThrust = 1;
  private windAt: (h: number) => THREE.Vector2;
  private flame: Flame | null = null;
  private smoke: Smoke;
  private trail: Trail | null = null;
  private sparks: Sparks | null = null;
  private rig: Rig | null = null;
  private chutes: Chute[] = [];
  private canopies: Canopy[] = [];
  /** Height of the rocket's back end on the pad, m. */
  private stand = 0;
  private cords: Cord[] = [];
  private groups: THREE.Group[] = [];
  private stowed = new Set<number>();
  private world = new THREE.Group();
  private now = 0;

  constructor(
    readonly flight: Flight,
    private stage: Stage,
    recovery: GeoPart[],
    site: LaunchSite | null = null,
  ) {
    const main = flight.branches[0];
    this.t = col(main, "time");
    const n = this.t.length;
    const alt = col(main, "altitude");
    const fill = (v: number[], s = 1) => this.t.map((_, i) => s * (v[i] ?? 0));
    this.path = [fill(col(main, "east")), fill(alt), fill(col(main, "north"), -1)];
    this.slope = this.path.map((v) => slopes(this.t, v)) as typeof this.slope;
    this.landing = this.t[n - 1] ?? 0;
    this.maxThrust = Math.max(1, ...col(main, "thrust"));
    this.branchPaths = flight.branches.map((b) => {
      const e = col(b, "east");
      const m = col(b, "north");
      const a = col(b, "altitude");
      return col(b, "time").map((_, i) => new THREE.Vector3(e[i] ?? 0, a[i] ?? 0, -(m[i] ?? 0)));
    });
    this.branchTimes = flight.branches.map((b) => col(b, "time"));
    const when = (k: string) => main.events.find((e) => norm(e.kind) === k)?.time;
    this.apogeeAt = when("apogee") ?? this.t[alt.indexOf(Math.max(...alt))] ?? this.landing;
    const thrust = col(main, "thrust");
    this.ignition = when("ignition") ?? this.t[Math.max(0, thrust.findIndex((v) => v > 0) - 1)] ?? 0;
    this.liftoff = when("liftoff") ?? this.ignition;
    const lastPush = thrust.reduce((b, v, i) => (v > this.maxThrust * 0.01 ? i : b), 0);
    this.burnout = main.events.filter((e) => norm(e.kind) === "burnout").pop()?.time ?? this.t[lastPush] ?? 0;
    this.windAt = windProfile(site);
    this.findAxes(main);

    const r = stage.rocket!;
    const L = r.length;
    this.stand = stage.standing;
    // Which joint each parachute comes out of: the front of the tube it is packed in.
    const deploys = main.events.filter((e) => norm(e.kind) === "recoverydevicedeployment");
    const parts = r.geo.parts;
    deploys.forEach((d, i) => {
      const chute = recovery.find((p) => p.index === d.part) ?? recovery[i] ?? recovery[0];
      if (!chute) return;
      let tube: GeoPart | undefined = parts.find((p) => p.index === chute.parent);
      while (tube && tube.shape !== "body" && tube.parent != null) tube = parts.find((p) => p.index === tube!.parent);
      const joint = tube ? L - tube.x : L * 0.6;
      this.chutes.push({
        time: d.time,
        radius: chute.canopy_radius ?? 0.3,
        joint: joint > L * 0.98 ? L - (parts.find((p) => p.kind === "nosecone")?.length ?? L * 0.2) : joint,
        colours: i === deploys.length - 1 ? ["#d5381f", "#f1f1ee"] : ["#d5381f", "#d5381f"],
        streamer: chute.kind === "streamer",
      });
      this.stowed.add(chute.index);
      for (const p of parts) if (p.kind === "shockcord" && p.parent === chute.parent) this.stowed.add(p.index);
    });
    const after = this.chutes.length ? AFTER : 0;
    this.duration = this.landing + after;
    this.reel = new Reel({
      ignition: this.ignition, burnout: this.burnout, apogee: this.apogeeAt, landing: this.landing, length: L,
      deploys: this.chutes.map((c) => c.time).sort((a, b) => a - b), height: (q) => at(this.t, alt, q),
    });

    if (this.chutes.length) {
      const total = parts.reduce((a, p) => a + p.mass, 0) || 1;
      this.rig = new Rig({
        length: L,
        radius: r.radius,
        massBetween: (y0, y1) => {
          let m = 0;
          for (const p of parts) {
            const y = L - (p.x + p.length / 2);
            if (y >= y0 && y < y1) m += p.mass;
          }
          // Spent motor cases, roughly the mass of a tube that size.
          if (y0 <= 0) for (const q of r.geo.motors) m += q.radius * q.radius * q.length * q.count * 1500;
          return m || total * ((y1 - y0) / L);
        },
        position: (t, out) => this.position(t, out),
        density: (h) => 1.225 * Math.exp(-(h + (site?.altitude ?? 0)) / 9000),
        wind: this.windAt,
        attitude: (t) => this.attitude(t),
        stand: this.stand,
        chutes: this.chutes,
        landing: this.landing,
        after,
      });
      for (const c of this.chutes) {
        const k = new Canopy(c, stage.details);
        this.canopies.push(k);
        this.world.add(k.group);
      }
      for (const _ of this.rig.planes) {
        const c = new Cord(THREE.MathUtils.clamp(r.radius * 0.1, 0.002, 0.006), stage.details);
        this.cords.push(c);
        this.world.add(c.mesh);
      }
    }
    stage.scene.add(this.world);
    if (this.rig) {
      const [top, knot] = [new THREE.Vector3(), new THREE.Vector3()];
      this.rig.top(this.chutes.reduce((a, c, i) => (c.time > this.chutes[a].time ? i : a), 0), this.landing, top, knot);
      this.stack = Math.max(L, knot.y);
    }

    const burn = burnFor(r.geo.motors[0]?.name ?? "");
    const gfx = stage.gfx;
    if (r.nozzles.length && this.burnout > this.ignition) {
      this.flame = new Flame(r.nozzles, this.maxThrust, burn, stage.fxUniforms, gfx.plumeSteps);
      stage.fx.add(this.flame.group);
      stage.haze.add(this.flame.haze);
      stage.scene.add(this.flame.light);
    }
    if (this.flame && gfx.trailSteps) {
      const thrustAt = col(main, "thrust");
      const source: TrailSource = {
        exit: (t) => new THREE.Vector3(0, this.stand + r.nozzleY, 0).applyQuaternion(this.attitude(t)).add(this.position(t, new THREE.Vector3())),
        speed: (t) => this.velocity(t).length(),
        share: (t) => at(this.t, thrustAt, t) / this.maxThrust,
        wind: this.windAt, ignition: this.ignition, burnout: this.burnout, thrust: this.maxThrust, smoke: burn.smoke, amount: burn.amount,
      };
      if (Trail.fits(source)) {
        this.trail = new Trail(stage.renderer, source, stage.air, stage.fxUniforms);
        stage.fx.add(this.trail.mesh);
      }
    }
    const [puffs, sparks] = this.plan(burn);
    this.smoke = new Smoke(stage.renderer, puffs, stage.air, stage.fxUniforms, this.windAt, gfx.tier === "low" ? 96 : gfx.tier === "medium" ? 128 : 256);
    stage.fx.add(this.smoke.mesh);
    if (sparks.length) {
      this.sparks = new Sparks(sparks, stage.fxUniforms);
      stage.fx.add(this.sparks.mesh);
    }
    stage.setTrails(this.branchPaths, BODY_COLOURS);
    stage.revealTrails(this.branchPaths.map(() => 0));
    stage.leanRail(this.attitude(0));
  }

  // ---------- the simulator's path ----------

  private position(t: number, out: THREE.Vector3): THREE.Vector3 {
    const ts = this.t;
    if (t <= ts[0]) return out.set(this.path[0][0], this.path[1][0], this.path[2][0]);
    const n = ts.length - 1;
    if (t >= ts[n]) return out.set(this.path[0][n], this.path[1][n], this.path[2][n]);
    const i = find(ts, t);
    const h = ts[i + 1] - ts[i] || 1;
    const k = (t - ts[i]) / h;
    const f = (a: 0 | 1 | 2) => {
      const [p, m] = [this.path[a], this.slope[a]];
      const [k2, k3] = [k * k, k * k * k];
      return (2 * k3 - 3 * k2 + 1) * p[i] + (k3 - 2 * k2 + k) * h * m[i] + (3 * k2 - 2 * k3) * p[i + 1] + (k3 - k2) * h * m[i + 1];
    };
    return out.set(f(0), f(1), f(2));
  }

  private velocity(t: number): THREE.Vector3 {
    const e = 0.02;
    return this.position(t + e, new THREE.Vector3()).sub(this.position(t - e, new THREE.Vector3())).divideScalar(2 * e);
  }

  /** Which way the nose points at each sample: the simulator's attitude, or along the path when a flight log has none. */
  private findAxes(main: FlightBranch) {
    const [z, a] = [col(main, "zenith"), col(main, "azimuth")];
    const first = main.events.find((e) => norm(e.kind) === "recoverydevicedeployment")?.time ?? Infinity;
    let last = UP.clone();
    this.axes = this.t.map((t, i) => {
      if (z.length && Number.isFinite(z[i]) && Number.isFinite(a[i])) {
        last = new THREE.Vector3(Math.cos(z[i]) * Math.sin(a[i]), Math.sin(z[i]), -Math.cos(z[i]) * Math.cos(a[i]));
      } else if (t < first) {
        const v = new THREE.Vector3(this.slope[0][i], this.slope[1][i], this.slope[2][i]);
        if (v.length() > 6) last = v.normalize();
      }
      return last;
    });
  }

  private attitude(t: number): THREE.Quaternion {
    const ts = this.t;
    const i = Math.min(find(ts, t), ts.length - 2);
    if (i < 0) return new THREE.Quaternion();
    const k = THREE.MathUtils.clamp((t - ts[i]) / (ts[i + 1] - ts[i] || 1), 0, 1);
    return new THREE.Quaternion().setFromUnitVectors(UP, this.axes[i].clone().lerp(this.axes[i + 1], k).normalize());
  }

  // ---------- smoke, dust and sparks ----------

  private plan(burn: ReturnType<typeof burnFor>): [Puff[], ConstructorParameters<typeof Sparks>[0]] {
    const g = this.stage.gfx;
    const r = this.stage.rocket!;
    const rnd = dice(7);
    const thrust = col(this.flight.branches[0], "thrust");
    const F = (t: number) => at(this.t, thrust, t);
    const V = () => new THREE.Vector3();
    const size = Math.sqrt(this.maxThrust / 1000);
    const re = Math.max(...r.nozzles.map((n) => n[3]), r.radius * 0.3);
    const exit = (t: number) => {
      const q = this.attitude(t);
      const a = UP.clone().applyQuaternion(q);
      return { a, p: new THREE.Vector3(0, this.stand + r.nozzleY, 0).applyQuaternion(q).add(this.position(t, V())) };
    };
    const puffs: Puff[] = [];
    const sparks: ConstructorParameters<typeof Sparks>[0] = [];
    const round = () => new THREE.Vector3(rnd() - 0.5, rnd() - 0.5, rnd() - 0.5);
    if (this.flame) {
      // The trail: spaced evenly along the path, closer where the rocket is slow.
      const span = this.burnout - this.ignition;
      const fine = 600;
      const run = [0];
      for (let i = 1; i <= fine; i++) {
        const t = this.ignition + (span * i) / fine;
        run.push(run[i - 1] + (Math.max(9, this.velocity(t).length()) * span) / fine);
      }
      const n = this.trail ? 0 : Math.min(Math.round(g.smoke * 0.74), Math.round(run[fine] / 0.16));
      const step = run[fine] / Math.max(1, n);
      let k = 0;
      for (let i = 0; i < n; i++) {
        const s = (i + rnd()) * step;
        while (k < fine - 1 && run[k + 1] < s) k++;
        const t = this.ignition + (span * (k + (s - run[k]) / (run[k + 1] - run[k] || 1))) / fine;
        const f = F(t);
        if (f < this.maxThrust * 0.012) continue;
        const { a, p } = exit(t);
        const v = this.velocity(t).length();
        const back = Math.min((3.2 * size) / (1 + v / 45), Math.max(0.05, p.y * 1.02)) * (0.55 + 0.6 * rnd());
        // Smoke given off in one second, spread over the distance covered in it.
        const dt = step / Math.max(9, v);
        puffs.push({
          p: p.addScaledVector(a, -this.flame.full * 0.55 * Math.sqrt(f / this.maxThrust) * Math.min(1, p.y / this.flame.full)), t,
          push: a.multiplyScalar(-back).addScaledVector(round(), 0.10 * back), tau: 0.10 + 0.12 * rnd(),
          r0: (re * 2.2 + 0.05 * size) * (0.85 + 0.4 * rnd()), grow: (0.34 + 0.55 * rnd() ** 1.5) * Math.sqrt(size), mass: burn.amount * (f / 1000) * dt * 150, life: 26 + 16 * rnd(),
          colour: burn.smoke, rise: 0.25, streak: Math.max(step, 0.34 * size) * (0.8 + 0.8 * rnd()),
        });
      }
      // What the pad throws back: smoke rolling out over the ground, and dust off the lake bed.
      const m = this.trail ? 0 : g.dust;
      for (let i = 0; i < m; i++) {
        const t = this.ignition + Math.min(span, 1.6) * rnd() ** 1.7;
        const { p } = exit(t);
        const near = (F(t) / this.maxThrust) * Math.exp(-Math.max(0, p.y - 0.2) / (3.2 * size));
        if (rnd() > near * 1.25) continue;
        const dust = rnd() < 0.42;
        // The deflector splits the jet to two sides; some still goes everywhere.
        const side = rnd() < 0.6 ? (rnd() < 0.5 ? 0 : Math.PI) + (rnd() - 0.5) * 1.3 : rnd() * Math.PI * 2;
        const reach = size * (dust ? 2.2 + 4.2 * rnd() : 1.0 + 3.0 * rnd());
        puffs.push({
          p: new THREE.Vector3(p.x + Math.cos(side) * 0.08, 0.05, p.z + Math.sin(side) * 0.08), t,
          push: new THREE.Vector3(Math.cos(side) * reach, size * (dust ? 0.12 : 0.25 + 0.55 * rnd()), Math.sin(side) * reach), tau: 0.42 + 0.3 * rnd(),
          r0: 0.07, grow: size * (dust ? 0.85 : 0.72) * (0.7 + 0.6 * rnd()), mass: (dust ? 0.5 : 0.8 * burn.amount + 0.1) * size * size * (260 / m), life: 12 + 16 * rnd(),
          colour: dust ? [0.60, 0.51, 0.39] : burn.smoke, rise: dust ? 0.08 : 0.42, streak: 0,
        });
      }
      // The delay grain smokes thinly on the way up.
      const stop = Math.min(this.chutes[0]?.time ?? this.apogeeAt, this.apogeeAt);
      const c = Math.round(g.smoke * 0.16);
      const steps = 400;
      const way = [0];
      const when = (i: number) => this.burnout + ((stop - this.burnout) * i) / steps;
      for (let i = 1; i <= steps; i++) way.push(way[i - 1] + Math.max(6, this.velocity(when(i)).length()) * (when(i) - when(i - 1)));
      const gap = way[steps] / c;
      for (let i = 0, j = 0; i < c && stop > this.burnout; i++) {
        const s = (i + rnd()) * gap;
        while (j < steps - 1 && way[j + 1] < s) j++;
        const t = when(j + (s - way[j]) / (way[j + 1] - way[j] || 1));
        const { a, p } = exit(t);
        const v = Math.max(6, this.velocity(t).length());
        const len = gap * (1.2 + 0.5 * rnd());
        // Given off over its whole length, so it is there only once the rocket has passed the far end.
        puffs.push({ p, t: t + len / v, push: a.multiplyScalar(-0.3).addScaledVector(round(), 0.12), tau: 0.2, r0: re * 2, grow: 0.22, mass: 0.0024 * gap, life: 8 + 4 * rnd(), colour: [0.84, 0.84, 0.86], rise: 0, streak: len });
      }
      // Igniter spit, and titanium in the propellant.
      const spit = 70;
      const many = Math.round(burn.sparks * g.smoke * 0.5);
      for (let i = 0; i < spit + many; i++) {
        const first = i < spit;
        const t = first ? this.ignition + 0.12 * rnd() : this.ignition + span * rnd();
        const { a, p } = exit(t);
        const v = a.multiplyScalar(-(first ? 14 : 46) * (0.4 + rnd())).addScaledVector(round(), first ? 16 : 13);
        if (!first) v.add(this.velocity(t).multiplyScalar(0.35));
        sparks.push({ p, v, t, life: (first ? 0.35 : 0.5) * (0.4 + rnd()), size: 0.006 + 0.008 * rnd() });
      }
    }
    // Ejection charges.
    for (const c of this.chutes) {
      const q = this.attitude(c.time);
      const a = UP.clone().applyQuaternion(q);
      const p = new THREE.Vector3(0, this.stand + c.joint, 0);
      const same = c.time === this.chutes[0].time;
      if (same) p.applyQuaternion(q).add(this.position(c.time, V()));
      else this.jointAt(c, p);
      const v = this.velocity(c.time);
      for (let i = 0; i < 60; i++) {
        const d = round().normalize().multiplyScalar(0.7 * rnd());
        puffs.push({ p: p.clone(), t: c.time + 0.05 * rnd(), push: d.multiplyScalar(Math.cbrt(r.radius / 0.03)).addScaledVector(a, (rnd() - 0.5) * 1.4).addScaledVector(v, 0.12), tau: 0.12, r0: r.radius * 1.2, grow: 0.40 + 0.2 * rnd(), mass: 0.0006 * (r.radius / 0.03), life: 0.7 + 0.6 * rnd(), colour: [0.70, 0.70, 0.71], rise: 0.1, streak: 0 });
      }
    }
    // Dust where it comes down.
    if (this.landing > this.liftoff + 3) {
      const p = this.position(this.landing, V()).setY(0.05);
      for (let i = 0; i < 40; i++) {
        const s = rnd() * Math.PI * 2;
        const reach = 0.3 + rnd() * 0.8;
        puffs.push({ p: p.clone(), t: this.landing + 0.08 * rnd(), push: new THREE.Vector3(Math.cos(s) * reach, 0.1 + 0.25 * rnd(), Math.sin(s) * reach), tau: 0.3, r0: 0.05, grow: 0.4, mass: 0.012, life: 5, colour: [0.58, 0.53, 0.45], rise: 0.05, streak: 0 });
      }
    }
    return [puffs.slice(0, 8192), sparks];
  }

  /** Where a joint on the hanging rig is when its charge fires. */
  private jointAt(c: Chute, out: THREE.Vector3) {
    const rig = this.rig!;
    const k = rig.sections.findIndex((s) => Math.abs(s.y0 - c.joint) < 1e-6);
    const q = new THREE.Quaternion();
    rig.section(Math.max(0, k), c.time, out, q);
    const s = rig.sections[Math.max(0, k)];
    out.add(new THREE.Vector3(0, -(s.y1 - s.y0) / 2, 0).applyQuaternion(q));
  }

  // ---------- one moment ----------

  /** Put the rocket where it was at time `time` and return the readouts. */
  seek(time: number): Telemetry {
    const s = this.stage;
    const r = s.rocket!;
    const main = this.flight.branches[0];
    const shown = Math.max(0, Math.min(this.duration, time));
    const t = Math.min(this.landing, shown);
    this.now = shown;
    const p = this.position(t, new THREE.Vector3());
    const L = r.length;
    const q = this.attitude(t);
    if (!this.rig && t > this.apogeeAt) {
      // With nothing to slow it, the rocket comes down whole: its lowest point meets the ground at the landing.
      const up = new THREE.Vector3(0, 1, 0).applyQuaternion(q).y;
      p.y -= Math.min(this.stand * up, (this.stand + L) * up) * THREE.MathUtils.smoothstep(t, this.apogeeAt, this.landing);
    }
    s.carrier.position.copy(p);
    const loose = this.rig != null && shown >= this.rig.start;
    const cg = new THREE.Vector3(0, this.stand + L / 2, 0).applyQuaternion(q).add(p);
    const pod = { at: cg.clone(), q: q.clone() };
    let canopy: THREE.Vector3 | null = null;
    let tied: THREE.Vector3 | null = null;
    let spread = 0;
    let mainKnot: THREE.Vector3 | null = null;
    const mainAt = this.chutes.reduce((b, c, i) => (c.time >= (this.chutes[b]?.time ?? -1) ? i : b), 0);
    let rise = 0;
    if (loose) {
      if (!this.groups.length) this.groups = r.splitAt(this.rig!.planes);
      s.carrier.quaternion.identity();
      s.carrier.updateMatrixWorld(true);
      const back = new THREE.Matrix4().copy(r.group.matrixWorld).invert();
      const [c, a] = [new THREE.Vector3(), new THREE.Quaternion()];
      let m = 0;
      cg.set(0, 0, 0);
      this.rig!.sections.forEach((sec, k) => {
        this.rig!.section(k, shown, c, a);
        const w = new THREE.Matrix4().compose(c, a, new THREE.Vector3(1, 1, 1)).multiply(new THREE.Matrix4().makeTranslation(0, -(sec.y0 + sec.y1) / 2, 0));
        const g = this.groups[k];
        if (g) {
          g.matrix.multiplyMatrices(back, w);
          g.updateMatrixWorld(true);
        } else if (k === 0) r.group.matrix.copy(w);
        if (k === 0) {
          pod.at.set(0, L / 2, 0).applyMatrix4(w);
          pod.q.copy(a);
          q.copy(a);
        }
        const len = sec.y1 - sec.y0;
        cg.addScaledVector(c, len);
        m += len;
      });
      cg.divideScalar(m || 1);
      this.stow(shown);
      this.rig!.planes.forEach((_, j) => {
        const cord = this.cords[j];
        cord.mesh.visible = shown >= this.rig!.parted(j);
        if (!cord.mesh.visible) return;
        this.rig!.cord(j, shown, cord.points);
        this.cordsAt.copy(cg);
      });
      const [top, knot] = [new THREE.Vector3(), new THREE.Vector3()];
      let best = 0;
      this.rig!.top(mainAt, shown, top, knot);
      mainKnot = knot.clone();
      this.canopies.forEach((k, i) => {
        const f = shown >= this.chutes[i].time ? this.rig!.top(i, shown, top, knot) : 0;
        k.update(shown, f, top, knot, s.sky.sunLight);
        const area = f * this.chutes[i].radius;
        if (f > 0 && area > best) {
          best = area;
          canopy = top.clone();
          tied = knot.clone();
          spread = this.chutes[i].radius;
          rise = top.distanceTo(cg) + this.chutes[i].radius * 0.8;
        }
      });
    } else {
      if (this.groups.length) {
        r.rejoin();
        this.groups = [];
      }
      for (const k of this.canopies) k.group.visible = false;
      for (const c of this.cords) c.mesh.visible = false;
      s.carrier.quaternion.copy(q);
      s.carrier.updateMatrixWorld(true);
    }

    const thrust = at(this.t, col(main, "thrust"), t);
    const share = t < this.landing ? thrust / this.maxThrust : 0;
    this.flame?.update(share, t, r.group.matrixWorld, s.camera);
    if (this.flame) {
      this.smoke.uniforms.uFlame.value.copy(this.flame.light.position);
      (this.smoke.uniforms.uFlameCol.value as THREE.Color).copy(this.flame.glow).multiplyScalar(share > 0.004 ? 9 * share : 0);
    }

    const v = this.velocity(t);
    // Smoke appears where the flame ends, however fast that point is moving away.
    this.smoke.uniforms.uFresh.value = Math.min(0.03, (0.7 * (this.flame?.full ?? 0.3)) / Math.max(1, v.length()));
    s.subject = {
      at: cg, q, velocity: v, time: shown, length: L, radius: r.radius, liftoff: this.liftoff, burnout: this.burnout, apogee: this.apogeeAt, landing: this.landing,
      deploys: this.chutes.map((c) => c.time), rig: rise, canopy, knot: tied, spread, mainKnot, mainSpread: this.chutes[mainAt]?.radius ?? 0, stack: this.stack, touchdown: this.position(this.landing, new THREE.Vector3()), thrust: share, pod,
    };
    const counts = this.branchTimes.map((ts) => {
      const i = ts.findIndex((x) => x > t);
      return i === -1 ? ts.length : i;
    });
    s.revealTrails(counts, p);
    let phase = "On the pad";
    for (const [kind, label] of PHASES) {
      const e = main.events.find((ev) => norm(ev.kind) === kind);
      if (e && e.time <= t) phase = label;
    }
    if (this.chutes.length > 1 && phase === "Under parachute") {
      phase = t >= this.chutes[this.chutes.length - 1].time ? "Under main" : "Under drogue";
    }
    const air = col(main, "air");
    const push = col(main, "acceleration");
    return {
      time: t,
      altitude: p.y,
      speed: at(this.t, col(main, "speed"), t),
      mach: at(this.t, col(main, "mach"), t),
      thrust,
      distance: Math.hypot(p.x, p.z),
      phase,
      acceleration: push.length ? at(this.t, push, t) : NaN,
      air: air.length ? at(this.t, air, t) : NaN,
    };
  }

  private stowKey = -1;
  /** Hide each packed parachute once it is out. */
  private stow(t: number) {
    const n = this.chutes.filter((c) => t >= c.time).length;
    if (n === this.stowKey) return;
    this.stowKey = n;
    this.stage.rocket!.stow(n ? new Set(this.stowed) : null);
  }

  /** The middle of the falling train, which the cords are drawn about. */
  private cordsAt = new THREE.Vector3();
  /** Everything that turns to the camera; called once the camera is placed. */
  face() {
    const s = this.stage;
    const h = s.renderer.domElement.height;
    this.smoke.update(this.now, s.camera, h);
    if (this.trail) {
      const exit = new THREE.Vector3(0, s.rocket!.nozzleY, 0).applyMatrix4(s.rocket!.group.matrixWorld);
      this.trail.uniforms.uFlame.value.copy(this.smoke.uniforms.uFlame.value);
      (this.trail.uniforms.uFlameCol.value as THREE.Color).copy(this.smoke.uniforms.uFlameCol.value as THREE.Color);
      this.trail.update(this.now, exit, s.camera, h * s.gfx.fxScale, s.gfx.trailSteps, s.gfx.trailLights);
    }
    this.sparks?.update(this.now, s.camera, h * s.gfx.fxScale);
    // Their width on the picture depends on where the camera stands, so after a cut they are drawn for the new place.
    for (const c of this.cords) if (c.mesh.visible) c.update(this.cordsAt, s.camera);
  }

  /** Back on the pad, trails hidden. */
  reset() {
    const s = this.stage;
    s.rocket?.rejoin();
    this.groups = [];
    s.carrier.position.set(0, 0, 0);
    s.carrier.quaternion.identity();
    s.scene.remove(this.world);
    for (const c of this.canopies) c.dispose();
    for (const c of this.cords) c.dispose();
    if (this.flame) {
      s.fx.remove(this.flame.group);
      s.haze.remove(this.flame.haze);
      s.scene.remove(this.flame.light);
      this.flame.dispose();
    }
    if (this.trail) {
      s.fx.remove(this.trail.mesh);
      this.trail.dispose();
    }
    s.fx.remove(this.smoke.mesh);
    this.smoke.dispose();
    if (this.sparks) {
      s.fx.remove(this.sparks.mesh);
      this.sparks.dispose();
    }
    s.setTrails([], []);
    s.leanRail(new THREE.Quaternion());
    s.showRail(true);
  }
}

/** Index of the sample just before `t`. */
function find(ts: number[], t: number): number {
  let lo = 0;
  let hi = ts.length - 1;
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if (ts[mid] <= t) lo = mid;
    else hi = mid;
  }
  return lo;
}

/** Slope at each sample from its neighbours, for uneven steps. */
function slopes(t: number[], v: number[]): number[] {
  const n = t.length;
  return v.map((_, i) => {
    if (n < 2) return 0;
    if (i === 0) return (v[1] - v[0]) / (t[1] - t[0] || 1);
    if (i === n - 1) return (v[n - 1] - v[n - 2]) / (t[n - 1] - t[n - 2] || 1);
    const [a, b] = [t[i] - t[i - 1] || 1e-9, t[i + 1] - t[i] || 1e-9];
    return (((v[i] - v[i - 1]) / a) * b + ((v[i + 1] - v[i]) / b) * a) / (a + b);
  });
}
