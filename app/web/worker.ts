/**
 * The browser preview's backend: runs RocketCooker's Rust commands (compiled to
 * WebAssembly) in a Web Worker, so a long check never freezes the page.
 *
 * Messages from the page:
 *   { id, cmd, args }      run a command; answered with { id, ok } or { id, err }
 *   { put, data }          put a file the person picked at path `put`
 * Messages to the page:
 *   { ready } / { failed } the engine started, or couldn't
 *   { event, payload }     an event from the backend (optimizer progress)
 *   { download, data }     a file the app saved: the page downloads it
 *   { crashed }            the engine stopped on an internal error and was restarted
 */
import { Engine, type Tree } from "./engine";
import wasmUrl from "./nr_web.wasm?url";
import sampleUrl from "../../validation/openrocket/examples/Dual parachute deployment.ork?url";

const SAMPLE = "Dual parachute deployment.ork";
// The bundled materials library, straight from the repository's materials/.
const materialFiles = import.meta.glob("../../materials/**/*.toml", { query: "?raw", import: "default", eager: true }) as Record<string, string>;

const post = (m: unknown, transfer: Transferable[] = []) => (self as unknown as Worker).postMessage(m, transfer);
const enc = new TextEncoder();

// ---------- the person's own files, kept between visits (IndexedDB) ----------

// The app's name before it was RocketCooker: kept so files saved in the
// preview before the rename are still there.
const DB = "newrocket-preview";
const db = (): Promise<IDBDatabase> =>
  new Promise((ok, fail) => {
    const r = indexedDB.open(DB, 1);
    r.onupgradeneeded = () => r.result.createObjectStore("files");
    r.onsuccess = () => ok(r.result);
    r.onerror = () => fail(r.error);
  });
async function loadUser(): Promise<Tree> {
  try {
    const d = await db();
    return await new Promise((ok) => {
      const r = d.transaction("files").objectStore("files").get("user");
      r.onsuccess = () => ok(new Map(r.result ?? []));
      r.onerror = () => ok(new Map());
    });
  } catch {
    return new Map();
  }
}
async function saveUser(t: Tree) {
  try {
    const d = await db();
    d.transaction("files", "readwrite").objectStore("files").put([...t], "user");
  } catch {
    // Private browsing can refuse storage: the files then last until the tab closes.
  }
}

// ---------- web requests from the backend (ThrustCurve.org motor curves) ----------

function http(req: { method: string; url: string; body: unknown }) {
  const x = new XMLHttpRequest();
  // Blocking is fine here: this is a worker, and the backend waits for the answer.
  // The preview's own server passes these on (see vite.config.ts).
  const url = req.url.replace(/^https:\/\/www\.thrustcurve\.org\/api\/v1\//, "/thrustcurve/");
  x.open(req.method, url, false);
  if (req.body != null) x.setRequestHeader("Content-Type", "application/json");
  try {
    x.send(req.body == null ? null : JSON.stringify(req.body));
  } catch (e) {
    return { error: `can't reach ${new URL(req.url).host} from the browser (${e instanceof Error ? e.message : e})` };
  }
  // The preview's server answers 500 with an empty body when it can't connect.
  if (x.status >= 500 && !x.responseText) return { error: `can't reach ${new URL(req.url).host}` };
  return { status: x.status, body: x.responseText };
}

// ---------- the engine ----------

let engine: Engine | null = null;
let wasm: WebAssembly.Module | null = null;
let sample: Uint8Array | null = null;
let user: Tree = new Map();
/** What was in /out after the last command, to spot newly saved files. */
let out = new Map<string, Uint8Array>();

async function start() {
  if (!wasm) {
    const [w, s] = await Promise.all([
      fetch(wasmUrl).then((r) => {
        if (!r.ok) throw new Error(`the physics engine (nr_web.wasm) is missing: ${r.status}`);
        return WebAssembly.compileStreaming(r);
      }),
      fetch(sampleUrl).then((r) => r.arrayBuffer()),
      loadUser().then((u) => (user = u)),
    ]);
    wasm = w;
    sample = new Uint8Array(s);
  }
  const materials: Tree = new Map();
  for (const [p, text] of Object.entries(materialFiles)) materials.set(p.replace(/^.*?\/materials\//, ""), enc.encode(text));
  engine = await Engine.start(
    wasm,
    { materials, samples: new Map([[SAMPLE, sample!]]), user },
    {
      emit: (event, payload) => post({ event, payload }),
      http,
      log: (line) => console.warn("[RocketCooker]", line),
    },
  );
  out = engine.tree("out");
  user = engine.tree("user");
}

/** Turns `{"$bytes": base64}` (a binary reply) into an ArrayBuffer. */
function unpack(v: unknown): unknown {
  if (v && typeof v === "object" && "$bytes" in v) {
    const s = atob((v as { $bytes: string }).$bytes);
    const b = new Uint8Array(s.length);
    for (let i = 0; i < s.length; i++) b[i] = s.charCodeAt(i);
    return b.buffer;
  }
  return v;
}

/** Sends the page every file saved since the last command, and keeps /user. */
function afterCommand() {
  const now = engine!.tree("out");
  for (const [path, data] of now) if (out.get(path) !== data) post({ download: path, data: data.slice() });
  out = now;
  const u = engine!.tree("user");
  const changed = u.size !== user.size || [...u].some(([p, d]) => user.get(p) !== d);
  if (changed) {
    user = u;
    void saveUser(u);
  }
}

const ready = start().then(
  () => post({ ready: true }),
  (e) => {
    post({ failed: e instanceof Error ? e.message : String(e) });
    throw e;
  },
);

self.onmessage = async (e: MessageEvent) => {
  const m = e.data;
  await ready;
  if (m.put) {
    engine!.put(m.put, new Uint8Array(m.data));
    return;
  }
  try {
    const ok = unpack(engine!.invoke(m.cmd, m.args ?? {}));
    afterCommand();
    post({ id: m.id, ok }, ok instanceof ArrayBuffer ? [ok] : []);
  } catch (err) {
    if (typeof err === "string") {
      afterCommand();
      post({ id: m.id, err });
      return;
    }
    // A Rust panic or other trap: the module can't be trusted after it, so
    // start a fresh one (the open design is lost) and say so.
    console.error("[RocketCooker] engine stopped:", err);
    post({ id: m.id, err: `The physics engine hit an internal error on "${m.cmd}" and was restarted. Open your design again. (${err})` });
    post({ crashed: true });
    await start();
  }
};
