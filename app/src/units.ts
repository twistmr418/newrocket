// Units the app shows: metric (mm, m, g, °C) or imperial (in, ft, oz, °F).
// Values stay SI everywhere else; only what is shown and typed changes.

export type UnitSystem = "metric" | "imperial";

const KEY = "nr.units";
let system: UnitSystem = (() => {
  try {
    return localStorage.getItem(KEY) === "imperial" ? "imperial" : "metric";
  } catch {
    return "metric";
  }
})();

export function unitSystem(): UnitSystem {
  return system;
}

export function setUnitSystem(s: UnitSystem) {
  system = s;
  try {
    localStorage.setItem(KEY, s);
  } catch {
    /* private mode */
  }
}

const imperial = () => system === "imperial";
const IN = 39.37007874;
const FT = 3.280839895;
const OZ = 35.27396195;
const LB = 2.204622622;

/** Part sizes: mm or inches. */
export const len = {
  unit: () => (imperial() ? "in" : "mm"),
  /** Number only, in the shown unit. */
  num: (m: number) => (imperial() ? (m * IN).toFixed(Math.abs(m * IN) < 10 ? 2 : 1) : (m * 1000).toFixed(Math.abs(m) < 0.1 ? 1 : 0)),
  /** Value for a typed field, and back to metres. */
  input: (m: number) => (imperial() ? +(m * IN).toFixed(3) : +(m * 1000).toFixed(m < 0.01 ? 2 : 1)),
  fromInput: (v: number) => (imperial() ? v / IN : v / 1000),
  step: () => (imperial() ? "0.01" : "0.1"),
};

/** Altitudes and distances: m or ft. */
export const dist = {
  unit: () => (imperial() ? "ft" : "m"),
  num: (m: number, digits = 0) => (imperial() ? m * FT : m).toFixed(digits),
  input: (m: number) => +(imperial() ? m * FT : m).toFixed(2),
  fromInput: (v: number) => (imperial() ? v / FT : v),
};

/** Speeds: m/s or ft/s. */
export const speed = {
  unit: () => (imperial() ? "ft/s" : "m/s"),
  num: (v: number, digits = 0) => (imperial() ? v * FT : v).toFixed(digits),
  input: (v: number) => +(imperial() ? v * FT : v).toFixed(2),
  fromInput: (v: number) => (imperial() ? v / FT : v),
};

/** Temperatures from kelvin: °C or °F. */
export const temp = {
  unit: () => (imperial() ? "°F" : "°C"),
  num: (k: number) => (imperial() ? ((k - 273.15) * 9) / 5 + 32 : k - 273.15).toFixed(0),
  input: (k: number) => +(imperial() ? ((k - 273.15) * 9) / 5 + 32 : k - 273.15).toFixed(1),
  fromInput: (v: number) => (imperial() ? ((v - 32) * 5) / 9 + 273.15 : v + 273.15),
};

/** Masses from kg, with their unit: g/kg or oz/lb. */
export function massText(kg: number): string {
  if (imperial()) return kg * LB < 1 ? `${(kg * OZ).toFixed(kg * OZ < 10 ? 1 : 0)} oz` : `${(kg * LB).toFixed(2)} lb`;
  return kg < 1 ? `${(kg * 1000).toFixed(0)} g` : `${kg.toFixed(2)} kg`;
}

/** Small masses typed in fields: g or oz. */
export const smallMass = {
  unit: () => (imperial() ? "oz" : "g"),
  input: (kg: number) => +(imperial() ? kg * OZ : kg * 1000).toFixed(kg < 0.01 ? 2 : 1),
  fromInput: (v: number) => (imperial() ? v / OZ : v / 1000),
};

/** Pressures from Pa: kPa or psi. */
export const pressure = {
  unit: () => (imperial() ? "psi" : "kPa"),
  num: (pa: number, digits = 1) => (imperial() ? pa / 6894.757 : pa / 1000).toFixed(digits),
};

/** Stresses from Pa: MPa or psi. */
export const stress = {
  unit: () => (imperial() ? "psi" : "MPa"),
  from: (pa: number) => (imperial() ? pa / 6894.757 : pa / 1e6),
};

/** Heat flux from W/m²: kW/m² or BTU/(ft²·s). */
export const flux = {
  unit: () => (imperial() ? "BTU/ft²s" : "kW/m²"),
  from: (w: number) => (imperial() ? w / 11356.5 : w / 1000),
};
