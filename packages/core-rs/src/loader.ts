// SPDX-License-Identifier: MIT
// The loader of Drydock's core in Rust (../rust), built to one WebAssembly module (core-rs.wasm). The module has plain
// exports over its linear memory (rust/src/boundary.rs); this file calls its ops by name with values in the wire format
// (wire.ts). The module is a file of its own, never text in a bundle: where.ts says where, Node reads it and a page
// fetches it; or a host gives it (`useCore`, `useCoreSync`). The files the core draws with (host-files.ts) only Node has.
//
// Each load is a fresh instance with its own memory: a document gets one and drops it when the design closes, as
// WebAssembly memory never shrinks. The compiled module is kept and shared.
import { SohError, type RefusedEdit, type Suggestion } from './errors';
import { zlibSize } from '@drydock-soh/zlib-wasm';
import { zstdSize } from '@drydock-soh/zstd-wasm';
import { CORE_RS_HARNESS_WASM_SHA256, CORE_RS_WASM_SHA256 } from './core-rs.bytes';
import { hostFile } from './host-files';
import { CORE_FILE } from './where';
import { measure, read, writeBounded, type WireValue } from './wire';

export { CORE_RS_HARNESS_WASM_SHA256, CORE_RS_WASM_SHA256 };

/** The layout version of the module's exports this file speaks (rust/src/boundary.rs, ABI). */
export const CORE_ABI = 2;

/** A loaded module: its ops by name, through the wire. */
export interface CoreInstance {
  /**
   * Runs an op on its argument and gives its result. A refusal throws core's SohError with the op's message and
   * suggest; a fault of the call (an unknown op, an argument of the wrong shape) throws an Error with its kind as its
   * name. An argument that is no wire kind throws a TypeError (or a RangeError) before the call. A trap in the module
   * throws an Error with the panic's words, and the instance can't be used again.
   */
  call(op: string, args: WireValue): WireValue;
  /**
   * `call` with the argument as its wire bytes (wire.ts `encode`) and the result as its own: a copy, not read. For the
   * harness, which compares bytes and reads values only where they differ. A refusal or a fault throws as `call`'s does.
   */
  callBytes(op: string, args: Uint8Array): Uint8Array;
  /** Whether a call trapped: the instance is of no more use, and what it held is gone. */
  failed(): boolean;
  /** Every op the module has, by name, sorted. */
  ported(): readonly string[];
  /** The module's linear memory, in bytes. */
  memoryBytes(): number;
  /** The bytes the module has allocated now: what a freed design gives back shows here, as the memory's size never goes down. */
  liveBytes(): number;
  /** Makes room for `bytes` in one growth, before a call that will need about that much (each growth costs time in proportion to the whole memory). */
  reserve(bytes: number): void;
  /** The module's ABI version: CORE_ABI. */
  readonly abi: number;
  /**
   * The harness module only: one of jsmath's correctly rounded Math functions by number (MATH_IDS), doubles in and out
   * with no wire, for a test of them. Undefined in the main module.
   */
  readonly math?: (id: number, x: number, y: number) => number;
}

/** The numbers of CoreInstance.math's functions (jsmath::BY_ID in rust/src/js/jsmath.rs, in its order). */
export const MATH_IDS = ['sin', 'cos', 'tan', 'asin', 'acos', 'atan', 'atan2', 'exp', 'log', 'log2', 'log10', 'cbrt', 'pow'] as const;

interface CoreExports {
  readonly memory: WebAssembly.Memory;
  readonly dd_abi: () => number;
  readonly dd_alloc: (len: number) => number;
  readonly dd_free: (ptr: number, len: number) => void;
  readonly dd_reserve: (bytes: number) => void;
  readonly dd_live: () => number;
  readonly dd_call: (opPtr: number, opLen: number, inPtr: number, inLen: number) => number;
  readonly dd_result_ptr: (h: number) => number;
  readonly dd_result_len: (h: number) => number;
  readonly dd_result_free: (h: number) => void;
  readonly dd_panic_ptr: () => number;
  readonly dd_panic_len: () => number;
  /** The harness module only (boundary.rs). */
  readonly dd_math?: (id: number, x: number, y: number) => number;
}

/** The node: modules a file is read and checked with, or null outside Node. */
type NodeFs = { readFileSync(p: string | URL): Uint8Array };
type NodeCrypto = { createHash(a: string): { update(b: Uint8Array): { digest(e: 'hex'): string } } };
function nodeModule<T>(name: string): T | null {
  const proc = (globalThis as { process?: { getBuiltinModule?: (n: string) => unknown } }).process;
  return (proc?.getBuiltinModule?.(name) as T | undefined) ?? null;
}

const sha256 = (crypto: NodeCrypto, bytes: Uint8Array): string => crypto.createHash('sha256').update(bytes).digest('hex');
/** The SHA-256 of some bytes; empty outside Node, where nothing asks for it on the spot. */
export function sha256Of(bytes: Uint8Array): string {
  const crypto = nodeModule<NodeCrypto>('node:crypto');
  return crypto ? sha256(crypto, bytes) : '';
}

/**
 * The harness module's bytes as read from core-rs-harness.wasm, refused unless they are the build src/core-rs.bytes.ts
 * pins (a file left from another build would run other code than the main module's). Node only.
 */
export function checkedHarnessBytes(bytes: Uint8Array<ArrayBuffer>): Uint8Array<ArrayBuffer> {
  const crypto = nodeModule<NodeCrypto>('node:crypto');
  if (!crypto) throw new Error('core-rs: the harness module loads in Node only');
  if (sha256(crypto, bytes) !== CORE_RS_HARNESS_WASM_SHA256) {
    throw new Error('core-rs: core-rs-harness.wasm is not the build src/core-rs.bytes.ts pins: rebuild both (build/local.mjs, then build/local.mjs --harness)');
  }
  return bytes;
}

/** Not written in the URL below, where the app's bundler would take it for a file to ship. */
const HARNESS = '../core-rs-harness.wasm';

/** core-rs-harness.wasm's bytes, from its file beside the package (Node only), checked. */
function harnessBytes(): Uint8Array<ArrayBuffer> {
  const fs = nodeModule<NodeFs>('node:fs');
  if (!fs) throw new Error('core-rs: the harness module loads in Node only');
  return checkedHarnessBytes(new Uint8Array(fs.readFileSync(new URL(HARNESS, import.meta.url))));
}

/** Refuses the main module's file when `found`, its sha256, isn't the one the bundle was made with. */
function checkCore(found: string): void {
  if (found !== CORE_FILE.sha256) throw new Error("core-rs: core-rs.wasm isn't the file this build of Drydock was made with");
}

/** core-rs.wasm's bytes, read from its file (where.ts), checked where a bundle says what they must be. Node only. */
export function coreRsWasmBytes(): Uint8Array<ArrayBuffer> {
  const fs = nodeModule<NodeFs>('node:fs');
  if (!fs) throw new Error('core-rs: on a page the module has to be waited for before it is used (ready, loadCore)');
  const bytes = new Uint8Array(fs.readFileSync(CORE_FILE.at));
  if (CORE_FILE.sha256 !== null) checkCore(sha256(nodeModule<NodeCrypto>('node:crypto')!, bytes));
  return bytes;
}

/** The same without holding the thread, on a page too, which fetches the file. */
async function coreRsWasmBytesLater(): Promise<Uint8Array<ArrayBuffer>> {
  if (nodeModule('node:fs')) return coreRsWasmBytes();
  const got = await fetch(CORE_FILE.at);
  if (!got.ok) throw new Error(`core-rs: core-rs.wasm couldn't be read (${got.status})`);
  const bytes = new Uint8Array(await got.arrayBuffer());
  if (CORE_FILE.sha256 !== null) {
    const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
    checkCore(Array.from(digest, (b) => b.toString(16).padStart(2, '0')).join(''));
  }
  return bytes;
}

const compiled = new Map<boolean, WebAssembly.Module>();
const compiling = new Map<boolean, Promise<WebAssembly.Module>>();

/**
 * Makes `source` the main module of this thread, in place of the file's, for every load from now on: its bytes, or the
 * module compiled already (`coreModule` of another thread, which costs neither a read nor a compile). Not checked
 * against any pin. Compiled synchronously: in Node and workers.
 */
export function useCoreSync(source: Uint8Array<ArrayBuffer> | WebAssembly.Module): void {
  compiled.set(false, source instanceof WebAssembly.Module ? source : new WebAssembly.Module(source));
}
/** `useCoreSync` without holding the thread: the way in for a page. */
export async function useCore(source: Uint8Array<ArrayBuffer> | WebAssembly.Module): Promise<void> {
  compiled.set(false, source instanceof WebAssembly.Module ? source : await WebAssembly.compile(source));
}
/** The main module, compiled, to give to another thread (`useCoreSync` there). Loads it where it isn't yet. */
export const coreModule = (): WebAssembly.Module => moduleSync(false);

function moduleSync(harness: boolean): WebAssembly.Module {
  let module = compiled.get(harness);
  if (!module) compiled.set(harness, (module = new WebAssembly.Module(harness ? harnessBytes() : coreRsWasmBytes())));
  return module;
}

/**
 * One instance of the compiled module, with its own memory, and its ops behind the wire. `make` instantiates it with
 * the imports given: synchronously, or asynchronously (`WebAssembly.instantiate`, as a page's main thread needs).
 */
function instantiate(make: (imports: WebAssembly.Imports) => WebAssembly.Instance): CoreInstance;
function instantiate(make: (imports: WebAssembly.Imports) => Promise<WebAssembly.Instance>): Promise<CoreInstance>;
function instantiate(make: (imports: WebAssembly.Imports) => WebAssembly.Instance | Promise<WebAssembly.Instance>): CoreInstance | Promise<CoreInstance> {
  let e: CoreExports | null = null;
  // The views over memory.buffer, re-made whenever the buffer is not the one they were made over: memory grows by
  // replacing its ArrayBuffer, and a view of the old one reads nothing. `views()` is called after every export call
  // that can grow memory (dd_alloc, dd_call) and before any read or write.
  let buffer: ArrayBuffer | null = null;
  let u8 = new Uint8Array(0);
  let dv = new DataView(new ArrayBuffer(0));
  const views = (): void => {
    const b = e!.memory.buffer;
    if (b !== buffer) {
      buffer = b;
      u8 = new Uint8Array(b);
      dv = new DataView(b);
    }
  };
  let failed: string | null = null;

  /** The words of the module's last panic (its hook keeps them before the trap), or the trap's own. */
  const panicWords = (err: unknown): string => {
    try {
      const p = e!.dd_panic_ptr() >>> 0;
      const n = e!.dd_panic_len() >>> 0;
      views();
      if (n) return new TextDecoder().decode(u8.subarray(p, p + n));
    } catch {
      // The module is past reading: its trap's own words below.
    }
    return err instanceof Error ? err.message : String(err);
  };

  /** Throws when an earlier call trapped. */
  const alive = (): void => {
    if (failed !== null) throw new Error(`core-rs: this instance failed earlier (${failed}); load a new one`);
  };
  /**
   * Runs an export of the module. Anything thrown out of one (a trap, a stack overflow, an error thrown by an
   * import) leaves the module's state unknown, so it ends the instance.
   */
  const run = <T>(what: string, f: () => T): T => {
    try {
      return f();
    } catch (err) {
      failed = `${what}: ${panicWords(err)}`;
      throw new Error(`core-rs: ${failed}`, { cause: err });
    }
  };

  /**
   * A compressor for the module: the compressed size of the `len` bytes at `ptr`, which it reads in place, or 0 when it
   * fails (its memory can't hold the job, say). Its own module is made on the first call of any instance, and shared.
   */
  const sizeBy = (size: (src: Uint8Array, level: number) => number) => (ptr: number, len: number, level: number): number => {
    views();
    const src = u8.subarray(ptr >>> 0, (ptr >>> 0) + (len >>> 0));
    try {
      return size(src, level);
    } catch {
      return 0;
    }
  };
  /** The file asked for last, between its size and its bytes. */
  let asked: Uint8Array | null = null;
  const imports = {
    env: {
      // The game's own compressors: zlib 1.3.2 (packages/zlib-wasm) and zstd 1.5.7 (packages/zstd-wasm).
      zlib_size: sizeBy(zlibSize),
      zstd_size: sizeBy(zstdSize),
      file_size: (folder: number, name: number, len: number): number => {
        views();
        // A copy: a decoder may refuse a view of memory that can grow.
        asked = hostFile(folder, new TextDecoder().decode(u8.slice(name >>> 0, (name >>> 0) + (len >>> 0))));
        return asked ? asked.length : -1;
      },
      file_take: (at: number): void => {
        views();
        if (asked) u8.set(asked, at >>> 0);
        asked = null;
      },
    },
  };

  /** The instance's ops, once it is made. */
  const start = (instance: WebAssembly.Instance): CoreInstance => {
    e = instance.exports as unknown as CoreExports;
    const abi = run('load', () => e!.dd_abi());
    if (abi !== CORE_ABI) throw new Error(`core-rs: the module's exports are version ${abi}, not ${CORE_ABI}`);
    const opNames = new Map<string, Uint8Array>();

    /**
     * Calls an op whose argument is `size` bytes, put in the module's memory by `put`, and gives what `take` makes of the
     * result: the status, and where the value lies.
     */
    const send = <T>(op: string, size: number, put: (at: number) => void, take: (status: number, at: number, end: number) => T): T => {
      alive();
      let cached = opNames.get(op);
      if (!cached) opNames.set(op, (cached = new TextEncoder().encode(op)));
      const name = cached;
      // The argument goes at the first multiple of 8 after the op's name: its size is measured from 0, which is where
      // it sits modulo 8. A value that is no wire kind throws here, before any call.
      const at = (name.length + 7) & ~7;
      const total = at + size;
      const ptr = run(op, () => e!.dd_alloc(total)) >>> 0;
      // Nothing has run and nothing is lost, so it is a refusal in the module's own words (errors.rs, too_large).
      if (!ptr) throw new SohError("this file needs more memory than Drydock can give it");
      views();
      u8.set(name, ptr);
      put(ptr + at);
      const h = run(op, () => e!.dd_call(ptr, name.length, ptr + at, size)) >>> 0;
      run(op, () => e!.dd_free(ptr, total));
      views();
      const rp = run(op, () => e!.dd_result_ptr(h)) >>> 0;
      const rl = run(op, () => e!.dd_result_len(h)) >>> 0;
      try {
        return take(dv.getUint32(rp, true), rp + 8, rp + rl);
      } finally {
        run(op, () => e!.dd_result_free(h));
      }
    };
    /** Reads a result; throws the refusal or the fault it is. */
    const given = (op: string, status: number, at: number, end: number): WireValue => {
      const out = read(at, u8, dv);
      if (out.end !== end) throw new Error(`core-rs: ${op}: read ${out.end - at + 8} bytes of a ${end - at + 8}-byte result (a bug in wire.ts)`);
      if (status === 0) return out.value;
      const err = out.value as { kind: string; message: string; suggest?: WireValue; edit?: WireValue; noRoom?: number };
      if (err.kind === 'SohError' || err.kind === 'OutOfMemory') throw new SohError(err.message, err.suggest as Suggestion | undefined, err.edit as RefusedEdit | undefined, err.noRoom);
      // `Error` is a refusal of the tools' own, in their words (rust: api/live_mirror.rs).
      const fault = new Error(err.kind === 'Error' ? err.message : `${op}: ${err.message}`);
      fault.name = err.kind;
      throw fault;
    };

    const call = (op: string, args: WireValue): WireValue => {
      alive();
      const m = measure(args, 0);
      return send(op, m.end, (at) => {
        // Into a view that ends at the argument's end: a value that changed after it was measured (a getter) can't
        // write into the module's own memory past it. The buffer is then half written, so the instance is done with.
        if (!writeBounded(args, m, buffer!, at, m.end)) {
          failed = `${op}: the argument changed while it was written (a getter that gives another value each time?)`;
          throw new Error(`core-rs: ${failed}`);
        }
      }, (status, at, end) => given(op, status, at, end));
    };
    const callBytes = (op: string, args: Uint8Array): Uint8Array =>
      send(op, args.length, (at) => u8.set(args, at), (status, at, end) => (status === 0 ? u8.slice(at, end) : (given(op, status, at, end), new Uint8Array(0))));

    const dd = e.dd_math;
    return {
      abi,
      call,
      callBytes,
      failed: () => failed !== null,
      ported: () => call('abi.ported', null) as string[],
      memoryBytes: () => e!.memory.buffer.byteLength,
      liveBytes: () => { alive(); return run('liveBytes', () => e!.dd_live()) >>> 0; },
      reserve: (bytes) => {
        alive();
        if (!Number.isInteger(bytes) || bytes < 0 || bytes > 0xffff_ffff) throw new RangeError(`core-rs: reserve takes a whole number of bytes under 4 GiB, not ${bytes}`);
        run('reserve', () => e!.dd_reserve(bytes));
      },
      // It allocates nothing and holds no state, so it needs none of call's guards; a trap (a bug) throws the engine's
      // RuntimeError.
      ...(dd ? { math: dd } : {}),
    };
  };

  const made = make(imports);
  return made instanceof Promise ? made.then((i) => start(i)) : start(made);
}

/**
 * A new instance of the module, compiled and instantiated asynchronously (the page's way: a page's main thread
 * refuses to compile or instantiate a large module synchronously). The compiled module is kept for later loads.
 * `harness: true` loads the harness module (core-rs-harness.wasm: the main module's ops and the harness's), in Node
 * only.
 */
export async function loadCore(o: { harness?: boolean } = {}): Promise<CoreInstance> {
  const harness = o.harness === true;
  let module = compiled.get(harness);
  if (!module) {
    let p = compiling.get(harness);
    if (!p) {
      p = (harness ? Promise.resolve(harnessBytes()) : coreRsWasmBytesLater()).then((b) => WebAssembly.compile(b));
      compiling.set(harness, p);
    }
    try {
      module = await p;
    } finally {
      compiling.delete(harness);
    }
    // One a host gave meanwhile stays.
    module = compiled.get(harness) ?? module;
    compiled.set(harness, module);
  }
  const m = module;
  return instantiate((imports) => WebAssembly.instantiate(m, imports));
}

/**
 * A new instance of a module from its bytes, which are not checked against the pins: for the tests that
 * a test of changed rules gives a harness module of changed Rust. Nothing else loads a module this way. Compiled synchronously, and not kept.
 */
export function loadCoreFromBytes(bytes: Uint8Array<ArrayBuffer>): CoreInstance {
  const m = new WebAssembly.Module(bytes);
  return instantiate((imports) => new WebAssembly.Instance(m, imports));
}

/** A new instance of the module, compiled synchronously: in Node, the tools and workers only. */
export function loadCoreSync(o: { harness?: boolean } = {}): CoreInstance {
  const m = moduleSync(o.harness === true);
  return instantiate((imports) => new WebAssembly.Instance(m, imports));
}
