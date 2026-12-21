// Runs the browser build (WebAssembly) in Node and checks that it gives the
// same answers as the desktop app: `npm run check:wasm` after `npm run build:wasm`.
// The desktop answers are the preview's sample data (preview/fixtures), made by
// `npm run preview:fixtures` from the same design and options.
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { Engine, type Tree } from "../web/engine.ts";

const here = new URL(".", import.meta.url).pathname;
const repo = join(here, "../..");
const walk = (dir: string): Tree => {
  const t: Tree = new Map();
  const go = (d: string) => {
    for (const n of readdirSync(d)) {
      const p = join(d, n);
      if (statSync(p).isDirectory()) go(p);
      else t.set(relative(dir, p), new Uint8Array(readFileSync(p)));
    }
  };
  go(dir);
  return t;
};
const sample = "Dual parachute deployment.ork";
const wasm = readFileSync(join(here, "../web/nr_web.wasm"));
const t0 = performance.now();
const eng = await Engine.start(
  wasm,
  {
    materials: walk(join(repo, "materials")),
    samples: new Map([[sample, new Uint8Array(readFileSync(join(repo, "validation/openrocket/examples", sample)))]]),
  },
  { emit: () => {}, http: () => ({ error: "offline" }), log: (l) => console.log("  wasm:", l) },
);
console.log(`started in ${(performance.now() - t0).toFixed(0)} ms`);
const fx = (n: string) => JSON.parse(readFileSync(join(here, "../preview/fixtures", n), "utf8"));
let bad = 0;
// Numbers match to 1e-9 relative (the same code, but WebAssembly's maths
// library can differ from the desktop one in the last digit).
const same = (a: unknown, b: unknown, path: string): void => {
  if (bad > 20) return;
  if (typeof a === "number" && typeof b === "number") {
    if (Math.abs(a - b) > 1e-9 * Math.max(1, Math.abs(a), Math.abs(b))) (bad++, console.log(`  differs at ${path}: ${a} vs ${b}`));
  } else if (Array.isArray(a) && Array.isArray(b)) {
    if (a.length !== b.length) (bad++, console.log(`  length differs at ${path}: ${a.length} vs ${b.length}`));
    else a.forEach((v, i) => same(v, b[i], `${path}[${i}]`));
  } else if (a && b && typeof a === "object" && typeof b === "object") {
    const keys = new Set([...Object.keys(a), ...Object.keys(b)]);
    for (const k of keys) same((a as never)[k], (b as never)[k], `${path}.${k}`);
  } else if (a !== b) (bad++, console.log(`  differs at ${path}: ${JSON.stringify(a)?.slice(0, 80)} vs ${JSON.stringify(b)?.slice(0, 80)}`));
};
const step = (name: string, f: () => unknown, want?: string, pick: (v: any) => unknown = (v) => v) => {
  const t = performance.now();
  const v = f();
  console.log(`${name}: ${(performance.now() - t).toFixed(0)} ms`);
  if (want) same(pick(v), pick(fx(want)), want);
  return v as any;
};
const ws = step("open_design", () => eng.invoke("open_design", { path: `/samples/${sample}` }), "workspace.json", (v) => ({ ...v, path: undefined }));
console.log(`  ${ws.file_name}, ${ws.parts?.length ?? "?"} parts`);
step("run_check", () => eng.invoke("run_check", { options: { sim: 2, around: 9 }, usePlugins: false }), "check.json", (v) => ({ ...v, plugins: undefined }));
step("flight", () => eng.invoke("flight", { sim: 2 }), "flight.json");
step("library", () => eng.invoke("library"), "library.json");
step("save_design", () => eng.invoke("save_design", { path: "/out/copy.ork" }));
console.log(`  saved ${eng.tree("out").get("copy.ork")?.length} bytes`);
step("disperse", () => eng.invoke("disperse", { sim: 2, runs: 20 }));
if (bad) {
  console.log(`FAILED: ${bad} differences from the desktop app`);
  process.exit(1);
}
console.log("OK: the browser build matches the desktop app");
