/**
 * The materials library: browse every entry with its values, curves and
 * sources, and add your own. Added materials are checked by the same rules
 * as the bundled library (every value names a source, fixed units, curves
 * in order) before they are saved.
 */

export interface MatSource {
  title: string;
  url?: string;
  accessed?: string;
}

export interface MatProperty {
  unit: string;
  value?: number;
  curve?: [number, number][];
  valid_range?: [number, number];
  basis?: string;
  source: string;
  note?: string;
}

export interface MatLimit {
  value: number;
  source: string;
  note?: string;
}

export interface Material {
  id: string;
  name: string;
  category: string;
  description?: string;
  sources: Record<string, MatSource>;
  properties: Record<string, MatProperty>;
  limits?: Record<string, MatLimit>;
  user?: boolean;
}

export interface Schema {
  properties: { name: string; unit: string }[];
  limits: string[];
  bases: string[];
  categories: string[];
  user_errors: string[];
  user_dir: string | null;
}

export interface LibEntry {
  id: string;
  name: string;
  category: string;
  description: string | null;
  density: number | null;
  user?: boolean;
}

type Call = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T | null>;

/** Display units: what a builder reads on a data sheet. */
const DISPLAY: Record<string, { unit: string; k: number }> = {
  Pa: { unit: "MPa", k: 1e-6 },
  "kg/m^3": { unit: "kg/m³", k: 1 },
  "J/(kg*K)": { unit: "J/(kg·K)", k: 1 },
  "W/(m*K)": { unit: "W/(m·K)", k: 1 },
  "1/K": { unit: "µm/(m·K)", k: 1e6 },
  N: { unit: "N", k: 1 },
  "1": { unit: "", k: 1 },
};
const MODULI = new Set(["youngs_modulus", "shear_modulus", "flexural_modulus"]);

function disp(prop: string, unit: string) {
  if (unit === "Pa" && MODULI.has(prop)) return { unit: "GPa", k: 1e-9 };
  if (prop === "elongation") return { unit: "%", k: 100 };
  return DISPLAY[unit] ?? { unit, k: 1 };
}

const LABEL: Record<string, string> = {
  density: "Density",
  specific_heat: "Specific heat",
  conductivity: "Thermal conductivity",
  emissivity: "Emissivity",
  youngs_modulus: "Young's modulus",
  shear_modulus: "Shear modulus",
  poisson_ratio: "Poisson's ratio",
  tensile_strength: "Tensile strength",
  yield_strength: "Yield strength",
  compressive_strength: "Compressive strength",
  flexural_strength: "Flexural strength",
  flexural_modulus: "Flexural modulus",
  shear_strength: "Shear strength",
  elongation: "Elongation at break",
  thermal_expansion: "Thermal expansion",
  breaking_load: "Breaking load",
  glass_transition: "Glass transition",
  glass_transition_onset: "Glass transition onset",
  glass_transition_wet: "Glass transition (wet)",
  heat_deflection: "Heat deflection",
  max_service: "Max service temperature",
  melting: "Melting point",
  char_onset: "Charring starts",
};

const BASIS: Record<string, string> = {
  typical: "Typical",
  minimum: "Minimum",
  "a-basis": "A-basis",
  "b-basis": "B-basis",
  derived: "Derived",
};

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const C = (k: number) => k - 273.15;
const num = (v: number) => (Math.abs(v) >= 100 ? v.toFixed(0) : Math.abs(v) >= 10 ? v.toFixed(1) : +v.toPrecision(3) + "");

/** A curve as a small line over its temperature range, in °C. */
function spark(curve: [number, number][], k: number): string {
  const w = 120;
  const h = 28;
  const t0 = curve[0][0];
  const t1 = curve[curve.length - 1][0];
  const vs = curve.map((p) => p[1] * k);
  const lo = Math.min(...vs);
  const hi = Math.max(...vs);
  const x = (t: number) => 2 + ((t - t0) / (t1 - t0 || 1)) * (w - 4);
  const y = (v: number) => h - 3 - ((v - lo) / (hi - lo || 1)) * (h - 6);
  const d = curve.map((p, i) => `${i ? "L" : "M"}${x(p[0]).toFixed(1)},${y(p[1] * k).toFixed(1)}`).join("");
  return `<svg class="spark" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}" aria-hidden="true"><path d="${d}" fill="none" stroke="#d24a12" stroke-width="2" stroke-linejoin="round"/></svg>`;
}

function valueCell(name: string, p: MatProperty): string {
  const dd = disp(name, p.unit);
  if (p.curve) {
    const a = p.curve[0];
    const b = p.curve[p.curve.length - 1];
    return `<div class="mv"><b>${num(a[1] * dd.k)} → ${num(b[1] * dd.k)}</b> <span>${dd.unit}</span>
      <div class="range">${C(a[0]).toFixed(0)} to ${C(b[0]).toFixed(0)} °C, ${p.curve.length} points</div></div>${spark(p.curve, dd.k)}`;
  }
  const [lo, hi] = p.valid_range ?? [233.15, 313.15];
  return `<div class="mv"><b>${num((p.value ?? 0) * dd.k)}</b> <span>${dd.unit}</span>
    <div class="range">${C(lo).toFixed(0)} to ${C(hi).toFixed(0)} °C</div></div>`;
}

export class MaterialsSheet {
  private el: HTMLElement;
  private list: LibEntry[] = [];
  private schema: Schema | null = null;
  private query = "";
  private current: string | null = null;

  constructor(
    private call: Call,
    private toast: (t: string, kind?: "info" | "error") => void,
    private dialogs: {
      openToml: () => Promise<string | null>;
      saveToml: (name: string) => Promise<string | null>;
    },
    private onLibrary: (lib: LibEntry[]) => void,
  ) {
    this.el = document.getElementById("materials")!;
    this.el.addEventListener("keydown", (e) => {
      if (e.key === "Escape") this.close();
    });
  }

  async open(library: LibEntry[], focus?: string) {
    this.list = library;
    this.schema = this.schema ?? (await this.call<Schema>("material_schema"));
    this.el.hidden = false;
    this.renderFrame();
    await this.show(focus ?? this.current ?? this.list[0]?.id ?? null);
    (this.el.querySelector("#matSearch") as HTMLInputElement | null)?.focus();
  }

  close() {
    this.el.hidden = true;
  }

  get isOpen() {
    return !this.el.hidden;
  }

  private renderFrame() {
    const errs = this.schema?.user_errors ?? [];
    this.el.innerHTML = `
      <div class="mat-head">
        <h2>Materials</h2>
        <p class="sub">Every value names its source. Values are never stretched past the temperatures they were measured at.</p>
        <span class="spacer"></span>
        <button id="matImport" class="ghost">Import a file</button>
        <button id="matNew" class="primary">Add a material</button>
        <button id="matClose" class="ghost icon" aria-label="Close materials" title="Close (Esc)">✕</button>
      </div>
      ${errs.length ? `<p class="mat-warn">Some of your material files did not load: ${errs.map(esc).join("; ")}</p>` : ""}
      <div class="mat-body">
        <nav class="mat-list" aria-label="Materials">
          <input id="matSearch" type="text" placeholder="Search materials" aria-label="Search materials" value="${esc(this.query)}">
          <ul id="matRows"></ul>
        </nav>
        <section class="mat-detail" id="matDetail" aria-live="polite"></section>
      </div>`;
    this.renderRows();
    this.el.querySelector("#matClose")!.addEventListener("click", () => this.close());
    this.el.querySelector("#matNew")!.addEventListener("click", () => this.form(null));
    this.el.querySelector("#matImport")!.addEventListener("click", () => this.importFile());
    this.el.querySelector("#matSearch")!.addEventListener("input", (e) => {
      this.query = (e.target as HTMLInputElement).value;
      this.renderRows();
    });
  }

  private renderRows() {
    const q = this.query.trim().toLowerCase();
    const rows = this.list
      .filter((m) => !q || `${m.name} ${m.id} ${m.category}`.toLowerCase().includes(q))
      .sort((a, b) => a.category.localeCompare(b.category) || a.name.localeCompare(b.name));
    let cat = "";
    const html = rows
      .map((m) => {
        const head = m.category !== cat ? `<li class="mat-cat">${esc(m.category[0].toUpperCase() + m.category.slice(1))}</li>` : "";
        cat = m.category;
        return `${head}<li><button class="mat-row" data-id="${esc(m.id)}" aria-current="${m.id === this.current}">
          <span>${esc(m.name)}</span>${m.user ? '<em class="yours">Yours</em>' : ""}</button></li>`;
      })
      .join("");
    const ul = this.el.querySelector("#matRows")!;
    ul.innerHTML = html || `<li class="mat-empty">No material matches “${esc(this.query)}”.</li>`;
    for (const b of ul.querySelectorAll<HTMLButtonElement>(".mat-row")) b.addEventListener("click", () => this.show(b.dataset.id!));
  }

  private async show(id: string | null) {
    this.current = id;
    this.renderRows();
    const host = this.el.querySelector("#matDetail") as HTMLElement;
    if (!id) {
      host.innerHTML = "";
      return;
    }
    const m = await this.call<Material>("material_detail", { id });
    if (!m) return;
    const props = Object.entries(m.properties)
      .map(([k, p]) => `<tr><th scope="row">${LABEL[k] ?? k}</th><td>${valueCell(k, p)}</td>
        <td class="basis">${BASIS[p.basis ?? "typical"]}</td>
        <td><a href="#src-${esc(p.source)}" class="srcref" title="${esc(m.sources[p.source]?.title ?? "")}">${esc(p.source)}</a></td></tr>
        ${p.note ? `<tr class="note"><td></td><td colspan="3">${esc(p.note)}</td></tr>` : ""}`)
      .join("");
    const limits = Object.entries(m.limits ?? {})
      .map(([k, l]) => `<tr><th scope="row">${LABEL[k] ?? k}</th><td><div class="mv"><b>${C(l.value).toFixed(0)}</b> <span>°C</span></div></td><td></td>
        <td><a href="#src-${esc(l.source)}" class="srcref">${esc(l.source)}</a></td></tr>`)
      .join("");
    const sources = Object.entries(m.sources)
      .map(([k, s]) => `<li id="src-${esc(k)}"><b>${esc(k)}</b> ${esc(s.title)}${s.url ? ` <a href="${esc(s.url)}" target="_blank" rel="noreferrer">${esc(s.url)}</a>` : ""}${s.accessed ? `, read ${esc(s.accessed)}` : ""}</li>`)
      .join("");
    host.scrollTop = 0;
    host.innerHTML = `
      <div class="mat-title"><h3>${esc(m.name)}</h3>${m.user ? '<em class="yours">Yours</em>' : ""}</div>
      <p class="sub"><code>${esc(m.id)}</code>, ${esc(m.category)}</p>
      ${m.description ? `<p>${esc(m.description)}</p>` : ""}
      <table class="mat-table"><thead><tr><th>Property</th><th>Value</th><th>Basis</th><th>Source</th></tr></thead>
        <tbody>${props}${limits}</tbody></table>
      <h4>Sources</h4><ul class="mat-sources">${sources}</ul>
      <div class="row-actions">
        <button id="matExport" class="ghost">Export to share</button>
        ${m.user ? '<button id="matEdit" class="ghost">Edit</button><button id="matDelete" class="ghost danger">Remove</button>' : '<button id="matCopy" class="ghost">Start a new material from this one</button>'}
      </div>`;
    host.querySelector("#matExport")?.addEventListener("click", async () => {
      const path = await this.dialogs.saveToml(`${m.id}.toml`);
      if (!path) return;
      const ok = await this.call("export_material", { id: m.id, path });
      if (ok !== null) this.toast(`Exported ${m.name}.`);
    });
    host.querySelector("#matEdit")?.addEventListener("click", () => this.form(m));
    host.querySelector("#matCopy")?.addEventListener("click", () => this.form({ ...m, id: `${m.id}-mine`, name: `${m.name} (mine)`, user: false }, true));
    host.querySelector("#matDelete")?.addEventListener("click", async () => {
      const btn = host.querySelector("#matDelete") as HTMLButtonElement;
      if (btn.dataset.armed !== "1") {
        btn.dataset.armed = "1";
        btn.textContent = "Remove for good";
        return;
      }
      const lib = await this.call<LibEntry[]>("delete_material", { id: m.id });
      if (lib) this.updated(lib, null, `Removed ${m.name}.`);
    });
  }

  private updated(lib: LibEntry[], focus: string | null, msg: string) {
    this.list = lib;
    this.onLibrary(lib);
    this.toast(msg);
    this.show(focus ?? this.list[0]?.id ?? null);
  }

  private async importFile() {
    const path = await this.dialogs.openToml();
    if (!path) return;
    const lib = await this.call<LibEntry[]>("import_material", { path });
    if (lib) {
      const added = lib.find((m) => m.user && !this.list.some((x) => x.id === m.id));
      this.updated(lib, added?.id ?? null, added ? `Added ${added.name}.` : "Imported.");
    }
  }

  /** The add/edit form. `copy` starts from another entry as a template. */
  private form(m: Material | null, copy = false) {
    const s = this.schema!;
    const editing = !!m?.user && !copy;
    const host = this.el.querySelector("#matDetail") as HTMLElement;
    const srcKeys = Object.keys(m?.sources ?? { src1: {} });
    const sourceRow = (k: string, v?: MatSource) => `<fieldset class="src-row" data-key="${esc(k)}">
      <label>Short name<input type="text" class="sk" value="${esc(k)}" required></label>
      <label class="wide">Citation (author or publisher, title, year)<input type="text" class="st" value="${esc(v?.title ?? "")}"></label>
      <label class="wide">Link<input type="text" class="su" value="${esc(v?.url ?? "")}" placeholder="https://"></label>
      <label>Read on<input type="text" class="sa" value="${esc(v?.accessed ?? new Date().toISOString().slice(0, 10))}"></label>
    </fieldset>`;
    const propRow = (k: string, p?: MatProperty) => {
      const unit = s.properties.find((x) => x.name === k)?.unit ?? "1";
      const dd = disp(k, unit);
      const curve = p?.curve ? p.curve.map(([t, v]) => `${C(t).toFixed(1)}: ${num(v * dd.k)}`).join(", ") : "";
      return `<fieldset class="prop-row">
        <label>Property<select class="pk">${s.properties.map((x) => `<option value="${x.name}" ${x.name === k ? "selected" : ""}>${LABEL[x.name] ?? x.name}</option>`).join("")}</select></label>
        <label>Value${dd.unit ? `, <span class="pu">${dd.unit}</span>` : '<span class="pu"></span>'}<input type="text" class="pv" value="${p?.value != null ? num(p.value * dd.k) : ""}" placeholder="at room temperature"></label>
        <label class="wide">Or a curve, °C: value, …<input type="text" class="pc" value="${curve}" placeholder="20: 280, 100: 210"></label>
        <label>Basis<select class="pb">${s.bases.map((b) => `<option value="${b}" ${b === (p?.basis ?? "typical") ? "selected" : ""}>${BASIS[b]}</option>`).join("")}</select></label>
        <label>Source<input type="text" class="ps" value="${esc(p?.source ?? srcKeys[0])}"></label>
        <label class="wide">Note<input type="text" class="pn" value="${esc(p?.note ?? "")}" placeholder="Where in the source, how it was read"></label>
        <button type="button" class="ghost rm" aria-label="Remove this property">Remove</button>
      </fieldset>`;
    };
    const props = Object.entries(m?.properties ?? { density: undefined as unknown as MatProperty });
    host.scrollTop = 0;
    host.innerHTML = `<form id="matForm" novalidate>
      <h3>${editing ? `Edit ${esc(m!.name)}` : "Add a material"}</h3>
      <p class="sub">Every value needs a source. A single value counts from −40 to 40 °C; give a curve for anything hotter.</p>
      <div class="grid2">
        <label>Name<input type="text" id="fName" value="${esc(m?.name ?? "")}" required></label>
        <label>Id<input type="text" id="fId" value="${esc(m?.id ?? "")}" ${editing ? "readonly" : ""} placeholder="lower-case-with-hyphens"></label>
        <label>Category<input type="text" id="fCat" list="matCats" value="${esc(m?.category ?? "")}"></label>
        <datalist id="matCats">${s.categories.map((c) => `<option value="${esc(c)}">`).join("")}</datalist>
        <label class="wide">What it is and what it is for<input type="text" id="fDesc" value="${esc(m?.description ?? "")}"></label>
      </div>
      <h4>Sources</h4><div id="fSources">${srcKeys.map((k) => sourceRow(k, m?.sources[k])).join("")}</div>
      <button type="button" class="ghost" id="addSrc">Add a source</button>
      <h4>Properties</h4><div id="fProps">${props.map(([k, p]) => propRow(k, p)).join("")}</div>
      <button type="button" class="ghost" id="addProp">Add a property</button>
      <p class="form-error" id="fErr" role="alert" hidden></p>
      <div class="row-actions"><button type="submit" class="primary">${editing ? "Save changes" : "Add to my materials"}</button>
        <button type="button" class="ghost" id="fCancel">Cancel</button></div>
    </form>`;
    const form = host.querySelector("#matForm") as HTMLFormElement;
    const name = form.querySelector("#fName") as HTMLInputElement;
    const id = form.querySelector("#fId") as HTMLInputElement;
    if (!editing && !m) {
      name.addEventListener("input", () => {
        id.value = name.value.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
      });
    }
    const wireProp = (fs: HTMLElement) => {
      fs.querySelector(".rm")!.addEventListener("click", () => fs.remove());
      fs.querySelector(".pk")!.addEventListener("change", (e) => {
        const k = (e.target as HTMLSelectElement).value;
        fs.querySelector(".pu")!.textContent = disp(k, s.properties.find((x) => x.name === k)?.unit ?? "1").unit;
      });
    };
    form.querySelectorAll<HTMLElement>(".prop-row").forEach(wireProp);
    form.querySelector("#addProp")!.addEventListener("click", () => {
      const used = new Set([...form.querySelectorAll<HTMLSelectElement>(".pk")].map((x) => x.value));
      const next = s.properties.find((x) => !used.has(x.name))?.name ?? "density";
      form.querySelector("#fProps")!.insertAdjacentHTML("beforeend", propRow(next));
      wireProp(form.querySelector<HTMLElement>("#fProps .prop-row:last-child")!);
    });
    form.querySelector("#addSrc")!.addEventListener("click", () => {
      const n = form.querySelectorAll(".src-row").length + 1;
      form.querySelector("#fSources")!.insertAdjacentHTML("beforeend", sourceRow(`src${n}`));
    });
    form.querySelector("#fCancel")!.addEventListener("click", () => this.show(this.current));
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      const err = form.querySelector("#fErr") as HTMLElement;
      const built = this.collect(form);
      if (typeof built === "string") {
        err.textContent = built;
        err.hidden = false;
        return;
      }
      const lib = await this.call<LibEntry[]>("save_material", { material: built, replace: editing });
      if (lib) this.updated(lib, built.id, editing ? `Saved ${built.name}.` : `Added ${built.name} to your materials.`);
    });
  }

  /** The form as a material in SI units, or what is wrong with it. */
  private collect(form: HTMLFormElement): Material | string {
    const s = this.schema!;
    const v = (sel: string) => (form.querySelector(sel) as HTMLInputElement).value.trim();
    const m: Material = { id: v("#fId"), name: v("#fName"), category: v("#fCat").toLowerCase(), sources: {}, properties: {} };
    if (v("#fDesc")) m.description = v("#fDesc");
    if (!m.name) return "Give the material a name.";
    if (!m.category) return "Give it a category, such as composite, metal or plastic.";
    for (const fs of form.querySelectorAll<HTMLElement>(".src-row")) {
      const q = (c: string) => (fs.querySelector(c) as HTMLInputElement).value.trim();
      if (!q(".sk")) return "Every source needs a short name.";
      m.sources[q(".sk")] = { title: q(".st"), ...(q(".su") ? { url: q(".su") } : {}), ...(q(".sa") ? { accessed: q(".sa") } : {}) };
    }
    for (const fs of form.querySelectorAll<HTMLElement>(".prop-row")) {
      const q = (c: string) => (fs.querySelector(c) as HTMLInputElement).value.trim();
      const k = q(".pk");
      const unit = s.properties.find((x) => x.name === k)!.unit;
      const dd = disp(k, unit);
      const label = LABEL[k] ?? k;
      if (m.properties[k]) return `${label} is listed twice.`;
      const p: MatProperty = { unit, source: q(".ps") };
      if (q(".pb") !== "typical") p.basis = q(".pb");
      if (q(".pn")) p.note = q(".pn");
      if (q(".pc")) {
        const pts = q(".pc").split(",").map((x) => x.split(":").map((y) => Number(y.trim())));
        if (pts.some((x) => x.length !== 2 || !x.every(Number.isFinite))) return `${label}: write the curve as °C: value pairs, like 20: 280, 100: 210.`;
        p.curve = pts.map(([t, val]) => [t + 273.15, val / dd.k]);
      } else {
        const val = Number(q(".pv"));
        if (q(".pv") === "" || !Number.isFinite(val)) return `${label}: give a value or a curve.`;
        p.value = val / dd.k;
      }
      m.properties[k] = p;
    }
    return m;
  }
}
