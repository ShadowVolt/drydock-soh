// SPDX-License-Identifier: MIT
// Layers made smaller for the picture shown while a slider moves (Surface C Task 18B): a large sheet drawn whole takes
// longer than the hand does, so it is drawn at a half, a quarter or an eighth of its size until the hand stops. A texel of
// the smaller one is the average of four under it, weighed by alpha. A layer's result is kept for as long as its pixels
// live. Pure: no DOM.
import type * as api from '@drydock-soh/core/api';

/** A tile's side in texels (core's TILE_PX). */
const TILE = 64;

/** The size of a `w` x `h` picture at one `k`th: 1 px a side at least. */
export const shrunk = (w: number, h: number, k: number): [number, number] => [Math.max(1, Math.round(w / k)), Math.max(1, Math.round(h / k))];

/** The two source texels, along one side of `n` texels, that stand for each of its `m` smaller ones. */
function picks(n: number, m: number): Int32Array {
  return Int32Array.from({ length: m * 2 }, (_, i) => Math.min(n - 1, Math.floor((((i >> 1) + (i & 1 ? 0.75 : 0.25)) * n) / m)));
}

const rasters = new WeakMap<api.Raster, Map<number, api.Raster>>();

/** Layer pixels `r` at one `k`th of their size, kept with them. */
export function shrinkRaster(r: api.Raster, k: number): api.Raster {
  const had = rasters.get(r)?.get(k);
  if (had) return had;
  const [w, h] = shrunk(r.w, r.h, k);
  const xs = picks(r.w, w), ys = picks(r.h, h);
  const from = Math.ceil(r.w / TILE), tw = Math.ceil(w / TILE), th = Math.ceil(h / TILE);
  const tiles: (Uint8Array | null)[] = new Array<Uint8Array | null>(tw * th).fill(null);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    let a = 0, red = 0, green = 0, blue = 0;
    for (let j = 0; j < 2; j++) for (let i = 0; i < 2; i++) {
      const sx = xs[x * 2 + i]!, sy = ys[y * 2 + j]!;
      const t = r.tiles[(sy >> 6) * from + (sx >> 6)];
      if (!t) continue;
      const p = ((sy & 63) * TILE + (sx & 63)) * 4, al = t[p + 3]!;
      a += al;
      red += t[p]! * al;
      green += t[p + 1]! * al;
      blue += t[p + 2]! * al;
    }
    if (a === 0) continue;
    const tile = (tiles[(y >> 6) * tw + (x >> 6)] ??= new Uint8Array(TILE * TILE * 4));
    const p = ((y & 63) * TILE + (x & 63)) * 4;
    tile[p] = Math.round(red / a);
    tile[p + 1] = Math.round(green / a);
    tile[p + 2] = Math.round(blue / a);
    tile[p + 3] = Math.round(a / 4);
  }
  const out: api.Raster = { w, h, tiles };
  const by = rasters.get(r) ?? new Map<number, api.Raster>();
  by.set(k, out);
  rasters.set(r, by);
  return out;
}

/** A whole `w` x `h` picture, `bytes` a texel (4: straight RGBA, 1: a mask), at the size shrunk gives for `k`: a new array each call. */
export function shrinkPicture(data: Uint8Array, w: number, h: number, bytes: 1 | 4, k: number): Uint8Array {
  const [tw, th] = shrunk(w, h, k);
  const xs = picks(w, tw), ys = picks(h, th);
  const out = new Uint8Array(tw * th * bytes);
  for (let y = 0; y < th; y++) for (let x = 0; x < tw; x++) {
    let a = 0, red = 0, green = 0, blue = 0;
    for (let j = 0; j < 2; j++) for (let i = 0; i < 2; i++) {
      const p = (ys[y * 2 + j]! * w + xs[x * 2 + i]!) * bytes;
      const al = data[p + bytes - 1]!;
      a += al;
      if (bytes === 1) continue;
      red += data[p]! * al;
      green += data[p + 1]! * al;
      blue += data[p + 2]! * al;
    }
    const p = (y * tw + x) * bytes;
    if (bytes === 4 && a > 0) {
      out[p] = Math.round(red / a);
      out[p + 1] = Math.round(green / a);
      out[p + 2] = Math.round(blue / a);
    }
    out[p + bytes - 1] = Math.round(a / 4);
  }
  return out;
}

const laid = new WeakMap<Uint8Array, Map<number, Uint8Array>>();

/** Whether layer pixels, or a laid-out mask or gradient, have been made smaller by `k` already: asking for them again costs nothing. */
export const hasShrunk = (x: api.Raster | Uint8Array, k: number): boolean => (x instanceof Uint8Array ? laid.get(x) : rasters.get(x))?.has(k) === true;

/** A laid-out mask or gradient (never changed in place) at one `k`th, kept with it. */
export function shrinkLaid(data: Uint8Array, w: number, h: number, bytes: 1 | 4, k: number): Uint8Array {
  const by = laid.get(data) ?? new Map<number, Uint8Array>();
  let out = by.get(k);
  if (!out) by.set(k, (out = shrinkPicture(data, w, h, bytes, k)));
  laid.set(data, by);
  return out;
}
