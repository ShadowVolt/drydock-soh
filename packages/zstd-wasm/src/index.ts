// SPDX-License-Identifier: BSD-3-Clause
// zstd 1.5.7's compressor as WebAssembly (zstd.wasm, embedded in zstd-wasm.bytes.ts), called as the game calls zstd for
// its blueprint size check: ZSTD_compress(dst, ZSTD_compressBound(n), src, n, level) (OpenShoresMain@1c4a45c
// src/lib/data/designs/aubpv2.cpp:291-299). No DOM or Node: only the WebAssembly global. The module is compiled and
// instantiated synchronously on first use and kept. A page's main thread refuses a synchronous compile of this size, so
// this is called only from workers, the tools and tests; checks never run on the page.
import { ZSTD_WASM_BASE64, ZSTD_WASM_SHA256 } from './zstd-wasm.bytes';

export { ZSTD_WASM_SHA256 };

/** The zstd release built into zstd.wasm. */
export const ZSTD_VERSION = '1.5.7';

interface ZstdExports {
  readonly memory: WebAssembly.Memory;
  readonly _initialize?: () => void;
  readonly malloc: (n: number) => number;
  readonly free: (p: number) => void;
  readonly ZSTD_versionNumber: () => number;
  readonly ZSTD_isError: (code: number) => number;
  readonly ZSTD_getErrorName: (code: number) => number;
  readonly ZSTD_compressBound: (n: number) => number;
  readonly ZSTD_compress: (dst: number, cap: number, src: number, n: number, level: number) => number;
}

const B64 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';

/** Standard base64 (with padding) to bytes. */
function fromBase64(s: string): Uint8Array<ArrayBuffer> {
  const lookup = new Int16Array(128).fill(-1);
  for (let i = 0; i < B64.length; i++) lookup[B64.charCodeAt(i)] = i;
  const pad = s.endsWith('==') ? 2 : s.endsWith('=') ? 1 : 0;
  const out = new Uint8Array((s.length / 4) * 3 - pad);
  let o = 0;
  for (let i = 0; i < s.length; i += 4) {
    const n =
      (lookup[s.charCodeAt(i)]! << 18) |
      (lookup[s.charCodeAt(i + 1)]! << 12) |
      ((lookup[s.charCodeAt(i + 2)]! & 63) << 6) |
      (lookup[s.charCodeAt(i + 3)]! & 63);
    if (o < out.length) out[o++] = (n >>> 16) & 0xff;
    if (o < out.length) out[o++] = (n >>> 8) & 0xff;
    if (o < out.length) out[o++] = n & 0xff;
  }
  return out;
}

/** zstd.wasm's bytes, decoded from the embedded module (a new copy). */
export function zstdWasmBytes(): Uint8Array<ArrayBuffer> {
  return fromBase64(ZSTD_WASM_BASE64);
}

let instance: ZstdExports | null = null;

function zstd(): ZstdExports {
  if (instance) return instance;
  const module = new WebAssembly.Module(zstdWasmBytes());
  // Emscripten's notice that the memory grew; views are made fresh on every call, so there is nothing to do.
  const imports = { env: { emscripten_notify_memory_growth: (): void => {} } };
  const e = new WebAssembly.Instance(module, imports).exports as unknown as ZstdExports;
  e._initialize?.();
  instance = e;
  return e;
}

/** The C string at `ptr` in the module's memory. */
function cString(e: ZstdExports, ptr: number): string {
  const mem = new Uint8Array(e.memory.buffer);
  let end = ptr;
  while (end < mem.length && mem[end] !== 0) end++;
  let s = '';
  for (let i = ptr; i < end; i++) s += String.fromCharCode(mem[i]!);
  return s;
}

/** The module's ZSTD_versionNumber(): 10507 for 1.5.7. */
export function zstdVersionNumber(): number {
  return zstd().ZSTD_versionNumber();
}

/**
 * ZSTD_compress(dst, ZSTD_compressBound(n), src, n, level): the frame, as the game makes it (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.cpp:294-296).
 * Throws on a zstd error, naming it, and when the module's memory can't hold the input and its bound.
 */
export function zstdCompress(src: Uint8Array, level: number): Uint8Array {
  return run(src, level, (frame) => frame.slice());
}

/** The length of zstdCompress's frame, which is not copied out. Throws as it does. */
export function zstdSize(src: Uint8Array, level: number): number {
  return run(src, level, (frame) => frame.length);
}

/** Compresses `src` and gives what `take` makes of the frame, a view that holds only until `take` returns. */
function run<T>(src: Uint8Array, level: number, take: (frame: Uint8Array) => T): T {
  const e = zstd();
  const n = src.length;
  const cap = e.ZSTD_compressBound(n) >>> 0;
  if (e.ZSTD_isError(cap)) throw new Error(`zstd: ZSTD_compressBound(${n}): ${cString(e, e.ZSTD_getErrorName(cap) >>> 0)}`);
  // Each call's buffers are freed after it; the instance (and its grown memory) is kept for the next.
  const s = e.malloc(Math.max(n, 1)) >>> 0;
  const d = s ? e.malloc(cap) >>> 0 : 0;
  try {
    if (!s || !d) throw new Error(`zstd: out of memory for ${n} bytes and their ${cap}-byte bound`);
    new Uint8Array(e.memory.buffer, s, n).set(src);
    const r = e.ZSTD_compress(d, cap, s, n, level) >>> 0;
    if (e.ZSTD_isError(r)) throw new Error(`zstd: ZSTD_compress at level ${level}: ${cString(e, e.ZSTD_getErrorName(r) >>> 0)}`);
    return take(new Uint8Array(e.memory.buffer, d, r));
  } finally {
    if (d) e.free(d);
    if (s) e.free(s);
  }
}
