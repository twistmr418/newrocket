import * as THREE from "three";
import type { Geometry } from "../types";

/**
 * The paint a design flies in when its designer gave it none: white, with a
 * dark tip, one dark band and bright red fins, fitted to the rocket's own
 * tubes. It is only paint: joints come from the design, and nothing is added
 * to the model.
 */
export interface Livery {
  map: THREE.CanvasTexture;
}

const WHITE = "#f1f1ee";
const INK = "#12151b";

/** Whether the design has a paint scheme of its own. */
export const painted = (geo: Geometry) => geo.parts.some((p) => p.shape === "body" && p.appearance);

export function makeLivery(geo: Geometry, width: number): Livery {
  const L = geo.length;
  const cv = document.createElement("canvas");
  // Every colour runs right round the body, so a few rows are enough.
  cv.width = width;
  cv.height = 4;
  const x = cv.getContext("2d")!;
  const fill = (a: number, b: number, c: string) => {
    x.fillStyle = c;
    x.fillRect((a / L) * cv.width, 0, ((b - a) / L) * cv.width, cv.height);
  };
  const body = geo.parts.filter((p) => p.shape === "body" && !p.offsets).sort((a, b) => a.x - b.x);
  const nose = body.find((p) => p.kind === "nosecone");
  const noseEnd = nose ? nose.x + nose.length : 0;
  const d = 2 * geo.max_radius;
  // The band sits at the joint nearest the middle, where the airframe comes apart.
  const middle = noseEnd + (L - noseEnd) * 0.42;
  const joints = body.map((p) => p.x).filter((a) => a > noseEnd + d && a < L - 3 * d);
  const at = joints.sort((a, b) => Math.abs(a - middle) - Math.abs(b - middle))[0] ?? middle;

  fill(0, L, WHITE);
  if (nose) fill(0, nose.x + nose.length * 0.17, INK);
  fill(at, at + d * 0.36, INK);
  fill(L - d * 0.42, L, INK);
  // Joints: a hairline where one tube meets the next.
  for (const p of body) if (p.x > 1e-4) fill(p.x - 0.00035, p.x + 0.00035, "rgba(18,21,27,.55)");

  const map = new THREE.CanvasTexture(cv);
  map.colorSpace = THREE.SRGBColorSpace;
  map.flipY = false;
  map.anisotropy = 8;
  return { map };
}
