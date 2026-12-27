// What a flight script can use. Two styles work side by side:
//
//   function step(rocket) { ... }       RocketCooker's own, in plain units
//   function postStep(status) { ... }   OpenRocket's scripting extension
//
// Everything here is ordinary JavaScript over the flight state that Rust
// passes in; commands collect in `out` and go back after each call.
var __rocketcooker = (function () {
  "use strict";
  const DEG = 180 / Math.PI;
  let now = null;
  let parts = [];
  let stages = [];
  let cants = {};
  let out = fresh();

  function fresh() {
    return { cant: [], deploy: [], ignite: [], separate: [], notes: [], stop: false };
  }
  function number(v, what) {
    if (typeof v !== "number" || !isFinite(v)) throw new Error(what + " needs a number, not " + v);
    return v;
  }
  function find(name, ok, what) {
    const hits = parts.filter((p) => p.name === String(name) && ok(p));
    if (!hits.length) {
      const have = parts.filter(ok).map((p) => "'" + p.name + "'");
      throw new Error("there is no " + what + " named '" + name + "'" + (have.length ? " (there is " + have.join(", ") + ")" : ""));
    }
    return hits;
  }
  const isFin = (p) => p.cant !== null;
  function setCant(p, radians) {
    cants[p.index] = radians;
    out.cant.push([p.index, radians]);
  }
  function note() {
    if (out.notes.length < 20) out.notes.push(Array.from(arguments).map(String).join(" ").slice(0, 200));
  }

  // ---- RocketCooker's own ----
  const rocket = {
    get time() { return now.time; },
    get altitude() { return now.position[2]; },
    get speed() { return now.airspeed; },
    get climbRate() { return now.velocity[2]; },
    get mach() { return now.mach; },
    get angleOfAttack() { return now.aoa * DEG; },
    get tilt() { return now.tilt * DEG; },
    get rollRate() { return now.rollRate * DEG; },
    get thrust() { return now.thrust; },
    get drag() { return now.drag; },
    get mass() { return now.mass; },
    get motorBurning() { return now.motorBurning; },
    get offRail() { return now.rodCleared; },
    get pastApogee() { return now.apogee; },
    deploy(name) { find(name, (p) => p.deploys, "parachute or streamer").forEach((p) => out.deploy.push(p.index)); },
    ignite(name) { find(name, (p) => p.mount, "motor mount").forEach((p) => out.ignite.push(p.index)); },
    separate(name) {
      const i = stages.indexOf(String(name));
      if (i < 1) throw new Error("there is no stage to drop named '" + name + "'");
      out.separate.push(i);
    },
    setCant(name, degrees) {
      const a = number(degrees, "setCant") / DEG;
      find(name, isFin, "fin set").forEach((p) => setCant(p, a));
    },
    setDrag(factor) {
      if (number(factor, "setDrag") < 0) throw new Error("setDrag needs 0 or more");
      out.drag = factor;
    },
    setThrust(factor) {
      if (number(factor, "setThrust") < 0) throw new Error("setThrust needs 0 or more");
      out.thrust = factor;
    },
    stop() { out.stop = true; },
  };

  // ---- OpenRocket's ----
  class Coordinate {
    constructor(x, y, z) {
      this.x = number(x === undefined ? 0 : x, "Coordinate");
      this.y = number(y === undefined ? 0 : y, "Coordinate");
      this.z = number(z === undefined ? 0 : z, "Coordinate");
    }
    getX() { return this.x; }
    getY() { return this.y; }
    getZ() { return this.z; }
    length() { return Math.hypot(this.x, this.y, this.z); }
    add(c) { return new Coordinate(this.x + c.x, this.y + c.y, this.z + c.z); }
    sub(c) { return new Coordinate(this.x - c.x, this.y - c.y, this.z - c.z); }
    multiply(k) { return new Coordinate(this.x * k, this.y * k, this.z * k); }
  }
  const at = (v) => new Coordinate(v[0], v[1], v[2]);
  const component = (p) => ({
    getName: () => p.name,
    getCantAngle: () => {
      if (!isFin(p)) throw new Error("'" + p.name + "' is not a fin set");
      return p.index in cants ? cants[p.index] : p.cant;
    },
    setCantAngle: (a) => {
      if (!isFin(p)) throw new Error("'" + p.name + "' is not a fin set");
      setCant(p, number(a, "setCantAngle"));
    },
    toString: () => p.name,
  });
  function list() {
    const all = parts.map(component);
    return {
      iterator() {
        let i = 0;
        return { hasNext: () => i < all.length, next: () => all[i++] };
      },
      size: () => all.length,
      get: (i) => all[i],
      forEach: (f) => all.forEach((c) => f(c)),
      [Symbol.iterator]: () => all[Symbol.iterator](),
    };
  }
  const configuration = { getAllComponents: list, getActiveComponents: list, getRocket: () => ({ getAllChildren: list }) };
  const status = {
    getSimulationTime: () => now.time,
    getPreviousTimeStep: () => now.step,
    getRocketPosition: () => at(now.position),
    getRocketVelocity: () => at(now.velocity),
    getRocketRotationVelocity: () => at(now.rotation),
    setRocketPosition(c) { out.position = [c.x, c.y, c.z]; now.position = out.position; },
    setRocketVelocity(c) { out.velocity = [c.x, c.y, c.z]; now.velocity = out.velocity; },
    getConfiguration: () => configuration,
    getFlightConfiguration: () => configuration,
    isMotorIgnited: () => now.motorBurning,
    isLiftoff: () => now.liftoff,
    isLaunchRodCleared: () => now.rodCleared,
    isApogeeReached: () => now.apogee,
  };
  const conditions = {
    getRollRate: () => now.rollRate,
    getMach: () => now.mach,
    getAOA: () => now.aoa,
    getVelocity: () => now.airspeed,
  };

  // OpenRocket hooks that would change the flight but aren't offered here.
  const MISSING = [
    "startSimulationBranch", "endSimulationBranch", "preStep", "handleFlightEvent", "motorIgnition",
    "recoveryDeviceDeployment", "preAccelerationCalculation", "postAccelerationCalculation",
    "preAerodynamicCalculation", "postAerodynamicCalculation", "preMassCalculation", "postMassCalculation",
    "preSimpleThrustCalculation", "postSimpleThrustCalculation", "preAtmosphericModel", "postAtmosphericModel",
    "preGravityModel", "postGravityModel", "preWindModel", "postWindModel", "preFlightConditions",
    "addFlightEvent", "preRigidBodyCalculation", "postRigidBodyCalculation",
  ];
  const HOOKS = ["step", "startSimulation", "postStep", "postFlightConditions", "endSimulation"];
  const hook = (name) => (typeof globalThis[name] === "function" ? globalThis[name] : null);
  function run(state, names) {
    now = state;
    out = fresh();
    for (const [name, args] of names) {
      const f = hook(name);
      if (f) f(...args);
    }
    return JSON.stringify(out);
  }

  globalThis.print = note;
  globalThis.console = { log: note, info: note, warn: note, error: note };
  globalThis.Java = {
    type(name) {
      if (/\.Coordinate$/.test(name)) return Coordinate;
      if (name === "java.lang.Math") return Math;
      if (name === "java.lang.System") return { out: { println: note, print: note } };
      throw new Error("Java class " + name + " is not available to scripts here");
    },
  };

  return {
    setup(s) { parts = s.parts; stages = s.stages; },
    check() {
      const no = MISSING.filter(hook);
      if (no.length) throw new Error("RocketCooker doesn't call OpenRocket's " + no.join(", "));
      if (!HOOKS.some(hook)) throw new Error("it needs a function called step(rocket)");
    },
    start: (s) => run(s, [["startSimulation", [status]]]),
    step: (s) => run(s, [["postFlightConditions", [status, conditions]], ["postStep", [status]], ["step", [rocket]]]),
    end: (s) => run(s, [["endSimulation", [status, null]]]),
  };
})();
