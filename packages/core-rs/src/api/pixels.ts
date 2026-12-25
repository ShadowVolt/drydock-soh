// SPDX-License-Identifier: MIT
// Paint pixels as tiles, told apart by object. It is TypeScript, since what
// it compares are this side's own objects, and a page merges tiles with no module.
import type { PixelDelta, Raster } from './types/api';

type Pixels = Readonly<Record<string, Raster>>;
/** A tile's side in texels. */
const TILE_PX = 64;

/** The changes from `before` to `after`, file by file in name order; tiles are compared as objects, never read. */
export function deltasOf(before: Pixels | undefined, after: Pixels | undefined): PixelDelta[] {
  const a = new Map(Object.entries(before ?? {})), b = new Map(Object.entries(after ?? {}));
  const out: PixelDelta[] = [];
  for (const file of [...new Set([...a.keys(), ...b.keys()])].sort()) {
    const [p, q] = [a.get(file), b.get(file)];
    if (p === q) continue;
    if (!q) {
      out.push({ file, w: 0, h: 0, tiles: [] });
      continue;
    }
    const old = p && p.w === q.w && p.h === q.h ? p.tiles : null;
    const tiles = q.tiles.flatMap((t, i): (readonly [number, Uint8Array | null])[] => (t === (old ? old[i]! : null) ? [] : [[i, t]]));
    if (!old || tiles.length) out.push({ file, w: q.w, h: q.h, tiles });
  }
  return out;
}

/** The tiles met lately, by a sum of what they hold. */
const met = new Map<number, WeakRef<Uint8Array>[]>();
let mostMet = 4096;
/**
 * `t`, or the tile met before that holds the same: each tile comes out of the module, or from another thread, as an object of
 * its own, and a layer filled with one color is a thousand of one tile.
 */
function shared(t: Uint8Array): Uint8Array {
  if (t.byteOffset % 4 || t.length % 4) return t;
  const words = (x: Uint8Array): Uint32Array => new Uint32Array(x.buffer, x.byteOffset, x.length / 4);
  const w = words(t);
  let sum = w.length;
  for (let i = 0; i < w.length; i++) sum = Math.imul(sum ^ w[i]!, 0x01000193);
  const list = (met.get(sum) ?? []).filter((r) => r.deref());
  for (const r of list) {
    const x = r.deref();
    if (x === t) return t;
    if (x && x.length === t.length && words(x).every((v, i) => v === w[i])) return x;
  }
  met.set(sum, [...list, new WeakRef(t)]);
  if (met.size > mostMet) {
    for (const [k, l] of met) if (!l.some((r) => r.deref())) met.delete(k);
    mostMet = Math.max(4096, 2 * met.size);
  }
  return t;
}

/** `p` after the changes `d`: the tiles they don't name stay the same objects. */
export function applyDeltas(p: Pixels | undefined, d: readonly PixelDelta[]): Record<string, Raster> {
  const out = new Map(Object.entries(p ?? {}));
  for (const { file, w, h, tiles } of d) {
    if (w === 0 && h === 0) {
      out.delete(file);
      continue;
    }
    const had = out.get(file);
    const next = had && had.w === w && had.h === h ? had.tiles.slice() : new Array<Uint8Array | null>(Math.ceil(w / TILE_PX) * Math.ceil(h / TILE_PX)).fill(null);
    for (const [i, t] of tiles) next[i] = t && shared(t);
    out.set(file, { w, h, tiles: next });
  }
  return Object.fromEntries(out);
}
