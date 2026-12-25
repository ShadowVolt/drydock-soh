// SPDX-License-Identifier: MIT
// A layer's thumbnail in the Layers list (Surface C Task 18B): its pixels at 64 px on the long side, kept for each layer
// file and made again only where tiles changed (a layer's tiles are copy-on-write, so a changed tile is a different
// object). A texel of the thumbnail is the average of a few texels of the layer under it, weighted by alpha, which is cheap
// enough to make 4,096 of them in a few milliseconds; a thumbnail made again after one stroke touches only the texels
// under the tiles it changed. No DOM: the panel draws the pixels on a canvas.
import type * as api from '@drydock-soh/core/api';

/** The long side of a thumbnail, in px. */
export const THUMB_PX = 64;
/** A tile's side in texels (core's TILE_PX). */
const TILE = 64;
/** Samples taken across and down the texels under one thumbnail texel. */
const SAMPLES = 3;

export interface Thumb {
  readonly w: number;
  readonly h: number;
  /** Straight RGBA, rows top first. */
  readonly px: Uint8ClampedArray;
}

interface Kept {
  raster: api.Raster;
  thumb: { w: number; h: number; px: Uint8ClampedArray };
}

/** The thumbnail's size for a raster `w` x `h`: the long side THUMB_PX, or the raster's own size when it is smaller. */
export function thumbSize(w: number, h: number): [number, number] {
  const k = Math.min(1, THUMB_PX / Math.max(w, h));
  return [Math.max(1, Math.round(w * k)), Math.max(1, Math.round(h * k))];
}

/** Layer files' thumbnails. */
export class ThumbCache {
  private readonly kept = new Map<string, Kept>();
  /** How many thumbnail texels were worked out in all: a test's way to see that a step touched only what it changed. */
  texels = 0;

  /**
   * File `file`'s thumbnail for `raster`. The same raster gives the same thumbnail at no cost; one with other tiles
   * works out the texels under the tiles that differ; one of another size starts over.
   */
  get(file: string, raster: api.Raster): Thumb {
    const had = this.kept.get(file);
    if (had && had.raster === raster) return had.thumb;
    const [tw, th] = thumbSize(raster.w, raster.h);
    const same = had && had.raster.w === raster.w && had.raster.h === raster.h;
    const thumb = same ? { w: tw, h: th, px: new Uint8ClampedArray(had.thumb.px) } : { w: tw, h: th, px: new Uint8ClampedArray(tw * th * 4) };
    if (!same) this.fill(thumb, raster, 0, 0, tw, th);
    else {
      // The texels under each tile that changed.
      const perRow = Math.ceil(raster.w / TILE);
      const sx = tw / raster.w, sy = th / raster.h;
      let box: [number, number, number, number] | null = null;
      raster.tiles.forEach((t, i) => {
        if (t === had.raster.tiles[i]) return;
        const x0 = (i % perRow) * TILE, y0 = Math.floor(i / perRow) * TILE;
        const b: [number, number, number, number] = [Math.floor(x0 * sx), Math.floor(y0 * sy), Math.min(tw, Math.ceil((x0 + TILE) * sx)), Math.min(th, Math.ceil((y0 + TILE) * sy))];
        box = box ? [Math.min(box[0], b[0]), Math.min(box[1], b[1]), Math.max(box[2], b[2]), Math.max(box[3], b[3])] : b;
      });
      if (box) this.fill(thumb, raster, box[0], box[1], box[2], box[3]);
    }
    this.kept.set(file, { raster, thumb });
    return thumb;
  }

  /** Drops the thumbnails of files `keep` doesn't name. */
  forgetExcept(keep: ReadonlySet<string>): void {
    for (const f of [...this.kept.keys()]) if (!keep.has(f)) this.kept.delete(f);
  }

  /** Works out thumbnail texels x0..x1, y0..y1 (exclusive ends) from `r`. */
  private fill(t: { w: number; h: number; px: Uint8ClampedArray }, r: api.Raster, x0: number, y0: number, x1: number, y1: number): void {
    const perRow = Math.ceil(r.w / TILE);
    const at = (x: number, y: number): number => {
      const tile = r.tiles[Math.floor(y / TILE) * perRow + Math.floor(x / TILE)];
      return tile ? ((y % TILE) * TILE + (x % TILE)) * 4 : -1;
    };
    for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) {
      // The texels this one stands for: from x * r.w / t.w to (x + 1) * r.w / t.w.
      let a = 0, rr = 0, gg = 0, bb = 0;
      for (let j = 0; j < SAMPLES; j++) for (let i = 0; i < SAMPLES; i++) {
        const px = Math.min(r.w - 1, Math.floor(((x + (i + 0.5) / SAMPLES) * r.w) / t.w));
        const py = Math.min(r.h - 1, Math.floor(((y + (j + 0.5) / SAMPLES) * r.h) / t.h));
        const o = at(px, py);
        if (o < 0) continue;
        const tile = r.tiles[Math.floor(py / TILE) * perRow + Math.floor(px / TILE)]!;
        const al = tile[o + 3]!;
        a += al;
        rr += tile[o]! * al;
        gg += tile[o + 1]! * al;
        bb += tile[o + 2]! * al;
      }
      const p = (y * t.w + x) * 4;
      if (a === 0) t.px.fill(0, p, p + 4);
      else {
        t.px[p] = rr / a;
        t.px[p + 1] = gg / a;
        t.px[p + 2] = bb / a;
        t.px[p + 3] = a / (SAMPLES * SAMPLES);
      }
      this.texels++;
    }
  }
}
