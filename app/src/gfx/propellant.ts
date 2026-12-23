// What a motor's flame and smoke usually look like, from the propellant its
// maker names in the designation. For the picture only: thrust and burn time
// always come from the motor's own data.

export interface Burn {
  /** Hot core, body and tail of the flame, linear light. */
  core: [number, number, number];
  mid: [number, number, number];
  tail: [number, number, number];
  smoke: [number, number, number];
  /** How much smoke, 1 for a typical white-smoke composite. */
  amount: number;
  /** Burning titanium: showers of sparks. */
  sparks: number;
  /** Visible flame, relative to a typical composite of the same thrust. */
  length: number;
}

const WHITE: Burn = { core: [1, 0.86, 0.62], mid: [1, 0.62, 0.26], tail: [1, 0.34, 0.08], smoke: [0.86, 0.86, 0.87], amount: 1, sparks: 0, length: 1 };
const BURNS = {
  white: WHITE,
  blue: { ...WHITE, core: [0.80, 0.86, 1], mid: [0.55, 0.52, 1], tail: [0.62, 0.36, 0.72], smoke: [0.80, 0.81, 0.84], amount: 0.28, length: 0.8 },
  red: { ...WHITE, core: [1, 0.62, 0.50], mid: [1, 0.20, 0.10], tail: [1, 0.09, 0.05], smoke: [0.82, 0.80, 0.80], amount: 0.45 },
  green: { ...WHITE, core: [0.86, 1, 0.66], mid: [0.42, 1, 0.24], tail: [0.30, 0.86, 0.20], smoke: [0.80, 0.83, 0.79], amount: 0.45 },
  bright: { ...WHITE, core: [1, 0.92, 0.76], mid: [1, 0.74, 0.40], tail: [1, 0.46, 0.14], smoke: [0.84, 0.84, 0.85], amount: 0.85, length: 1.2 },
  black: { ...WHITE, core: [1, 0.72, 0.40], mid: [1, 0.44, 0.13], tail: [0.86, 0.20, 0.04], smoke: [0.075, 0.072, 0.070], amount: 1.1, length: 0.7 },
  sparky: { ...WHITE, core: [1, 0.86, 0.60], mid: [1, 0.64, 0.24], tail: [1, 0.40, 0.09], smoke: [0.30, 0.29, 0.28], amount: 1, sparks: 1, length: 1.1 },
  powder: { ...WHITE, core: [1, 0.80, 0.46], mid: [1, 0.55, 0.18], tail: [1, 0.32, 0.07], smoke: [0.80, 0.80, 0.79], amount: 0.9, sparks: 0.12, length: 0.55 },
} satisfies Record<string, Burn>;

export function burnFor(name: string): Burn {
  const n = name.toLowerCase();
  if (/skid|dark ?matter|metalstorm|spark/.test(n)) return BURNS.sparky;
  if (/smok(e)?y|black ?jack/.test(n)) return BURNS.black;
  if (/blue/.test(n)) return BURNS.blue;
  if (/red|pink/.test(n)) return BURNS.red;
  if (/green|mojave/.test(n)) return BURNS.green;
  if (/white|classic/.test(n)) return BURNS.white;
  if (/vmax|v-max|warp/.test(n)) return BURNS.bright;
  if (/estes|quest|klima|black powder/.test(n)) return BURNS.powder;
  // AeroTech's letters: H999N, J350W, K550W, I211W...
  const m = /\b[a-o]\d+([a-z]{1,2})\b/i.exec(name);
  switch (m?.[1].toUpperCase()) {
    case "T": case "ST": return BURNS.blue;
    case "R": return BURNS.red;
    case "G": return BURNS.green;
    case "N": return BURNS.bright;
    case "J": case "FJ": return BURNS.black;
    case "DM": case "SK": return BURNS.sparky;
    default: return BURNS.white;
  }
}
