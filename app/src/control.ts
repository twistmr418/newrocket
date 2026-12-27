// In-flight control of one flight: OpenRocket's simulation extensions
// (air-start, stop, roll control) and a JavaScript of the user's own.
import type { FlightExtension, Workspace } from "./types";
import { dist, speed } from "./units";

const OR = "info.openrocket.core.simulation.extension.";
const AIR = `${OR}example.AirStart`;
const STOP = `${OR}example.StopSimulation`;
const ROLL = `${OR}example.RollControl`;
const SCRIPT = `${OR}impl.ScriptingExtension`;
const DEG = Math.PI / 180;

const is = (e: FlightExtension, id: string) => e.id.split(".").pop() === id.split(".").pop();
const isJs = (e: FlightExtension) => is(e, SCRIPT) && /script$/i.test(e.entries.language ?? "JavaScript");
const scriptOn = (e: FlightExtension) => e.entries.enabled !== "false" && !!e.entries.script?.trim();

/** One line per control that acts on a flight. */
export function controlSummary(all: FlightExtension[]): string[] {
  const out: string[] = [];
  for (const e of all) {
    if (is(e, AIR)) out.push(`Starts at ${dist.num(Number(e.entries.launchAltitude ?? 100), 0)} ${dist.unit()}`);
    else if (is(e, STOP)) out.push(`Stops after ${e.entries.stopTime ?? 10} s`);
    else if (is(e, ROLL)) out.push(`Roll control on ${e.entries.controlFinName ?? "CONTROL"}`);
    else if (isJs(e)) out.push(scriptOn(e) ? "Runs a script" : "Script switched off");
  }
  return out;
}

const EXAMPLES: Record<string, [string, string]> = {
  brakes: [
    "Air brakes",
    `// Air brakes: three times the drag from burnout until apogee,
// but only while the rocket is above 200 m.
function step(rocket) {
  const open = !rocket.motorBurning && rocket.altitude > 200 && !rocket.pastApogee;
  rocket.setDrag(open ? 3 : 1);
}
`,
  ],
  chute: [
    "Open a chute by a rule",
    `// Opens a parachute once the rocket falls faster than 30 m/s.
// Use the parachute's name from the parts list.
let done = false;
function step(rocket) {
  if (!done && rocket.pastApogee && rocket.climbRate < -30) {
    rocket.deploy("Main parachute");
    print("Main out at", rocket.altitude.toFixed(0), "m");
    done = true;
  }
}
`,
  ],
  ignite: [
    "Light a motor only when upright",
    `// Lights an upper motor at 4 s, but only if the rocket leans less
// than 15 degrees. Set that motor to ignite "never" first.
let decided = false;
function step(rocket) {
  if (!decided && rocket.time > 4) {
    decided = true;
    if (rocket.tilt < 15) rocket.ignite("Sustainer motor mount");
    else print("Held the motor: leaning", rocket.tilt.toFixed(0), "degrees");
  }
}
`,
  ],
};

/**
 * Shows the controls of flight `index` in dialog `d`. `done` gets the changed
 * workspace, or null when nothing was saved.
 */
export function editControl(
  d: HTMLDialogElement,
  ws: Workspace,
  index: number,
  save: (cmd: string, args: Record<string, unknown>) => Promise<Workspace>,
  esc: (s: string) => string,
  done: (ws: Workspace | null) => void,
) {
  const flight = ws.simulations.find((s) => s.index === index)!;
  const all = flight.extensions;
  const air = all.find((e) => is(e, AIR));
  const stop = all.find((e) => is(e, STOP));
  const roll = all.find((e) => is(e, ROLL));
  const js = all.find(isJs);
  const v = (e: FlightExtension | undefined, k: string, or: number) => {
    const n = Number(e?.entries[k] ?? or);
    return Number.isFinite(n) ? n : or;
  };
  const short = (n: number) => String(+n.toPrecision(5));
  const fins = [...new Set(ws.parts.filter((p) => /finset$/.test(p.kind) && p.kind !== "tubefinset").map((p) => p.name))];
  const field = (id: string, label: string, value: string, unit: string, extra = "") =>
    `<label for="${id}">${label}</label><div class="unit-input"><input id="${id}" type="number" step="any" value="${value}" ${extra}>${unit ? `<span>${unit}</span>` : ""}</div>`;
  const block = (id: string, on: boolean, title: string, what: string, body: string) =>
    `<fieldset class="${on ? "on" : ""}"><label class="switch"><input type="checkbox" id="${id}" ${on ? "checked" : ""}><span>${title}</span><small>${what}</small></label><div class="fc-body">${body}</div></fieldset>`;
  d.innerHTML = `<form method="dialog" class="mp-head">
      <h2>In-flight control</h2>
      <p class="sub small">For “${esc(flight.name)}” only. These are OpenRocket's simulation extensions, saved in the design the way OpenRocket saves them.</p>
    </form>
    <div class="step-body flight-control">
      ${block("fcAir", !!air, "Start in the air", "As if dropped from a balloon or lit in flight.", `<div class="fields">
        ${field("fcAirAlt", "Height", short(dist.input(v(air, "launchAltitude", 100))), dist.unit(), 'min="0"')}
        ${field("fcAirVel", "Speed along the rocket", short(speed.input(v(air, "launchVelocity", 50))), speed.unit(), 'min="0"')}</div>`)}
      ${block("fcStop", !!stop, "Stop the flight early", "Ends the simulation at a set time.", `<div class="fields">${field("fcStopT", "Stop after", short(v(stop, "stopTime", 10)), "s", 'min="1"')}</div>`)}
      ${fins.length ? block("fcRoll", !!roll, "Roll control", "Turns one fin set to hold a spin rate, like an active roll system.", `<div class="fields">
        <label for="fcFin">Control fins</label><select id="fcFin">${fins.map((f) => `<option ${f === (roll?.entries.controlFinName ?? "CONTROL") ? "selected" : ""}>${esc(f)}</option>`).join("")}</select>
        ${field("fcSet", "Spin to hold", short(v(roll, "setPoint", 0) / DEG), "°/s")}
        ${field("fcMax", "Most the fins turn", short(v(roll, "maxFinAngle", 15 * DEG) / DEG), "°", 'min="0" max="45"')}
        ${field("fcRate", "How fast they turn", short(v(roll, "finRate", 10 * DEG) / DEG), "°/s", 'min="0"')}
        ${field("fcStart", "Starts at", short(v(roll, "startTime", 0.5)), "s", 'min="0"')}
        ${field("fcKp", "Gain on the error (KP)", short(v(roll, "KP", 0.007)), "")}
        ${field("fcKi", "Gain on its build-up (KI)", short(v(roll, "KI", 0.2)), "")}</div>`) : ""}
      ${block("fcJs", !!js && scriptOn(js), "Your own script", "JavaScript that runs after every step of the flight.", `
        <div class="build-row"><label for="fcEx" class="sub small">Start from an example</label><select id="fcEx"><option value="">Pick one…</option>${Object.entries(EXAMPLES).map(([k, [t]]) => `<option value="${k}">${t}</option>`).join("")}</select></div>
        <textarea id="fcSrc" spellcheck="false" aria-label="Script">${esc(js?.entries.script ?? EXAMPLES.brakes[1])}</textarea>
        <details><summary>What a script can use</summary>
          <p class="sub small">Read: <code>rocket.time</code> (s), <code>altitude</code> (m), <code>speed</code> and <code>climbRate</code> (m/s), <code>mach</code>, <code>angleOfAttack</code> and <code>tilt</code> (degrees), <code>rollRate</code> (degrees/s), <code>thrust</code> and <code>drag</code> (N), <code>mass</code> (kg), <code>motorBurning</code>, <code>offRail</code>, <code>pastApogee</code>.</p>
          <p class="sub small">Do: <code>rocket.deploy("name")</code>, <code>ignite("motor mount")</code>, <code>separate("stage")</code>, <code>setCant("fins", degrees)</code>, <code>setDrag(factor)</code>, <code>setThrust(factor)</code>, <code>stop()</code>. <code>print(…)</code> adds a line to the check's notes.</p>
          <p class="sub small">Scripts made for OpenRocket (<code>postStep(status)</code> and so on) mostly work as they are. Scripts using <code>step(rocket)</code> run only in RocketCooker. A script can't open files or use the internet.</p>
        </details>`)}
      <p class="fc-error" id="fcErr" role="alert"></p>
    </div>
    <div class="step-actions"><span class="spacer"></span><button class="ghost" id="fcBack">Back</button><button class="primary" id="fcSave">Save</button></div>`;
  const el = <T extends HTMLElement>(id: string) => d.querySelector<T>(`#${id}`)!;
  const on = (id: string) => d.querySelector<HTMLInputElement>(`#${id}`)?.checked ?? false;
  for (const c of d.querySelectorAll<HTMLInputElement>("fieldset > .switch input")) {
    c.addEventListener("change", () => c.closest("fieldset")!.classList.toggle("on", c.checked));
  }
  el<HTMLSelectElement>("fcEx").addEventListener("change", (e) => {
    const k = (e.target as HTMLSelectElement).value;
    if (k) el<HTMLTextAreaElement>("fcSrc").value = EXAMPLES[k][1];
  });
  el("fcBack").addEventListener("click", () => done(null));
  el("fcSave").addEventListener("click", async () => {
    const bad = [...d.querySelectorAll<HTMLInputElement>("fieldset.on input[type=number]")].find((i) => i.value.trim() === "" || !i.checkValidity());
    if (bad) {
      el("fcErr").textContent = `Check “${d.querySelector(`label[for=${bad.id}]`)?.textContent ?? "the number"}”.`;
      bad.focus();
      return;
    }
    const n = (id: string) => Number(el<HTMLInputElement>(id).value);
    const next = (was: FlightExtension | undefined, id: string, entries: Record<string, string | number>): FlightExtension => ({
      id: was?.id ?? id,
      entries: { ...was?.entries, ...Object.fromEntries(Object.entries(entries).map(([k, x]) => [k, String(x)])) },
    });
    const out = all.filter((e) => e !== air && e !== stop && e !== roll && e !== js);
    if (on("fcAir")) out.push(next(air, AIR, { launchAltitude: dist.fromInput(n("fcAirAlt")), launchVelocity: speed.fromInput(n("fcAirVel")) }));
    // OpenRocket also stops after a number of steps; leave that out of the way.
    if (on("fcStop")) out.push(next(stop, STOP, { stopTime: Math.round(n("fcStopT")), stopStep: stop?.entries.stopStep ?? 1000000 }));
    if (on("fcRoll")) {
      out.push(next(roll, ROLL, {
        controlFinName: el<HTMLSelectElement>("fcFin").value, setPoint: n("fcSet") * DEG, maxFinAngle: n("fcMax") * DEG,
        finRate: n("fcRate") * DEG, startTime: n("fcStart"), KP: n("fcKp"), KI: n("fcKi"),
      }));
    }
    const src = el<HTMLTextAreaElement>("fcSrc").value;
    // A script that is switched off stays in the file, as OpenRocket keeps it.
    if (on("fcJs") || js) out.push(next(js, SCRIPT, { language: js?.entries.language ?? "JavaScript", script: src, enabled: on("fcJs") ? "true" : "false" }));
    try {
      done(await save("set_flight_control", { index, extensions: out }));
    } catch (e) {
      el("fcErr").textContent = String(e).replace(/^Error: /, "").replace(/^the flight script failed/, "The script failed");
      el("fcErr").scrollIntoView({ block: "nearest" });
    }
  });
}
