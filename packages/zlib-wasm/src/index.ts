// SPDX-License-Identifier: Zlib
// zlib 1.3.2's compressor as WebAssembly (zlib.wasm, embedded in zlib-wasm.bytes.ts), called as Qt's qCompress calls it
// in the game: compress2(dst, .., src, n, level) after a 4-byte length (OpenShoresMain@063e763
// src/lib/data/designs/aubpv2.cpp:133, 265, 305, 307 and OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:498).
// The game's client links vanilla zlib 1.3.2 (zlib1.dll), and these bytes are the same as its. No DOM or Node: only the
// WebAssembly global. The module is compiled and instantiated synchronously on first use and kept. A page's main thread
// refuses a synchronous compile of this size, so this is called only from workers, the tools and tests.
//
// The input goes through a buffer in the module a piece at a time, and the output comes out the same way (build/shim.c),
// so the module's memory stays at 2 MB whatever the input's size, and a size alone makes no copy of the stream.
//
// All a stream's state is in that memory. So the size of a large input is worked out from where it first differs from the
// large one before (`resumed`): the memory is kept every few pieces, and put back.
import { ZLIB_WASM_BASE64, ZLIB_WASM_SHA256 } from './zlib-wasm.bytes';

export { ZLIB_WASM_SHA256 };

/** The zlib release built into zlib.wasm. */
export const ZLIB_VERSION = '1.3.2';

/** qCompress's level when the game gives none: zlib's Z_DEFAULT_COMPRESSION, which is 6. */
export const DEFAULT_LEVEL = -1;

interface ZlibExports {
  readonly memory: WebAssembly.Memory;
  readonly _initialize?: () => void;
  readonly zlibVersion: () => number;
  readonly zw_in: () => number;
  readonly zw_out: () => number;
  readonly zw_in_size: () => number;
  readonly zw_out_size: () => number;
  readonly zw_start: (level: number) => number;
  readonly zw_give: (n: number) => void;
  readonly zw_run: (last: number) => number;
  readonly zw_end: () => void;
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

/** zlib.wasm's bytes, decoded from the embedded module (a new copy). */
export function zlibWasmBytes(): Uint8Array<ArrayBuffer> {
  return fromBase64(ZLIB_WASM_BASE64);
}

let instance: ZlibExports | null = null;

function zlib(): ZlibExports {
  if (instance) return instance;
  const module = new WebAssembly.Module(zlibWasmBytes());
  // Emscripten's notice that the memory grew; views are made fresh on every call, so there is nothing to do.
  const imports = { env: { emscripten_notify_memory_growth: (): void => {} } };
  const e = new WebAssembly.Instance(module, imports).exports as unknown as ZlibExports;
  e._initialize?.();
  instance = e;
  return e;
}

/** The module's zlibVersion(): '1.3.2'. */
export function zlibVersion(): string {
  const e = zlib();
  const mem = new Uint8Array(e.memory.buffer);
  let s = '';
  for (let i = e.zlibVersion() >>> 0; mem[i]; i++) s += String.fromCharCode(mem[i]!);
  return s;
}

/**
 * Compresses `src` and hands each piece of the stream to `take`, a view that holds only until `take` returns. With `from`,
 * the stream goes on from that mark, made of an input with the same bytes before it. `passed` is told of each place the
 * input was given up to, but the end.
 */
function run(src: Uint8Array, level: number, take: (piece: Uint8Array) => void, from?: Mark, passed?: (at: number) => void): void {
  // Level 0 only stores, and cuts its blocks by the buffers it is given: not compress2's bytes. The game never asks for it.
  if (!Number.isInteger(level) || level === 0 || level < -1 || level > 9) throw new RangeError(`zlib: the level is -1 or 1 to 9, not ${level}`);
  const e = zlib();
  const code = from ? 0 : e.zw_start(level);
  if (from) new Uint8Array(e.memory.buffer).set(from.memory);
  if (code !== 0) throw new Error(`zlib: deflateInit at level ${level}: error ${code}`);
  try {
    // zw_start makes the only allocations, so the memory's buffer stays the same from here on.
    const into = new Uint8Array(e.memory.buffer, e.zw_in() >>> 0, e.zw_in_size());
    const out = new Uint8Array(e.memory.buffer, e.zw_out() >>> 0, e.zw_out_size());
    let at = from?.at ?? 0;
    let last = false;
    while (!last) {
      const n = Math.min(into.length, src.length - at);
      into.set(src.subarray(at, at + n));
      at += n;
      last = at === src.length;
      e.zw_give(n);
      let made: number;
      do {
        made = e.zw_run(last ? 1 : 0);
        if (made < 0) throw new Error(`zlib: deflate at level ${level}: error ${made}`);
        if (made) take(out.subarray(0, made));
      } while (made === out.length);
      if (!last) passed?.(at);
    }
  } finally {
    e.zw_end();
  }
}

/**
 * How long compress2's zlib stream of `src` is at `level` (-1, which is 6, or 1 to 9). The stream itself is not kept.
 * Throws on a zlib error. For an empty `src` it is 8, but the game's qCompress makes no stream then: see qCompress.
 */
export function zlibSize(src: Uint8Array, level: number): number {
  if (src.length >= RESUME_FROM) return resumed(src, level);
  let n = 0;
  run(src, level, (piece) => { n += piece.length; });
  return n;
}

/** A stream part-way: the module's whole memory once the input's first `at` bytes were given, with `made` bytes out. */
interface Mark {
  readonly at: number;
  readonly made: number;
  readonly memory: Uint8Array;
}
/** The least input whose marks are kept. */
const RESUME_FROM = 4 << 20;
/** The input between two marks. A mark is 2 MB. */
const MARK_EVERY = 4 << 20;
/** The last large input, a copy, with its size and its marks in order. */
let before: { readonly level: number; readonly src: Uint8Array; readonly made: number; readonly marks: readonly Mark[] } | null = null;

/**
 * zlibSize of a large input, from the last mark before the first byte that isn't the last large input's. A design's
 * payload is asked for after every edit, and is the same up to the part edited; compressing 33 MB takes over 2 s. The
 * stream is the very same one, so the size is.
 */
function resumed(src: Uint8Array, level: number): number {
  const had = before?.level === level ? before : null;
  let same = 0;
  if (had) {
    const n = Math.min(src.length, had.src.length);
    while (same < n && src[same] === had.src[same]) same++;
    if (same === src.length && same === had.src.length) return had.made;
  }
  // The end of the input is given with the last piece, so a mark at the very end is of no use.
  const marks = had ? had.marks.filter((m) => m.at <= same && m.at < src.length) : [];
  const from = marks.at(-1);
  let made = from?.made ?? 0;
  let next = (from?.at ?? 0) + MARK_EVERY;
  before = null; // nothing half made is kept, should this throw
  run(src, level, (piece) => { made += piece.length; }, from, (at) => {
    if (at < next) return;
    marks.push({ at, made, memory: new Uint8Array(zlib().memory.buffer).slice() });
    next = at + MARK_EVERY;
  });
  let copy = had?.src;
  if (copy?.length === src.length) copy.set(src.subarray(same), same);
  else copy = src.slice();
  before = { level, src: copy, made, marks };
  return made;
}

/** compress2's zlib stream (RFC 1950) of `src` at `level` (-1, which is 6, or 1 to 9). Throws on a zlib error. */
export function zlibCompress(src: Uint8Array, level: number): Uint8Array<ArrayBuffer> {
  return stream(src, level, 0);
}

/**
 * What Qt's qCompress gives: the length of `src` in 4 bytes, the highest first, then compress2's stream. An empty `src`
 * gives the 4 bytes alone, all 0, with no stream after them.
 */
export function qCompress(src: Uint8Array, level: number = DEFAULT_LEVEL): Uint8Array<ArrayBuffer> {
  if (src.length === 0) return new Uint8Array(4);
  const out = stream(src, level, 4);
  new DataView(out.buffer).setUint32(0, src.length);
  return out;
}

/** The stream after `before` zero bytes. */
function stream(src: Uint8Array, level: number, before: number): Uint8Array<ArrayBuffer> {
  const pieces: Uint8Array[] = [];
  let n = before;
  run(src, level, (piece) => {
    pieces.push(piece.slice());
    n += piece.length;
  });
  const out = new Uint8Array(n);
  let at = before;
  for (const p of pieces) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}
