// Parts catalogue: manufacturers' parts from OpenRocket's presets, closest
// in size to the part first. Picking one sets its sizes, shape, material
// and weighed mass.

import { len, massText } from "./units";

export interface CatalogueItem {
  index: number;
  kind: string;
  manufacturer: string;
  part_number: string;
  description: string;
  material: string | null;
  diameter: number | null;
  inside_diameter: number | null;
  length: number | null;
  mass: number | null;
}
export interface CatalogueReply {
  kind: string;
  size: number | null;
  total: number;
  items: CatalogueItem[];
}

export const CATALOGUE_KINDS = new Set(["bodytube", "innertube", "tubecoupler", "nosecone", "transition", "centeringring", "bulkhead", "engineblock", "launchlug", "parachute", "streamer"]);

const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

export function openCatalogue(
  d: HTMLDialogElement,
  partName: string,
  search: (query: string) => Promise<CatalogueReply | null>,
  use: (item: CatalogueItem) => Promise<void>,
) {
  d.innerHTML = `<form method="dialog" class="mp-head">
      <h2>Parts catalogue</h2>
      <p class="sub small">Manufacturers' parts for ${esc(partName)}, closest in size first. Picking one sets its sizes, shape, material and the maker's weighed mass.</p>
      <div class="mp-search"><input id="catQ" type="search" placeholder="Maker, part number or description: LOC 3.0, BT-50…" aria-label="Search the catalogue" autocomplete="off"></div>
    </form>
    <p class="sub small cat-count" id="catCount"></p>
    <ul class="mp-list cat-list" id="catList"></ul>
    <div class="step-actions"><span class="sub small">From OpenRocket's component presets (GPL). Check a part against the maker's sheet before building to it.</span><span class="spacer"></span><button class="ghost" id="catDone">Close</button></div>`;
  const q = d.querySelector<HTMLInputElement>("#catQ")!;
  const list = d.querySelector<HTMLUListElement>("#catList")!;
  const count = d.querySelector<HTMLParagraphElement>("#catCount")!;
  let seq = 0;
  const run = async () => {
    const mine = ++seq;
    const r = await search(q.value);
    if (!r || mine !== seq) return;
    count.textContent = r.total === 0 ? "No catalogue parts match. Try fewer words." : r.total > r.items.length ? `Showing the ${r.items.length} closest of ${r.total}.` : `${r.total} part${r.total > 1 ? "s" : ""}.`;
    list.innerHTML = r.items
      .map((it, i) => {
        const facts = [
          it.diameter != null ? `${len.num(it.diameter)} ${len.unit()} ${it.kind === "parachute" ? "canopy" : "across"}` : null,
          it.inside_diameter != null ? `${len.num(it.inside_diameter)} ${len.unit()} inside` : null,
          it.length != null ? `${len.num(it.length)} ${len.unit()} long` : null,
          it.mass != null ? massText(it.mass) : null,
          it.material,
        ].filter(Boolean);
        const close = r.size != null && it.diameter != null && Math.abs(it.diameter - r.size) / r.size < 0.02;
        return `<li><div class="mp-name"><b>${esc(it.part_number || it.description)}</b><span>${esc(it.manufacturer)}</span></div>
          <p>${[it.description.replace(/[.\s]+$/, ""), facts.map((f) => esc(String(f))).join(", ")].filter(Boolean).map((t, k) => (k ? t : esc(t))).join(". ")}.${close ? " <em>Same size as now.</em>" : ""}</p>
          <div class="mp-use"><button class="primary" data-i="${i}">Use</button></div></li>`;
      })
      .join("");
    for (const b of list.querySelectorAll<HTMLButtonElement>("button[data-i]")) {
      b.addEventListener("click", async () => {
        b.disabled = true;
        await use(r.items[Number(b.dataset.i)]);
        d.close();
      });
    }
  };
  let timer = 0;
  q.addEventListener("input", () => {
    clearTimeout(timer);
    timer = window.setTimeout(run, 150);
  });
  d.querySelector("#catDone")!.addEventListener("click", () => d.close());
  d.showModal();
  q.focus();
  void run();
}
