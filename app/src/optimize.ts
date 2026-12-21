// The optimizer dialog: pick sizes and masses to change, a flight goal and
// limits, watch each trial, then apply the best design as one undo step.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { dist, len, massText, smallMass, speed } from "./units";
import type { Workspace } from "./types";

export interface Tunable {
  part: string;
  name: string;
  property: string;
  label: string;
  value: number;
  mass: boolean;
}
interface Variable {
  part: string;
  property: string;
  min: number;
  max: number;
}
interface Trial {
  values: number[];
  apogee: number;
  max_velocity: number;
  max_mach: number;
  stability: number;
  mass: number;
  verdict: string | null;
  accepted: boolean;
}
interface Outcome {
  start: Trial;
  best: Trial;
  trials: number;
  checks: number;
  stopped: string;
  notes: string[];
}

const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

const GOALS: { kind: string; label: string; target?: "dist" | "cal" }[] = [
  { kind: "max_apogee", label: "Highest apogee" },
  { kind: "target_apogee", label: "Reach an apogee of", target: "dist" },
  { kind: "min_apogee", label: "Lowest apogee" },
  { kind: "max_velocity", label: "Highest speed" },
  { kind: "min_mach", label: "Lowest peak Mach (less heat and load)" },
  { kind: "target_stability", label: "A stability margin of", target: "cal" },
];

const VERDICT: Record<string, string> = { pass: "Every part passes", marginal: "Marginal", fail: "A part fails", no_data: "Nothing fails, some data missing" };

/** Shown value and unit of a tunable. */
const show = (t: { mass: boolean }, v: number) => (t.mass ? smallMass.input(v) : len.input(v));
const unit = (t: { mass: boolean }) => (t.mass ? smallMass.unit() : len.unit());
const back = (t: { mass: boolean }, v: number) => (t.mass ? smallMass.fromInput(v) : len.fromInput(v));

/** Opens the optimizer for the open design. `apply` writes the result in. */
export async function openOptimizer(
  d: HTMLDialogElement,
  ws: Workspace,
  sim: number,
  apply: (vars: Variable[], values: number[]) => Promise<void>,
) {
  const tunables = await invoke<Tunable[]>("tunables").catch(() => [] as Tunable[]);
  const flights = ws.simulations.filter((s) => s.config !== null || s.has_data);
  const flightOpts = (flights.length ? flights : ws.simulations)
    .map((s) => `<option value="${s.index}"${s.index === sim ? " selected" : ""}>${esc(s.name)}</option>`)
    .join("");
  const rows = tunables
    .map((t, i) => {
      // Default limits: ±40 % of a length; a mass from none to twice as much (and 50 g).
      const lo = t.mass ? 0 : t.value * 0.6;
      const hi = t.mass ? t.value * 2 + 0.05 : t.value * 1.4;
      return `<tr data-i="${i}">
        <td><input type="checkbox" class="op-use" aria-label="Change ${esc(t.name)} ${esc(t.label)}"></td>
        <th scope="row">${esc(t.name)}<small>${esc(t.label)}</small></th>
        <td class="op-now">${show(t, t.value)}</td>
        <td><input type="number" class="op-min" step="any" min="0" value="${show(t, lo)}" aria-label="Lowest"></td>
        <td><input type="number" class="op-max" step="any" min="0" value="${show(t, hi)}" aria-label="Highest"></td>
        <td class="op-unit">${unit(t)}</td>
        <td class="op-best"></td></tr>`;
    })
    .join("");
  d.innerHTML = `<form method="dialog" class="mp-head">
      <h2>Optimize</h2>
      <p class="sub small">Changes the sizes and masses you pick, within your limits, and flies each version to find the one that best meets the goal. With the check on, a version only counts if every part still passes heat and stress.</p>
    </form>
    <div class="step-body op-body">
      <div class="step-fields">
        <label for="opGoal">Goal</label>
        <div class="op-goal"><select id="opGoal">${GOALS.map((g) => `<option value="${g.kind}">${g.label}</option>`).join("")}</select>
          <div class="unit-input" id="opTargetBox" hidden><input id="opTarget" type="number" step="any" min="0" aria-label="Target"><span id="opTargetUnit"></span></div></div>
        <label for="opSim">Flight</label><select id="opSim">${flightOpts}</select>
        <label for="opMinS">Stability</label>
        <div class="op-stab"><div class="unit-input"><input id="opMinS" type="number" step="0.1" value="1.0" aria-label="Lowest margin"><span>cal</span></div>
          <span>to</span><div class="unit-input"><input id="opMaxS" type="number" step="0.1" placeholder="any" aria-label="Highest margin"><span>cal</span></div></div>
      </div>
      <label class="op-pass"><input type="checkbox" id="opPass" checked> Every part must pass the heat and stress check <small>Runs the check on each version that flies better, so it takes longer.</small></label>
      ${
        tunables.length
          ? `<table class="an-table op-table"><thead><tr><th></th><th scope="col">What it may change</th><th scope="col">Now</th><th scope="col">Lowest</th><th scope="col">Highest</th><th></th><th scope="col">Best</th></tr></thead><tbody>${rows}</tbody></table>`
          : `<p class="note">This design has no lengths, fin sizes or masses the optimizer can change. Give the parts sizes (not automatic ones) first.</p>`
      }
      <div class="op-status" id="opStatus" hidden>
        <div class="op-bar"><i id="opBar"></i></div>
        <p id="opLine"></p>
      </div>
      <div id="opResult"></div>
    </div>
    <div class="step-actions"><span class="spacer"></span>
      <button class="ghost" id="opClose">Close</button>
      <button class="ghost" id="opStop" hidden>Stop</button>
      <button class="ghost" id="opApply" hidden>Apply to the design</button>
      <button class="primary" id="opRun" disabled>Run</button></div>`;
  const q = <T extends Element = HTMLElement>(s: string) => d.querySelector<T>(s)!;
  const goal = q<HTMLSelectElement>("#opGoal");
  const syncGoal = () => {
    const g = GOALS.find((x) => x.kind === goal.value)!;
    q("#opTargetBox").hidden = !g.target;
    q("#opTargetUnit").textContent = g.target === "dist" ? dist.unit() : "cal";
    const t = q<HTMLInputElement>("#opTarget");
    if (g.target === "dist" && !t.value) {
      const s = ws.simulations.find((x) => x.index === Number(q<HTMLSelectElement>("#opSim").value));
      t.value = s?.apogee ? String(Math.round(dist.input(s.apogee))) : "";
    }
    if (g.target === "cal") t.value = "1.5";
  };
  goal.addEventListener("change", () => {
    q<HTMLInputElement>("#opTarget").value = "";
    syncGoal();
  });
  syncGoal();
  const used = () => [...d.querySelectorAll<HTMLTableRowElement>(".op-table tbody tr")].filter((r) => r.querySelector<HTMLInputElement>(".op-use")!.checked);
  const runBtn = q<HTMLButtonElement>("#opRun");
  d.querySelector(".op-table")?.addEventListener("change", () => (runBtn.disabled = used().length === 0));
  q("#opClose").addEventListener("click", () => {
    void invoke("stop_optimize");
    d.close();
  });
  q("#opStop").addEventListener("click", () => void invoke("stop_optimize"));

  let last: { vars: Variable[]; values: number[] } | null = null;
  q("#opApply").addEventListener("click", async () => {
    if (!last) return;
    const b = q<HTMLButtonElement>("#opApply");
    b.disabled = true;
    b.textContent = "Applying…";
    await apply(last.vars, last.values);
    b.disabled = false;
    b.textContent = "Apply to the design";
    d.close();
  });

  runBtn.addEventListener("click", async () => {
    const rows = used();
    const picked = rows.map((r) => tunables[Number(r.dataset.i)]);
    const vars: Variable[] = rows.map((r, k) => ({
      part: picked[k].part,
      property: picked[k].property,
      min: back(picked[k], Number(r.querySelector<HTMLInputElement>(".op-min")!.value)),
      max: back(picked[k], Number(r.querySelector<HTMLInputElement>(".op-max")!.value)),
    }));
    const g = GOALS.find((x) => x.kind === goal.value)!;
    const tv = Number(q<HTMLInputElement>("#opTarget").value);
    const goalArg = g.target ? { kind: g.kind, value: g.target === "dist" ? dist.fromInput(tv) : tv } : { kind: g.kind };
    const maxS = q<HTMLInputElement>("#opMaxS").value;
    const minS = q<HTMLInputElement>("#opMinS").value;
    const max = 60 + 40 * vars.length;
    const options = {
      variables: vars,
      goal: goalArg,
      sim: Number(q<HTMLSelectElement>("#opSim").value),
      min_stability: minS === "" ? null : Number(minS),
      max_stability: maxS === "" ? null : Number(maxS),
      must_pass: q<HTMLInputElement>("#opPass").checked,
      max_evaluations: max,
    };
    runBtn.disabled = true;
    q("#opApply").hidden = true;
    q("#opStop").hidden = false;
    q("#opStatus").hidden = false;
    q("#opResult").innerHTML = "";
    d.classList.add("running");
    const line = q("#opLine");
    line.textContent = "Flying the design as it is…";
    const bestCells = rows.map((r) => r.querySelector<HTMLElement>(".op-best")!);
    const un = await listen<{ trial: Trial; best: Trial; flights: number }>("optimize-progress", (e) => {
      const { best, flights } = e.payload;
      q<HTMLElement>("#opBar").style.width = `${Math.min(100, (100 * flights) / max)}%`;
      line.textContent = `Flight ${flights}: best so far ${summary(best)}`;
      best.values.forEach((v, k) => (bestCells[k].textContent = String(show(picked[k], v))));
    });
    try {
      const out = await invoke<Outcome>("optimize", { options });
      last = { vars, values: out.best.values };
      out.best.values.forEach((v, k) => (bestCells[k].textContent = String(show(picked[k], v))));
      q<HTMLElement>("#opBar").style.width = "100%";
      line.textContent = `${out.stopped} ${out.trials} flights${out.checks ? `, ${out.checks} checks` : ""}.`;
      q("#opResult").innerHTML = result(out);
      const same = out.best.values.every((v, k) => Math.abs(v - picked[k].value) < 1e-9);
      q("#opApply").hidden = same;
      if (same) q("#opResult").insertAdjacentHTML("beforeend", `<p class="note">The design as it is was the best found.</p>`);
    } catch (e) {
      line.textContent = String(e);
    } finally {
      un();
      d.classList.remove("running");
      q("#opStop").hidden = true;
      runBtn.disabled = used().length === 0;
      runBtn.textContent = "Run again";
    }
  });
  if (!d.open) d.showModal();
}

function summary(t: Trial): string {
  return `${dist.num(t.apogee)} ${dist.unit()} apogee, ${t.stability.toFixed(2)} cal${t.verdict ? `, ${(VERDICT[t.verdict] ?? t.verdict).toLowerCase()}` : ""}`;
}

function result(o: Outcome): string {
  const row = (name: string, a: string, b: string) => `<tr><th scope="row">${name}</th><td>${a}</td><td>${b}</td></tr>`;
  const v = (t: Trial) => (t.verdict ? VERDICT[t.verdict] ?? t.verdict : "Not checked");
  return `<table class="an-table op-compare"><thead><tr><th scope="col"></th><th scope="col">Now</th><th scope="col">Best found</th></tr></thead><tbody>
    ${row("Apogee", `${dist.num(o.start.apogee)} ${dist.unit()}`, `${dist.num(o.best.apogee)} ${dist.unit()}`)}
    ${row("Top speed", `${speed.num(o.start.max_velocity)} ${speed.unit()}`, `${speed.num(o.best.max_velocity)} ${speed.unit()}`)}
    ${row("Peak Mach", o.start.max_mach.toFixed(2), o.best.max_mach.toFixed(2))}
    ${row("Stability at launch", `${o.start.stability.toFixed(2)} cal`, `${o.best.stability.toFixed(2)} cal`)}
    ${row("Lift-off mass", massText(o.start.mass), massText(o.best.mass))}
    ${row("Heat and stress", v(o.start), v(o.best))}
  </tbody></table>
  ${o.notes.map((n) => `<p class="note">${esc(n)}</p>`).join("")}`;
}
