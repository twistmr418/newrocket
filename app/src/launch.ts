import type { LaunchSite } from "./types";
import { dist, speed, temp } from "./units";

/** Standard-atmosphere temperature (K) and pressure (Pa) at a geometric altitude in the troposphere. */
export function standardAir(altitude: number): { t: number; p: number } {
  const h = (6356766 * altitude) / (6356766 + altitude);
  const t = 288.15 - 0.0065 * h;
  return { t, p: 101325 * Math.pow(t / 288.15, 9.80665 / (287.05287 * 0.0065)) };
}

const num = (v: string) => (v.trim() === "" ? null : Number(v));

/**
 * The launch-site dialog. Resolves with the new site, or null when cancelled.
 * Blank temperature and pressure mean a standard day at the site's altitude.
 */
export function editLaunchSite(d: HTMLDialogElement, site: LaunchSite, esc: (s: string) => string): Promise<LaunchSite | null> {
  const std = standardAir(site.altitude);
  const c = (k: number | null) => (k == null ? "" : temp.input(k).toFixed(1));
  const hpa = (p: number | null) => (p == null ? "" : (p / 100).toFixed(1));
  d.innerHTML = `<form method="dialog" class="mp-head">
      <h2>Launch site</h2>
      <p class="sub small">The weather and rail the flights are simulated with. Skin heating starts from the air temperature here, so use the day's forecast for the site.</p>
    </form>
    <div class="step-body">
      <div class="step-fields launch-fields">
        <label for="lsAlt">Site altitude</label><div class="unit-input"><input id="lsAlt" type="number" step="1" value="${dist.input(site.altitude).toFixed(0)}"><span>${dist.unit()}</span></div>
        <label for="lsTemp">Air temperature</label><div class="unit-input"><input id="lsTemp" type="number" step="0.5" value="${c(site.temperature)}" placeholder="${c(std.t)}"><span>${temp.unit()}</span></div>
        <label for="lsPres">Air pressure</label><div class="unit-input"><input id="lsPres" type="number" step="0.1" value="${hpa(site.pressure)}" placeholder="${hpa(std.p)}"><span>hPa</span></div>
        <label for="lsWind">Average wind</label><div class="unit-input"><input id="lsWind" type="number" min="0" step="0.5" value="${speed.input(site.wind_speed)}"><span>${speed.unit()}</span></div>
        <label for="lsGust">Gusts</label><div class="unit-input"><input id="lsGust" type="number" min="0" max="100" step="5" value="${Math.round((site.turbulence ?? 0.1) * 100)}" title="How much the wind varies about its average (OpenRocket's turbulence intensity): 10 % is a steady day, 20 % gusty, 30 % very gusty"><span>%</span></div>
        <label for="lsRail">Rail length</label><div class="unit-input"><input id="lsRail" type="number" min="0.1" step="0.1" value="${dist.input(site.rod_length)}"><span>${dist.unit()}</span></div>
        <label for="lsAngle">Rail angle</label><div class="unit-input"><input id="lsAngle" type="number" min="0" max="45" step="1" value="${site.rod_angle}"><span>°</span></div>
      </div>
      <p class="sub small" id="lsNote"></p>
      <details class="ls-levels" ${site.wind_levels.length ? "open" : ""}><summary>Wind by height</summary>
        <p class="sub small">For a forecast that blows harder or turns higher up (as OpenRocket's multi-level wind). Between heights the wind blends; above the top one it holds. Leave empty for the average wind at every height.</p>
        <table class="ls-table"><thead><tr><th>Height (${dist.unit()})</th><th>Speed (${speed.unit()})</th><th>From (°)</th><th></th></tr></thead><tbody id="lsRows"></tbody></table>
        <button class="ghost" id="lsAddLevel">Add a height</button>
      </details>
    </div>
    <div class="step-actions"><button class="ghost" id="lsStd">Standard day</button><span class="spacer"></span><button class="ghost" id="lsCancel">Cancel</button><button class="primary" id="lsOk">Fly with these</button></div>`;
  const $ = <T extends HTMLElement>(id: string) => d.querySelector<T>(`#${id}`)!;
  const note = () => {
    const shownAlt = Number($<HTMLInputElement>("lsAlt").value) || 0;
    const alt = dist.fromInput(shownAlt);
    const s = standardAir(alt);
    $<HTMLInputElement>("lsTemp").placeholder = c(s.t);
    $<HTMLInputElement>("lsPres").placeholder = hpa(s.p);
    const t = num($<HTMLInputElement>("lsTemp").value);
    $("lsNote").innerHTML = t == null
      ? `Blank fields use a standard day at ${esc(shownAlt.toFixed(0))} ${dist.unit()}: ${c(s.t)} ${temp.unit()} and ${hpa(s.p)} hPa.`
      : `Air cools with height from ${esc(t.toFixed(1))} ${temp.unit()} here to ${c(216.65)} ${temp.unit()} at 11 km, as in OpenRocket.`;
  };
  note();
  d.querySelector(".launch-fields")!.addEventListener("input", note);
  const rows = $<HTMLTableSectionElement>("lsRows");
  const row = (l: [number, number, number]) => {
    const tr = document.createElement("tr");
    tr.innerHTML = `<td><input type="number" min="0" step="10" value="${dist.input(l[0])}" aria-label="Height"></td>
      <td><input type="number" min="0" step="0.5" value="${speed.input(l[1])}" aria-label="Speed"></td>
      <td><input type="number" min="0" max="360" step="5" value="${+l[2].toFixed(1)}" aria-label="Direction it blows from"></td>
      <td><button class="ghost ls-del" aria-label="Remove this height">✕</button></td>`;
    tr.querySelector(".ls-del")!.addEventListener("click", () => tr.remove());
    rows.append(tr);
  };
  for (const l of site.wind_levels) row(l);
  $("lsAddLevel").addEventListener("click", () => {
    const last = [...rows.querySelectorAll("tr")].pop();
    const h = last ? dist.fromInput(Number(last.querySelector<HTMLInputElement>("input")!.value) || 0) : -100;
    row([h + 100, site.wind_speed, 270]);
  });
  d.showModal();
  return new Promise((resolve) => {
    const done = (v: LaunchSite | null) => {
      d.close();
      resolve(v);
    };
    $("lsCancel").addEventListener("click", () => done(null));
    d.addEventListener("cancel", () => resolve(null), { once: true });
    $("lsStd").addEventListener("click", () => {
      $<HTMLInputElement>("lsTemp").value = "";
      $<HTMLInputElement>("lsPres").value = "";
      note();
    });
    $("lsOk").addEventListener("click", () => {
      const altitude = dist.fromInput(Number($<HTMLInputElement>("lsAlt").value) || 0);
      const tc = num($<HTMLInputElement>("lsTemp").value);
      const ph = num($<HTMLInputElement>("lsPres").value);
      const s = standardAir(altitude);
      const custom = tc != null || ph != null;
      done({
        altitude,
        temperature: custom ? (tc != null ? temp.fromInput(tc) : s.t) : null,
        pressure: custom ? (ph != null ? ph * 100 : s.p) : null,
        wind_speed: speed.fromInput(Number($<HTMLInputElement>("lsWind").value) || 0),
        rod_length: dist.fromInput(Number($<HTMLInputElement>("lsRail").value) || dist.input(1)),
        rod_angle: Number($<HTMLInputElement>("lsAngle").value) || 0,
        turbulence: Math.min(1, Math.max(0, (Number($<HTMLInputElement>("lsGust").value) || 0) / 100)),
        wind_levels: [...rows.querySelectorAll("tr")].map((tr) => {
          const v = [...tr.querySelectorAll<HTMLInputElement>("input")].map((i) => Number(i.value) || 0);
          return [Math.max(0, dist.fromInput(v[0])), Math.max(0, speed.fromInput(v[1])), ((v[2] % 360) + 360) % 360] as [number, number, number];
        }),
      });
    });
  });
}
