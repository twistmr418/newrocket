// Graphics quality: presets from Low to Cinematic, and "auto", which picks a
// preset for the graphics card and then trims resolution to hold the frame rate.

export type Tier = "low" | "medium" | "high" | "ultra" | "cinematic";
export type QualityChoice = "auto" | Tier;

export interface Gfx {
  tier: Tier;
  /** Most device pixels per CSS pixel. */
  pixelRatio: number;
  /** Supersampling on top of that (cinematic only). */
  supersample: number;
  msaa: number;
  shadowSize: number;
  /** Ambient occlusion: 0 off, else directions sampled per pixel. */
  aoSlices: number;
  aoSteps: number;
  bloom: boolean;
  fxaa: boolean;
  /** Cloud ray-march steps; 0 draws no volumetric clouds. */
  cloudSteps: number;
  /** Clouds are drawn at this share of the resolution. */
  cloudScale: number;
  /** Smoke and flame are drawn at this share of the resolution. */
  fxScale: number;
  /** Steps through the exhaust trail (0: flat puffs instead), and towards the sun from each. */
  trailSteps: number;
  trailLights: number;
  /** Most exhaust puffs along the trail. */
  smoke: number;
  dust: number;
  plumeSteps: number;
  distortion: boolean;
  /** Ground detail layers: 1 plain, 2 breaks up the tiling. */
  groundLayers: number;
  /** Terrain mesh: rings and spokes. */
  terrain: [number, number];
  textureSize: number;
  /** Segments round a tube. */
  roundness: number;
  grain: number;
}

export const TIERS: Tier[] = ["low", "medium", "high", "ultra", "cinematic"];

export const PRESETS: Record<Tier, Gfx> = {
  low: {
    tier: "low", pixelRatio: 1, supersample: 1, msaa: 2, shadowSize: 1024, aoSlices: 0, aoSteps: 0, bloom: true, fxaa: false,
    cloudSteps: 0, cloudScale: 0.25, fxScale: 0.5, trailSteps: 36, trailLights: 1, smoke: 700, dust: 160, plumeSteps: 14, distortion: false,
    groundLayers: 1, terrain: [90, 192], textureSize: 512, roundness: 64, grain: 0,
  },
  medium: {
    tier: "medium", pixelRatio: 1.25, supersample: 1, msaa: 4, shadowSize: 2048, aoSlices: 2, aoSteps: 3, bloom: true, fxaa: false,
    cloudSteps: 20, cloudScale: 0.33, fxScale: 0.5, trailSteps: 56, trailLights: 2, smoke: 1400, dust: 320, plumeSteps: 20, distortion: true,
    groundLayers: 1, terrain: [130, 288], textureSize: 1024, roundness: 96, grain: 0,
  },
  high: {
    tier: "high", pixelRatio: 1.75, supersample: 1, msaa: 4, shadowSize: 2048, aoSlices: 2, aoSteps: 4, bloom: true, fxaa: true,
    cloudSteps: 32, cloudScale: 0.42, fxScale: 0.5, trailSteps: 84, trailLights: 3, smoke: 2600, dust: 600, plumeSteps: 28, distortion: true,
    groundLayers: 2, terrain: [180, 384], textureSize: 1024, roundness: 128, grain: 0.004,
  },
  ultra: {
    tier: "ultra", pixelRatio: 2, supersample: 1, msaa: 4, shadowSize: 4096, aoSlices: 3, aoSteps: 5, bloom: true, fxaa: true,
    cloudSteps: 44, cloudScale: 0.5, fxScale: 0.75, trailSteps: 110, trailLights: 4, smoke: 4200, dust: 1000, plumeSteps: 40, distortion: true,
    groundLayers: 2, terrain: [240, 512], textureSize: 2048, roundness: 160, grain: 0.004,
  },
  cinematic: {
    tier: "cinematic", pixelRatio: 2, supersample: 1.5, msaa: 4, shadowSize: 4096, aoSlices: 4, aoSteps: 7, bloom: true, fxaa: true,
    cloudSteps: 72, cloudScale: 0.6, fxScale: 1, trailSteps: 170, trailLights: 5, smoke: 6500, dust: 1600, plumeSteps: 56, distortion: true,
    groundLayers: 2, terrain: [300, 640], textureSize: 2048, roundness: 192, grain: 0.007,
  },
};

const KEY = "nr.graphics";

export function loadQuality(): QualityChoice {
  const v = localStorage.getItem(KEY);
  return v && (v === "auto" || (TIERS as string[]).includes(v)) ? (v as QualityChoice) : "auto";
}

export function saveQuality(q: QualityChoice) {
  localStorage.setItem(KEY, q);
}

/** The graphics card's name, as far as the browser gives it away. */
export function gpuName(gl: WebGL2RenderingContext | WebGLRenderingContext): string {
  const ext = gl.getExtension("WEBGL_debug_renderer_info");
  return String(gl.getParameter(ext ? ext.UNMASKED_RENDERER_WEBGL : gl.RENDERER) ?? "");
}

/** A sensible preset for a graphics card. Auto then adapts while it runs. */
export function tierFor(gpu: string): Tier {
  const g = gpu.toLowerCase();
  if (/swiftshader|llvmpipe|softpipe|software|basic render/.test(g)) return "low";
  if (/apple m\d+ (max|ultra)|rtx [345]0[789]0|rx (69|78|79|90)\d0/.test(g)) return "ultra";
  if (/apple|rtx|radeon (pro|rx)|rx \d{4}|arc|geforce/.test(g)) return "high";
  if (/iris|xe|vega|radeon/.test(g)) return "medium";
  if (/intel|mali|adreno|powervr/.test(g)) return "low";
  return "medium";
}
