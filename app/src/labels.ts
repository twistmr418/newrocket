import * as THREE from "three";
import type { Stage } from "./stage";

interface Name {
  el: HTMLButtonElement;
  line: SVGLineElement;
  w: number;
}

/** Names beside the parts while the rocket is taken apart, with a line back to where each one sits. */
export class PartNames {
  private layer = document.createElement("div");
  private svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  private names = new Map<string, Name>();
  onPick: (index: number) => void = () => {};

  constructor(
    private stage: Stage,
    host: HTMLElement,
    private nameOf: (index: number | null) => string,
  ) {
    this.layer.className = "names";
    this.layer.append(this.svg);
    host.append(this.layer);
  }

  private name(key: string, index: number | null): Name {
    let n = this.names.get(key);
    if (!n) {
      const el = document.createElement("button");
      el.innerHTML = this.nameOf(index);
      if (index == null) el.disabled = true;
      else el.addEventListener("click", () => this.onPick(index));
      const line = document.createElementNS("http://www.w3.org/2000/svg", "line");
      this.svg.append(line);
      this.layer.append(el);
      n = { el, line, w: el.offsetWidth };
      this.names.set(key, n);
    }
    return n;
  }

  /** Forget the names: another design, or a part was renamed. */
  clear() {
    for (const n of this.names.values()) {
      n.el.remove();
      n.line.remove();
    }
    this.names.clear();
  }

  /** After each frame. */
  layout(selected: number | null) {
    const r = this.stage.rocket;
    const shown = r ? THREE.MathUtils.smoothstep(r.apart, 0.72, 1) : 0;
    this.layer.style.opacity = String(shown);
    this.layer.hidden = shown === 0;
    if (!r || shown === 0) return;
    const m = r.group.matrixWorld;
    const p = new THREE.Vector3();
    const flat = (v: THREE.Vector3) => this.stage.toScreen(p.copy(v).applyMatrix4(m));
    const items: { n: Name; x: number; top: number; bottom: number; left: number; right: number; from: { x: number; y: number } | null; index: number | null; under: boolean }[] = [];
    const used = new Set<string>();
    r.laidOut().forEach((part, i) => {
      const key = part.index == null ? `m${i}` : String(part.index);
      let [x0, x1, y0, y1] = [Infinity, -Infinity, Infinity, -Infinity];
      for (let c = 0; c < 8; c++) {
        const s = flat(new THREE.Vector3(c & 1 ? part.box.max.x : part.box.min.x, c & 2 ? part.box.max.y : part.box.min.y, c & 4 ? part.box.max.z : part.box.min.z));
        if (!s) return;
        x0 = Math.min(x0, s.x);
        x1 = Math.max(x1, s.x);
        y0 = Math.min(y0, s.y);
        y1 = Math.max(y1, s.y);
      }
      used.add(key);
      items.push({ n: this.name(key, part.index), x: (x0 + x1) / 2, top: y0, bottom: y1, left: x0, right: x1, from: part.from ? flat(part.from) : null, index: part.index, under: part.from != null });
    });
    // Names keep clear of each other and of the parts themselves.
    const boxes = items.map((i): [number, number, number, number] => [i.left, i.top + 2, i.right, i.bottom - 2]);
    const clear = (x: number, y: number, w: number) => boxes.every(([a, b, c, d]) => x + w < a || x > c || y + 15 < b || y > d);
    items.sort((a, b) => Number(b.index === selected) - Number(a.index === selected) || a.x - b.x);
    for (const it of items) {
      const w = it.n.w || (it.n.w = it.n.el.offsetWidth);
      const x = it.x - w / 2;
      // The airframe's names go above it, the rest below; a second line when the first is taken.
      const tries = it.under ? [3, 18, 33, 48].map((d) => it.bottom + d) : [17, 32, 47, 62].map((d) => it.top - d);
      const y = tries.find((v) => clear(x, v, w));
      const on = y != null;
      it.n.el.style.visibility = on ? "" : "hidden";
      it.n.el.classList.toggle("on", it.index != null && it.index === selected);
      if (on) {
        boxes.push([x - 4, y, x + w + 4, y + 15]);
        it.n.el.style.transform = `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px)`;
      }
      it.n.line.style.display = it.from ? "" : "none";
      if (it.from) for (const [k, v] of [["x1", it.from.x], ["y1", it.from.y], ["x2", it.x], ["y2", it.top]] as const) it.n.line.setAttribute(k, v.toFixed(1));
    }
    for (const [k, n] of this.names) {
      if (used.has(k)) continue;
      n.el.style.visibility = "hidden";
      n.line.style.display = "none";
    }
  }
}
