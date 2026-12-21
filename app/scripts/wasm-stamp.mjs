// The browser preview runs a prebuilt engine (web/nr_web.wasm), committed so
// reviewers don't need Rust. Its stamp (web/nr_web.wasm.stamp) is a hash of
// the Rust sources it was built from, so CI can tell when someone changed the
// physics but forgot `npm run build:wasm`.
//   node scripts/wasm-stamp.mjs          write the stamp
//   node scripts/wasm-stamp.mjs --check  fail if the engine is out of date
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync, existsSync } from "node:fs";
import { join } from "node:path";

const repo = join(new URL(".", import.meta.url).pathname, "../..");
const sources = ["Cargo.toml", "Cargo.lock", "crates/nr-core", "app/src-tauri/Cargo.toml", "app/src-tauri/src", "app/web-wasm"];
const files = execFileSync("git", ["ls-files", "--", ...sources], { cwd: repo, encoding: "utf8" })
  .split("\n")
  .filter((f) => f && !f.startsWith("crates/nr-core/tests/") && existsSync(join(repo, f)))
  .sort();
const h = createHash("sha256");
for (const f of files) h.update(f + "\0").update(readFileSync(join(repo, f))).update("\0");
const stamp = h.digest("hex");
const path = join(repo, "app/web/nr_web.wasm.stamp");
if (process.argv.includes("--check")) {
  const have = existsSync(path) ? readFileSync(path, "utf8").trim() : "";
  if (have !== stamp) {
    console.error("The browser preview's engine (app/web/nr_web.wasm) is older than the Rust code.");
    console.error("Rebuild it: cd app && npm run build:wasm, then commit app/web/nr_web.wasm and its .stamp.");
    process.exit(1);
  }
  console.log(`browser engine is current (${files.length} source files)`);
} else {
  writeFileSync(path, stamp + "\n");
  console.log(`stamped ${files.length} source files`);
}
