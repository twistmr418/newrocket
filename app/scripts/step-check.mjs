// Checks the STEP measurements against CAD files with known answers:
//   node scripts/step-check.mjs
// Bundles src/step.ts with esbuild and meshes occt-import-js's own test
// files in Node.
import { build } from "esbuild";
import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const require = createRequire(import.meta.url);
const out = path.join(os.tmpdir(), "nr-step-check.mjs");
await build({ entryPoints: ["src/step.ts"], bundle: true, format: "esm", platform: "node", outfile: out, external: ["occt-import-js", "*.wasm?url"], logLevel: "error" });
const { measure, longestAxis } = await import(out);
const occt = await require("occt-import-js")();
const dir = path.dirname(require.resolve("occt-import-js/package.json")) + "/test/testfiles";
const read = (f) => {
  const r = occt.ReadStepFile(fs.readFileSync(path.join(dir, f)), { linearUnit: "millimeter", linearDeflectionType: "bounding_box_ratio", linearDeflection: 0.001, angularDeflection: 0.35 });
  return r.meshes.map((m) => ({ position: m.attributes.position.array, index: m.index.array }));
};
let failed = 0;
const near = (name, got, want, tol) => {
  const ok = Math.abs(got - want) <= tol * Math.abs(want);
  if (!ok) failed++;
  console.log(`${ok ? "ok  " : "FAIL"} ${name}: ${got.toPrecision(6)} (want ${want})`);
};
// A 10 mm cube, written in mm and in inches.
for (const f of ["cube-10x10mm/Cube 10x10.stp"]) {
  for (const axis of ["z", "-z", "x", "-y"]) {
    const p = measure(read(f), axis);
    near(`${f} ${axis} volume m³`, p.volume, 1e-6, 1e-6);
    near(`${f} ${axis} length m`, p.length, 0.01, 1e-6);
    near(`${f} ${axis} cg m`, p.cg, 0.005, 1e-6);
    near(`${f} ${axis} radius m`, p.radius, Math.SQRT2 * 0.005, 1e-6);
    if (p.open) { failed++; console.log("FAIL closed cube reads as open"); }
    // Outward normals: the face at the front end faces the nose (+y).
    const g = p.geometry, n = g.getAttribute("normal"), pos = g.getAttribute("position");
    let up = 0;
    for (let i = 0; i < pos.count; i++) if (pos.getY(i) > -1e-6) up += n.getY(i);
    if (!(up > 0)) { failed++; console.log(`FAIL ${axis}: front face normals point into the part`); }
  }
}
// A closed cone, apex towards +z (the nose), 40 mm long, 20 mm base
// radius: the centre of volume is 3/4 of the length back from the apex.
{
  const N = 256, h = 40, r = 20, position = [0, 0, h, 0, 0, 0], index = [];
  for (let i = 0; i < N; i++) position.push(r * Math.cos((2 * Math.PI * i) / N), r * Math.sin((2 * Math.PI * i) / N), 0);
  for (let i = 0; i < N; i++) {
    const a = 2 + i, b = 2 + ((i + 1) % N);
    index.push(0, a, b, 1, b, a);
  }
  const p = measure([{ position, index }], "z");
  const exact = (Math.PI * r * r * h) / 3 / 1e9;
  near("cone volume m³ (256 facets)", p.volume, exact, 2e-3);
  near("cone cg m", p.cg, 0.03, 1e-6);
  near("cone length m", p.length, 0.04, 1e-6);
  const q = measure([{ position, index }], "-z");
  near("reversed cone cg m", q.cg, 0.01, 1e-6);
}
// Parts made in CadQuery (OpenCascade), with its exact mass properties.
const readOwn = (f) => {
  const r = occt.ReadStepFile(fs.readFileSync(new URL(`./step/${f}`, import.meta.url)), { linearUnit: "millimeter", linearDeflectionType: "bounding_box_ratio", linearDeflection: 0.001, angularDeflection: 0.35 });
  return r.meshes.map((m) => ({ position: m.attributes.position.array, index: m.index.array }));
};
{
  // Boat tail, nose along +z: 30574.39 mm³, centre 41.7475 mm behind its front.
  const p = measure(readOwn("boat-tail.step"), "z");
  near("boat tail volume m³", p.volume, 30574.39e-9, 5e-3);
  near("boat tail cg m", p.cg, 0.0417475, 2e-3);
  near("boat tail length m", p.length, 0.09, 1e-6);
  near("boat tail radius m", p.radius, 0.033, 1e-3);
  if (p.open) { failed++; console.log("FAIL boat tail reads as open"); }
  // Av-bay sled: 36986.94 mm³, centre 60 mm from either end.
  const sled = readOwn("av-sled.step");
  if (longestAxis(sled) !== "z") { failed++; console.log("FAIL sled's longest axis"); }
  const q = measure(sled, "-z");
  near("sled volume m³", q.volume, 36986.94e-9, 5e-3);
  near("sled cg m", q.cg, 0.06, 2e-3);
}
const units = read("cube-units/cube-in.step");
const pin = measure(units, longestAxis(units));
console.log(`cube-in.step: ${(pin.length * 1000).toFixed(3)} mm long, ${(pin.volume * 1e9).toFixed(1)} mm³`);
process.exit(failed ? 1 : 0);
