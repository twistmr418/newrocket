import * as THREE from "three";

/** A colour ramp: stops from 0 to 1, sampled linearly in sRGB. */
export type Ramp = [number, string][];

/**
 * Heat: the "ironbow" look of a thermal camera, dark violet through red
 * and orange to near white. Perceptually ordered (inferno stops), so a
 * hotter part always reads brighter.
 */
export const HEAT: Ramp = [
  [0.0, "#1b0c41"],
  [0.2, "#4a0c6b"],
  [0.4, "#a52c60"],
  [0.6, "#ed6925"],
  [0.8, "#fbb61a"],
  [1.0, "#fcffa4"],
];

/**
 * Stress: share of the allowable stress ÷ FS on a log scale (see
 * stressPosition), deep blue at 1 % through teal and amber to red at the limit.
 * A hobby rocket's parts mostly sit at a few per cent, so a linear scale
 * left them all near white.
 */
export const STRESS: Ramp = [
  [0.0, "#24408a"],
  [0.35, "#2f8fa6"],
  [0.6, "#8cc084"],
  [0.8, "#eab33b"],
  [1.0, "#dc3c3d"],
];

/** Turbo (Google Research, 2019): the engineer's blue-to-red scale, evened out so equal steps look equal. */
export const TURBO: Ramp = [
  [0.0, "#30123b"], [0.071, "#4145ab"], [0.143, "#4675ed"], [0.214, "#39a2fc"], [0.286, "#1bcfd4"], [0.357, "#24eca6"], [0.429, "#61fc6c"],
  [0.5, "#a4fc3b"], [0.571, "#d1e834"], [0.643, "#f3c63a"], [0.714, "#fe9b2d"], [0.786, "#f36315"], [0.857, "#d93806"], [0.929, "#b11901"], [1.0, "#7a0402"],
];

/** Share of strength shown by the STRESS ramp, on a log scale: 1 % to 100 %. */
export const utilSpan: [number, number] = [0.01, 1];

/**
 * Temperature range the heat ramp spans: the flight's own range, but at
 * least 40 K wide, so a flight that barely warms reads as cool rather than
 * white-hot.
 */
export function heatSpan([lo, hi]: [number, number]): [number, number] {
  return [lo, Math.max(hi, lo + 40)];
}

export const STATUS: Record<string, string> = {
  pass: "#1f9d45",
  marginal: "#d98e04",
  fail: "#d62f30",
  no_data: "#8a8f9c",
  nodata: "#8a8f9c",
};

const cache = new Map<string, THREE.Color>();
function col(hex: string): THREE.Color {
  let c = cache.get(hex);
  if (!c) {
    c = new THREE.Color(hex);
    cache.set(hex, c);
  }
  return c;
}

/** Colour at `t` (clamped to 0..1) into `out`. */
export function sample(ramp: Ramp, t: number, out = new THREE.Color()): THREE.Color {
  const v = Math.min(1, Math.max(0, Number.isFinite(t) ? t : 0));
  for (let i = 1; i < ramp.length; i++) {
    const [t1, c1] = ramp[i];
    if (v <= t1) {
      const [t0, c0] = ramp[i - 1];
      return out.copy(col(c0)).lerp(col(c1), (v - t0) / (t1 - t0 || 1));
    }
  }
  return out.copy(col(ramp[ramp.length - 1][1]));
}

/** CSS linear-gradient for a legend. */
export function css(ramp: Ramp, angle = "90deg", bands = 0): string {
  if (!bands) return `linear-gradient(${angle}, ${ramp.map(([t, c]) => `${c} ${t * 100}%`).join(", ")})`;
  const stops = Array.from({ length: bands }, (_, k) => {
    const c = `#${sample(ramp, (k + 0.5) / bands).getHexString()}`;
    return `${c} ${(k / bands) * 100}% ${((k + 1) / bands) * 100}%`;
  });
  return `linear-gradient(${angle}, ${stops.join(", ")})`;
}
