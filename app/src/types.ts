/** Shapes of what the Rust side sends (see app/src-tauri/src/main.rs). */

export interface GeoPart {
  index: number;
  id: string;
  name: string;
  kind: string;
  parent: number | null;
  stage: number;
  x: number;
  length: number;
  mass: number;
  material: string | null;
  library_id: string | null;
  shape: "body" | "fins" | "tubefins" | "tube" | "lug" | "ring" | "recovery" | "railbutton" | "other";
  profile?: [number, number][];
  thickness?: number;
  count?: number;
  outline?: [number, number][];
  cant?: number;
  roll?: number;
  cross_section?: string;
  root_radius?: number;
  /** Fin tab through the body wall (m): height, length, front from the root leading edge. */
  tab?: { height: number; length: number; front: number };
  outer_radius?: number;
  inner_radius?: number;
  canopy_radius?: number;
  height?: number;
  /** Sideways offsets (m) of each copy, for parts in pods and boosters. */
  offsets?: [number, number][];
  /** Paint and decal, as OpenRocket stores them. */
  appearance?: Appearance;
}

export interface Decal {
  image: string;
  rotation: number;
  edge: "REPEAT" | "MIRROR" | "CLAMP" | "STICKER";
  center: [number, number];
  offset: [number, number];
  scale: [number, number];
}
export interface Appearance {
  paint: [number, number, number, number];
  shine: number;
  decal?: Decal;
}

export interface GeoMotor {
  mount: number;
  name: string;
  x: number;
  length: number;
  radius: number;
  count: number;
  offsets?: [number, number][];
}

export interface Geometry {
  name: string;
  designer: string | null;
  length: number;
  max_radius: number;
  parts: GeoPart[];
  motors: GeoMotor[];
}

export interface PartInfo {
  index: number;
  id: string;
  name: string;
  kind: string;
  depth: number;
  stage: number;
  material: string | null;
  library_id: string | null;
  properties: [string, string][];
  mass: number;
  position: [string, number] | null;
  motor: string | null;
  /** Motor in this mount for each flight configuration id. */
  motors: Record<string, string>;
  fin_points: [number, number][] | null;
  fin_body_radius: number | null;
  /** A part imported from CAD: [STEP file, CAD axis along the rocket]. */
  step: [string, string] | null;
  /** A parachute's shroud-line material. */
  line_material: string | null;
  mass_covers_inside: boolean;
  cd_covers_inside: boolean;
}

export interface FlightExtension {
  id: string;
  entries: Record<string, string>;
}

export interface SimulationInfo {
  index: number;
  name: string;
  max_mach: number | null;
  apogee: number | null;
  config: string | null;
  has_data: boolean;
  /** In-flight control, as OpenRocket's simulation extensions. */
  extensions: FlightExtension[];
}

export interface Stability {
  mass: number;
  structure_mass: number;
  cg: number;
  cp: number;
  cna: number;
  margin_calibers: number;
  motors: string[];
}

export interface Workspace {
  path: string;
  file_name: string;
  name: string;
  designer: string | null;
  length: number;
  max_diameter: number;
  parts: PartInfo[];
  simulations: SimulationInfo[];
  stability: Stability;
  geometry: Geometry;
  warnings: string[];
  dirty: boolean;
  can_undo: boolean;
  can_redo: boolean;
  editable: boolean;
  untitled: boolean;
  stages: { id: string; name: string; separation: [string, number] | null; parallel: boolean }[];
  hardware: [string, number][];
  launch: LaunchSite;
  default_config: string | null;
}

/** Launch site and rail (SI: m, K, Pa, m/s, degrees). Temperature and pressure null: standard day. */
export interface LaunchSite {
  altitude: number;
  temperature: number | null;
  pressure: number | null;
  wind_speed: number;
  /** Degrees the mean wind blows from, clockwise from north. */
  wind_direction?: number;
  rod_length: number;
  rod_angle: number;
  /** Wind by height: [m above the site, m/s, degrees it blows from]. */
  wind_levels: [number, number, number][];
  /** Gusts: standard deviation over the mean wind speed (0.1 = 10 %). */
  turbulence: number;
}

export interface MotorSearch {
  motors: MotorChoice[];
  /** Why ThrustCurve.org could not be searched, if it could not. */
  offline: string | null;
}

export interface MotorChoice {
  manufacturer: string;
  designation: string;
  common_name: string | null;
  diameter: number;
  length: number;
  total_impulse: number | null;
  average_thrust: number | null;
  burn_time: number | null;
  delays: number[];
  source: string;
}

export interface MaterialInfo {
  id: string;
  name: string;
  category: string;
  description: string | null;
  density: number | null;
  /** Rated breaking load, N. */
  breaking_load?: number | null;
  user?: boolean;
}

export type Status = "pass" | "marginal" | "fail" | "no_data";

export interface Station {
  x: number;
  chord: number;
  span: number | null;
  peak: number;
  history: [number, number][];
  /** Temperature half way through and inside the wall, K, and heat flowing
   * into the surface, W/m², at the times of `history`. */
  mid?: number[];
  inner?: number[];
  flux?: number[];
  /** The station round the body, windward (azimuth 0) to leeward (π). */
  around?: { azimuth: number; peak: number; surface: number[]; mid?: number[]; inner?: number[]; flux?: number[] }[];
}

export interface ScenePart {
  component: number;
  name: string;
  status: Status;
  material: string | null;
  peak_temperature: number | null;
  peak_stress: number | null;
  utilisation: number | null;
  checks: { name: string; status: Status; detail: string }[];
  stations: Station[];
  util_profile: [number, number][];
  /** Peak stress along the part: [x, Pa]. */
  stress_profile?: [number, number][];
  /** Lowest allowable stress the profile is judged against, Pa. */
  allowable?: number | null;
  /** What sets it: a strength of the material, or buckling. */
  allowable_label?: string | null;
  /** Stress through the flight at each section, Pa, compression positive:
   * from the axial load, and the extra from bending on the sheltered side. */
  stress?: { time: number[]; x: number[]; radius: number[]; axial: number[][]; bending: number[][] };
  /** Fin bending stress at the root through the flight, Pa, and its share of that out along the span. */
  fin?: {
    time: number[]; stress: number[]; along: [number, number][];
    /** Tip deflection through the flight, m, and the bent shape as a share of it. */
    bent?: { tip: number[]; along: [number, number][] };
  };
  /** Finite-element stress per element: [x or chord share, angle or span share, Pa]. */
  fe_map?: [number, number, number][];
  fe_allowable?: number | null;
}

export interface SceneData {
  design: string;
  simulation: string;
  max_mach: number;
  status: Status;
  assumptions: string[];
  warnings: string[];
  factor_of_safety: number;
  temperature_range: [number, number];
  peak_range: [number, number];
  /** Largest and smallest heat flux into the skin over the flight, W/m². */
  flux_peak?: number;
  flux_min?: number;
  /** Sideways bending of the airframe through the flight: w[time][x], m. */
  deflection?: { time: number[]; x: number[]; w: number[][]; note?: string } | null;
  flight_end: number;
  parts: ScenePart[];
  /** Results at each moment, as the solver writes them (see fields.ts). */
  fields?: Fields;
}

/** crates/nr-core/src/fields.rs: histories share each block's `time`. */
export interface Fields {
  thermal: {
    component: number;
    time: number[];
    stations: (Layers & { x: number; chord: number; span: number; edge: boolean; label: string; wall: number; around: (Layers & { azimuth: number })[] })[];
  }[];
  structural: {
    time: number[];
    q: number[];
    aoa: number[];
    tubes: { component: number; x: number[]; radius: number[]; wall: number[]; axial: number[][]; bending: number[][]; allowable: number | null; allowable_label: string | null }[];
    fins: {
      component: number; root: (number | null)[]; force: (number | null)[]; span: number[]; share: number[];
      deflection: (number[] | null)[]; deflection_note: string | null; allowable: number | null; allowable_label: string | null;
    }[];
    x: number[];
    axial_force: number[][];
    moment: number[][];
    deflection: (number[] | null)[];
    deflection_note: string | null;
  } | null;
}

/** Temperature at the outer face, half way through and at the inner face, K, and heat into the surface, W/m². */
export interface Layers {
  outer: number[];
  mid: number[];
  inner: number[];
  flux: number[];
}

export interface FlightBranch {
  name: string;
  columns: Partial<Record<
    "time" | "altitude" | "east" | "north" | "zenith" | "azimuth" | "speed" | "mach" | "thrust" | "acceleration" | "aoa" | "air" | "pressure",
    number[]
  >>;
  events: { time: number; kind: string; part: number | null }[];
}

export interface Flight {
  name: string;
  summary: Record<string, number>;
  branches: FlightBranch[];
}

export interface CheckReply {
  scene: SceneData;
  report: { status: Status; simulation: string; max_mach: number };
  flight: Flight | null;
  notes: string[];
  plugins: { name: string; checks: number; notes: string[]; error: string | null }[];
}

export interface LandingStats {
  mean: number;
  sd: number;
  min: number;
  max: number;
  p05: number;
  p95: number;
}

export interface LandingBody {
  body: string;
  n: number;
  mean_east: number;
  mean_north: number;
  sigma_major: number;
  sigma_minor: number;
  /** Major axis, radians clockwise from north. */
  major_bearing: number;
  r50: number;
  r95: number;
  mean_range: number;
}

export interface Landings {
  runs: number;
  failed: number;
  points: { body: string; east: number; north: number; speed: number; apogee: number }[];
  bodies: LandingBody[];
  apogee: LandingStats | null;
  landing_velocity: LandingStats | null;
  max_mach: LandingStats | null;
  assumed_spreads: boolean;
  seed: number;
}

export interface LogSummary {
  apogee: number;
  time_to_apogee: number;
  /** Null when the log can't give one (pressure readings upset near Mach 1). */
  max_velocity: number | null;
  descent: number;
  drogue_descent: number | null;
  flight_time: number;
}

/** An altimeter log laid over the simulation, with the comparison. */
export interface FlightLog {
  time: number[];
  altitude: number[];
  speed: number[];
  acceleration: number[] | null;
  states: [number, string][];
  notes: string[];
  measured: LogSummary | null;
  simulated: LogSummary | null;
  drag_factor: number | null;
  recovery_factor: number | null;
  comparison_notes: string[];
}

/** A motor put in a mount; with the best delay, the coast it was picked for. */
export interface MotorSet {
  workspace: Workspace;
  coast: number | null;
  delay: number | null;
}
