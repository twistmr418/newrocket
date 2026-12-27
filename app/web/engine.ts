/**
 * RocketCooker's backend in the browser: the desktop app's Rust commands,
 * compiled to WebAssembly (crate app/web-wasm), on an in-memory file system.
 * Used by worker.ts in the browser preview and by scripts/wasm-check.mjs in
 * Node, so both run exactly the same code.
 *
 * The file system holds:
 *   /materials   the bundled materials library (read-only copy of materials/)
 *   /samples     the sample design the preview opens
 *   /user        the person's own materials and downloaded motor curves (kept
 *                between visits by the worker)
 *   /files       files the person opened with the file picker
 *   /out         files the app saved; the page downloads each one
 */
import { WASI, File, OpenFile, Directory, PreopenDirectory, ConsoleStdout, Inode } from "@bjorn3/browser_wasi_shim";

type Exports = {
  memory: WebAssembly.Memory;
  nr_alloc(len: number): number;
  nr_free(ptr: number, len: number): void;
  nr_init(ptr: number, len: number): bigint;
  nr_invoke(ptr: number, len: number): bigint;
};

export type Http = (req: { method: string; url: string; body: unknown }) => { status: number; body: string } | { error: string };

export interface EngineOptions {
  /** Event from the backend (e.g. optimizer progress). */
  emit(event: string, payload: unknown): void;
  /** A blocking web request (sync XHR in a worker). */
  http: Http;
  /** Lines the module prints (panics, warnings). */
  log?(line: string): void;
}

/** A tree of files: path relative to its folder -> bytes. */
export type Tree = Map<string, Uint8Array>;

const enc = new TextEncoder();
const dec = new TextDecoder();

/** Builds a folder from a flat path -> bytes map (paths use "/"). */
export function folder(files: Tree): Directory {
  const root = new Directory(new Map());
  for (const [path, data] of files) {
    const parts = path.split("/").filter(Boolean);
    let dir = root;
    for (const p of parts.slice(0, -1)) {
      let next = dir.contents.get(p);
      if (!(next instanceof Directory)) {
        next = new Directory(new Map());
        dir.contents.set(p, next);
      }
      dir = next as Directory;
    }
    dir.contents.set(parts[parts.length - 1], new File(data));
  }
  return root;
}

/** Every file under a folder, as a flat path -> bytes map. */
export function files(dir: Directory, prefix = ""): Tree {
  const out: Tree = new Map();
  for (const [name, entry] of dir.contents as Map<string, Inode>) {
    if (entry instanceof Directory) for (const [p, d] of files(entry, `${prefix}${name}/`)) out.set(p, d);
    else if (entry instanceof File) out.set(`${prefix}${name}`, entry.data);
  }
  return out;
}

export class Engine {
  private ex!: Exports;
  readonly root: Directory;

  private constructor(root: Directory) {
    this.root = root;
  }

  /** Loads the module on a file system made of the given top-level folders. */
  static async start(wasm: BufferSource | WebAssembly.Module, top: Record<string, Tree>, opt: EngineOptions, config: Record<string, unknown> = {}): Promise<Engine> {
    const root = new Directory(new Map());
    for (const name of ["materials", "samples", "user", "files", "out"]) {
      const d = folder(top[name] ?? new Map());
      root.contents.set(name, d);
    }
    const eng = new Engine(root);
    const log = opt.log ?? ((l: string) => console.warn("[RocketCooker]", l));
    const pre = new PreopenDirectory("/", new Map());
    // Share the one tree, so the page sees what the module writes.
    pre.dir = root;
    const wasi = new WASI([], [], [new OpenFile(new File([])), ConsoleStdout.lineBuffered(log), ConsoleStdout.lineBuffered(log), pre], { debug: false });
    const mem = () => new Uint8Array(eng.ex.memory.buffer);
    const imports = {
      wasi_snapshot_preview1: wasi.wasiImport,
      nr: {
        emit(ptr: number, len: number) {
          const m = JSON.parse(dec.decode(mem().slice(ptr, ptr + len)));
          opt.emit(m.event, m.payload);
        },
        http(ptr: number, len: number): bigint {
          const req = JSON.parse(dec.decode(mem().slice(ptr, ptr + len)));
          let res: unknown;
          try {
            res = opt.http(req);
          } catch (e) {
            res = { error: String(e) };
          }
          return eng.write(enc.encode(JSON.stringify(res)));
        },
      },
    };
    const module = wasm instanceof WebAssembly.Module ? wasm : await WebAssembly.compile(wasm);
    const inst = await WebAssembly.instantiate(module, imports);
    eng.ex = inst.exports as unknown as Exports;
    wasi.initialize(inst as never);
    eng.call("nr_init", { materials: "/materials", user: "/user", ...config });
    return eng;
  }

  /** Copies bytes into the module's memory: (ptr << 32 | len). */
  private write(bytes: Uint8Array): bigint {
    const p = this.ex.nr_alloc(bytes.length);
    new Uint8Array(this.ex.memory.buffer).set(bytes, p);
    return (BigInt(p) << 32n) | BigInt(bytes.length);
  }

  private call(fn: "nr_init" | "nr_invoke", req: unknown): unknown {
    const b = enc.encode(JSON.stringify(req));
    const p = this.ex.nr_alloc(b.length);
    new Uint8Array(this.ex.memory.buffer).set(b, p);
    const packed = this.ex[fn](p, b.length);
    const ptr = Number(packed >> 32n);
    const len = Number(packed & 0xffffffffn);
    const text = dec.decode(new Uint8Array(this.ex.memory.buffer, ptr, len));
    this.ex.nr_free(ptr, len);
    const r = JSON.parse(text);
    if ("err" in r) throw r.err;
    return r.ok;
  }

  /** Runs one desktop command; throws its error message as a string. */
  invoke(cmd: string, args: Record<string, unknown> = {}): unknown {
    return this.call("nr_invoke", { cmd, args });
  }

  /** Puts a file at an absolute path (e.g. /files/My rocket.ork). */
  put(path: string, data: Uint8Array) {
    const parts = path.split("/").filter(Boolean);
    let dir = this.root;
    for (const p of parts.slice(0, -1)) {
      let next = dir.contents.get(p);
      if (!(next instanceof Directory)) {
        next = new Directory(new Map());
        dir.contents.set(p, next);
      }
      dir = next as Directory;
    }
    dir.contents.set(parts[parts.length - 1], new File(data));
  }

  /** Every file in a top-level folder ("user", "out"). */
  tree(name: string): Tree {
    const d = this.root.contents.get(name);
    return d instanceof Directory ? files(d) : new Map();
  }
}
