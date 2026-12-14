// Paint and decal: a part's colour, gloss and an image on its surface,
// stored as OpenRocket stores them so the file looks the same there.

import type { Appearance, Decal, PartInfo } from "./types";

const PAINTABLE = new Set(["nosecone", "bodytube", "transition", "trapezoidfinset", "ellipticalfinset", "freeformfinset", "tubefinset", "launchlug", "railbutton"]);
const DECALS = new Set(["nosecone", "bodytube", "transition", "trapezoidfinset", "ellipticalfinset", "freeformfinset"]);
const EDGES: [Decal["edge"], string][] = [
  ["STICKER", "Once, as a sticker"],
  ["REPEAT", "Repeated"],
  ["MIRROR", "Repeated, mirrored"],
  ["CLAMP", "Stretched to the edges"],
];

const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
const hex = (a: Appearance) => "#" + a.paint.slice(0, 3).map((v) => v.toString(16).padStart(2, "0")).join("");
const num = (v: number) => +v.toFixed(3);

export const paintable = (p: PartInfo) => PAINTABLE.has(p.kind);

export function paintSection(p: PartInfo, a: Appearance | undefined): string {
  if (!paintable(p)) return "";
  const d = a?.decal;
  const decal = !DECALS.has(p.kind)
    ? ""
    : d
      ? `<div class="build-row decal-row"><span class="sub small">Decal <b>${esc(d.image.split("/").pop() ?? d.image)}</b></span>
          <button id="decalChange" class="ghost">Change…</button><button id="decalRemove" class="ghost">Remove</button></div>
        <div class="fields decal-fields">
          <label for="dEdge">Shown</label><select id="dEdge">${EDGES.map(([k, v]) => `<option value="${k}" ${k === d.edge ? "selected" : ""}>${v}</option>`).join("")}</select>
          <label for="dSx">Size round</label><div class="unit-input"><input id="dSx" data-k="scale" data-i="0" type="number" step="0.1" value="${num(1 / d.scale[0])}" title="Times round the part the image spans: 1 is once all the way round"><span>× round</span></div>
          <label for="dSy">Size along</label><div class="unit-input"><input id="dSy" data-k="scale" data-i="1" type="number" step="0.05" value="${num(1 / d.scale[1])}" title="Share of the part's length the image spans: 1 is its whole length"><span>× length</span></div>
          <label for="dOx">Turn round</label><div class="unit-input"><input id="dOx" data-k="offset" data-i="0" type="number" step="0.05" value="${num(-d.offset[0])}" title="Turns the image round the part, as a share of a full turn"><span>turn</span></div>
          <label for="dOy">Move along</label><div class="unit-input"><input id="dOy" data-k="offset" data-i="1" type="number" step="0.05" value="${num(-d.offset[1])}" title="Moves the image back along the part, as a share of its length (0 is the front end)"><span>× length</span></div>
          <label for="dRot">Rotation</label><div class="unit-input"><input id="dRot" data-k="rotation" type="number" step="5" value="${num((d.rotation * 180) / Math.PI)}"><span>°</span></div>
        </div>`
      : `<div class="build-row"><span class="sub small">An image wrapped on the part: a logo, stripes, roll pattern.</span><button id="decalAdd" class="ghost">Add a decal image…</button></div>`;
  return `<h3>Paint</h3><div class="fields paint-fields">
      <label for="pColor">Colour</label><div class="paint-pick"><input id="pColor" type="color" value="${a ? hex(a) : "#ffffff"}"><span>${a ? hex(a).toUpperCase() : "Bare material"}</span>${a ? `<button class="link" id="pBare">Bare</button>` : ""}</div>
      <label for="pShine">Finish</label><div class="paint-shine"><span>Matte</span><input id="pShine" type="range" min="0" max="1" step="0.05" value="${a?.shine ?? 0.3}"><span>Gloss</span></div>
    </div>${decal}<p class="sub small">Paint and decals show on the 3D model and open the same in OpenRocket. They add no mass.</p>`;
}

/** Wires the section; `set` stores an appearance (null: bare material),
 * `addDecal` asks for an image file and puts it on the part. */
export function wirePaint(p: PartInfo, a: Appearance | undefined, set: (a: Appearance | null) => void, addDecal: () => void) {
  if (!paintable(p)) return;
  const base = (): Appearance => a ?? { paint: [255, 255, 255, 255], shine: 0.3 };
  const color = document.getElementById("pColor") as HTMLInputElement | null;
  color?.addEventListener("change", () => {
    const v = color.value;
    const rgb = [1, 3, 5].map((i) => parseInt(v.slice(i, i + 2), 16));
    set({ ...base(), paint: [rgb[0], rgb[1], rgb[2], base().paint[3]] });
  });
  const shine = document.getElementById("pShine") as HTMLInputElement | null;
  shine?.addEventListener("change", () => set({ ...base(), shine: Number(shine.value) }));
  document.getElementById("pBare")?.addEventListener("click", () => set(a?.decal ? { ...base(), paint: [255, 255, 255, 255] } : null));
  document.getElementById("decalAdd")?.addEventListener("click", addDecal);
  document.getElementById("decalChange")?.addEventListener("click", addDecal);
  document.getElementById("decalRemove")?.addEventListener("click", () => {
    const { decal: _gone, ...rest } = base();
    set(rest);
  });
  const d = a?.decal;
  if (!d) return;
  const edge = document.getElementById("dEdge") as HTMLSelectElement | null;
  edge?.addEventListener("change", () => set({ ...base(), decal: { ...d, edge: edge.value as Decal["edge"] } }));
  for (const input of document.querySelectorAll<HTMLInputElement>(".decal-fields input[data-k]")) {
    input.addEventListener("change", () => {
      const v = Number(input.value);
      if (!Number.isFinite(v)) return;
      const next: Decal = { ...d, scale: [...d.scale], offset: [...d.offset] };
      const i = Number(input.dataset.i);
      // Shown as sizes and moves; stored as OpenRocket's texture scale and offset.
      if (input.dataset.k === "scale") {
        if (v <= 0) return;
        next.scale[i] = 1 / v;
      } else if (input.dataset.k === "offset") next.offset[i] = -v;
      else next.rotation = (v * Math.PI) / 180;
      set({ ...base(), decal: next });
    });
  }
}
