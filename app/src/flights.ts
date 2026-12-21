// Flights: OpenRocket's flight configurations and simulations, one per row.
// Each flight has its own motors; adding one copies another's motors.
import { controlSummary, editControl } from "./control";
import type { Workspace } from "./types";

type Call = (cmd: string, args: Record<string, unknown>) => Promise<Workspace | null>;

/** The motors a flight flies, as "Mount: motor" lines. */
function motorsOf(ws: Workspace, config: string | null): string[] {
  const cfg = config ?? ws.default_config;
  return ws.parts
    .filter((p) => Object.keys(p.motors).length > 0 || p.motor)
    .map((p) => {
      const m = cfg != null ? p.motors[cfg] : p.motor;
      return m ? `${p.name}: ${m}` : "";
    })
    .filter(Boolean);
}

export function manageFlights(d: HTMLDialogElement, ws0: Workspace, call: Call, raw: (cmd: string, args: Record<string, unknown>) => Promise<Workspace>, esc: (s: string) => string, onChange: (ws: Workspace) => void) {
  let ws = ws0;
  const render = () => {
    const rows = ws.simulations
      .map((s) => {
        const motors = motorsOf(ws, s.config);
        return `<li data-i="${s.index}">
          <input class="fl-name" value="${esc(s.name)}" aria-label="Flight name">
          <span class="fl-motors">${motors.length ? motors.map(esc).join("<br>") : "No motor yet"}${controlSummary(s.extensions).map((t) => `<br>${esc(t)}`).join("")}</span>
          <button class="ghost fl-control" title="Air-start, stop, roll control and scripts">In-flight control…</button>
          <button class="ghost fl-remove" ${ws.simulations.length < 2 ? "disabled title=\"A design keeps at least one flight\"" : ""}>Remove</button>
        </li>`;
      })
      .join("");
    d.innerHTML = `<form method="dialog" class="mp-head">
        <h2>Flights</h2>
        <p class="sub small">Each flight flies its own motors, like OpenRocket's flight configurations. Pick a flight in the toolbar, then choose motors for it in each motor mount.</p>
      </form>
      <div class="step-body">
        <ul class="flight-list">${rows}</ul>
        <div class="fields fl-add">
          <label for="flNew">New flight</label><input id="flNew" placeholder="Name, e.g. H128W on a windy day">
          <label for="flFrom">Start from</label><select id="flFrom">${ws.simulations.map((s) => `<option value="${s.index}">${esc(s.name)}</option>`).join("")}</select>
        </div>
      </div>
      <div class="step-actions"><span class="spacer"></span><button class="ghost" id="flDone">Done</button><button class="primary" id="flAdd">Add flight</button></div>`;
    const apply = async (cmd: string, args: Record<string, unknown>) => {
      const next = await call(cmd, args);
      if (next) {
        ws = next;
        onChange(next);
        render();
      }
      return next;
    };
    for (const li of d.querySelectorAll<HTMLLIElement>(".flight-list li")) {
      const index = Number(li.dataset.i);
      const name = li.querySelector<HTMLInputElement>(".fl-name")!;
      name.addEventListener("change", () => {
        if (name.value.trim()) void apply("rename_flight", { index, name: name.value });
      });
      li.querySelector<HTMLButtonElement>(".fl-control")!.addEventListener("click", () => {
        editControl(d, ws, index, raw, esc, (next) => {
          if (next) {
            ws = next;
            onChange(next);
          }
          render();
        });
      });
      li.querySelector<HTMLButtonElement>(".fl-remove")!.addEventListener("click", () => void apply("remove_flight", { index }));
    }
    d.querySelector("#flDone")!.addEventListener("click", () => d.close());
    d.querySelector("#flAdd")!.addEventListener("click", async () => {
      const input = d.querySelector<HTMLInputElement>("#flNew")!;
      const name = input.value.trim() || `Flight ${ws.simulations.length + 1}`;
      const from = Number(d.querySelector<HTMLSelectElement>("#flFrom")!.value);
      await apply("add_flight", { name, from });
    });
  };
  render();
  if (!d.open) d.showModal();
}
