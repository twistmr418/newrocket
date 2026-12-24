import * as THREE from "three";
import type { Geometry, GeoPart } from "../types";

/**
 * The paint a design flies in when its designer gave it none: white, with an
 * orange nose, a black and white roll pattern and lettering, drawn to fit the
 * rocket's own tubes. It is only paint: joints, parachute sizes and the motor's
 * name come from the design, and nothing is added to the model.
 */
export interface Livery {
  map: THREE.CanvasTexture;
  /** From here back the airframe is bare carbon, m from the nose. */
  carbon: number;
  /** Fins are black with an orange tip from this radius out, m. */
  tip: number;
}

const WHITE = "#e4e3de";
const ORANGE = "#e84a14";
const BLACK = "#121315";

/** Whether the design has a paint scheme of its own. */
export const painted = (geo: Geometry) => geo.parts.some((p) => p.shape === "body" && p.appearance);

export function makeLivery(geo: Geometry, width: number): Livery {
  const L = geo.length;
  const round = 2 * Math.PI * geo.max_radius;
  const cv = document.createElement("canvas");
  cv.width = width;
  cv.height = THREE.MathUtils.clamp(2 ** Math.round(Math.log2((width * round) / L)), width / 16, 1024);
  const x = cv.getContext("2d")!;
  // Drawn in metres: along the rocket from the nose, then round it.
  x.scale(cv.width / L, cv.height / round);
  const fill = (a: number, b: number, c: string, y = 0, h = round) => {
    x.fillStyle = c;
    x.fillRect(a, y, b - a, h);
  };
  // The lettering's own font may still be on its way: draw again once it is here.
  const fonts = [600, 700, 800].map((k) => `${k} 100px Archivo`);
  if (typeof document !== "undefined" && !fonts.every((f) => document.fonts.check(f)))
    void Promise.all(fonts.map((f) => document.fonts.load(f))).then(() => {
      draw();
      map.needsUpdate = true;
    });
  const body = geo.parts.filter((p) => p.shape === "body" && !p.offsets).sort((a, b) => a.x - b.x);
  const nose = body.find((p) => p.kind === "nosecone");
  const noseEnd = nose ? nose.x + nose.length : 0;
  const fins = geo.parts.filter((p) => p.shape === "fins" && !p.offsets);
  const root = fins.length ? Math.min(...fins.map((p) => p.x)) : L;
  const carbon = Math.max(noseEnd + (L - noseEnd) * 0.55, root - round * 0.16);
  const line = round * 0.022;

  const draw = () => {
    fill(0, L, WHITE);
    if (nose) {
      fill(0, nose.x + nose.length * 0.925, ORANGE);
      fill(nose.x + nose.length * 0.94, noseEnd, BLACK);
    }
    const clear = carbon - noseEnd;
    const at = (k: number) => noseEnd + clear * k;
    // The roll pattern: how fast it flickers shows how fast the rocket spins.
    const [a, b] = [at(0.341), at(0.464)];
    for (let i = 0; i < 4; i++) for (const k of [0, 1]) if ((i + k) % 2 === 0) fill(k ? (a + b) / 2 : a, k ? b : (a + b) / 2, BLACK, (i * round) / 4, round / 4);
    fill(a - line, a, ORANGE);
    fill(b, b + line, ORANGE);
    // A band ahead of the motor.
    fill(at(0.709), at(0.748), BLACK);
    fill(at(0.748), at(0.752), ORANGE);
    fill(carbon - line * 1.2, carbon, ORANGE);
    fill(carbon, L, BLACK);

    // Lettering reads from the nose back, twice round. `size` is the height of a capital.
    const text = (s: string, from: number, room: number, y: number, size: number, weight: number, colour: string, gap = 0.04): number => {
      x.save();
      // Canvas text needs sizes in whole pixels, so it is set large and scaled down.
      x.font = `${weight} 100px Archivo`;
      let w = 0;
      for (const c of s) w += x.measureText(c).width + 100 * gap;
      const k = Math.min(size / 70, room / w);
      x.translate(from, y);
      x.scale(k, k);
      x.fillStyle = colour;
      x.textBaseline = "alphabetic";
      // Leaning, as race lettering does.
      x.transform(1, 0, -0.2, 1, 0, 0);
      let at = 0;
      for (const c of s) {
        x.fillText(c, at, 35);
        at += x.measureText(c).width + 100 * gap;
      }
      x.restore();
      return w * k;
    };
    const chutes = geo.parts.filter((p) => p.kind === "parachute" && p.canopy_radius && !p.offsets).sort((p, q) => p.x - q.x);
    const motor = (geo.motors[0]?.name ?? "").split(/\s+/).pop() ?? "";
    for (const mid of [0.125, 0.625]) {
      const y = round * mid;
      const small = round * 0.024;
      text("NEWROCKET", at(0.022), clear * 0.29, y, round * 0.165, 800, BLACK);
      text("NR", at(0.51), clear * 0.17, y, round * 0.13, 800, ORANGE);
      if (motor) text(motor.toUpperCase(), at(0.79), clear * 0.19, y, round * 0.078, 700, BLACK);
      chutes.slice(0, 3).forEach((p) => {
        const tube = holder(geo, p);
        const from = Math.max(at(0.024), (tube?.x ?? p.x) + round * 0.06);
        // Clear of the bands and of the name above it.
        const start = from > a - line * 4 && from < b + line * 4 ? b + line * 5 : from;
        text(`PARACHUTE ${(2 * p.canopy_radius!).toFixed(2)} m`, start, clear * 0.2, y + round * 0.145, small, 600, BLACK, 0.1);
      });
    }

    // Joints, darkened by handling, and a little dust and soot towards the motor.
    for (const p of body) {
      if (p.x < 1e-4) continue;
      const g = x.createLinearGradient(p.x - round * 0.09, 0, p.x + round * 0.09, 0);
      g.addColorStop(0, "rgba(30,28,26,0)");
      g.addColorStop(0.5, "rgba(30,28,26,.16)");
      g.addColorStop(1, "rgba(30,28,26,0)");
      x.fillStyle = g;
      x.fillRect(p.x - round * 0.09, 0, round * 0.18, round);
      fill(p.x - 0.0004, p.x + 0.0004, "rgba(12,12,14,.8)");
    }
    const g = x.createLinearGradient(at(0.45), 0, L, 0);
    g.addColorStop(0, "rgba(150,128,104,0)");
    g.addColorStop(1, "rgba(150,128,104,.10)");
    x.fillStyle = g;
    x.fillRect(at(0.45), 0, L, round);
  };
  draw();
  const map = new THREE.CanvasTexture(cv);
  map.colorSpace = THREE.SRGBColorSpace;
  map.flipY = false;
  map.wrapT = THREE.RepeatWrapping;
  map.anisotropy = 8;
  const reach = Math.max(...fins.map((p) => (p.root_radius ?? geo.max_radius) + Math.max(...(p.outline ?? [[0, 0]]).map((o) => o[1]))), geo.max_radius);
  return { map, carbon, tip: reach - (reach - geo.max_radius) * 0.2 };
}

/** The tube a parachute is packed in. */
function holder(geo: Geometry, p: GeoPart): GeoPart | undefined {
  let q = geo.parts.find((o) => o.index === p.parent);
  while (q && q.shape !== "body") q = geo.parts.find((o) => o.index === q!.parent);
  return q;
}
