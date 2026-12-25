// SPDX-License-Identifier: MIT
// The library picker's thumbnails (Surface C Task 13, finding F6): every library texture shows whole in its 64 px square,
// at its own shape, and the seven 256 x 8192 sheets, which would be a sliver 2 px wide, cut into columns side by side.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { inColumns, LibraryThumbs, THUMB_PX, thumbPlan } from '../src/renderer/surface/library-picker';
import { TEXT } from '../src/shared/text';

/** An image whose texel (x, y) is [x, y low, y high, 255]. */
const coded = (w: number, h: number): Uint8Array => Uint8Array.from({ length: w * h * 4 }, (_, i) => {
  const p = i >> 2, y = Math.floor(p / w);
  return [p % w, y & 255, y >> 8, 255][i & 3]!;
});

describe('library thumbnails', () => {
  it('every library texture fills most of one side and at least a quarter of the other', () => {
    for (const t of api.TEXTURE_LIBRARY) {
      const { columns, ask } = thumbPlan(t.size[0], t.size[1]);
      const level = Math.max(0, Math.ceil(Math.log2(Math.max(t.size[0], t.size[1]) / ask)));
      const w = t.size[0] >> level, h = t.size[1] >> level;
      const c = columns > 1 ? inColumns(w, h, new Uint8Array(w * h * 4), columns) : { w, h };
      const shown = [(c.w / Math.max(c.w, c.h)) * THUMB_PX, (c.h / Math.max(c.w, c.h)) * THUMB_PX];
      expect(Math.min(...shown), `${t.id}`).toBeGreaterThanOrEqual(THUMB_PX / 4);
      // No coarser than the thumbnail it is drawn in, but for a square one at its own mip.
      expect(Math.max(c.w, c.h), `${t.id}`).toBeGreaterThanOrEqual(THUMB_PX / 2);
    }
    expect(thumbPlan(256, 256)).toEqual({ columns: 1, ask: 64 });
    expect(thumbPlan(512, 256)).toEqual({ columns: 1, ask: 64 });
    expect(thumbPlan(256, 8192)).toEqual({ columns: 6, ask: 512 });
  });

  it('a sheet cut into columns holds every texel once, the top first', () => {
    const [w, h] = [4, 130];
    const c = inColumns(w, h, coded(w, h), 6);
    expect([c.w, c.h]).toEqual([6 * 5 - 1, 22]);
    const seen: string[] = [];
    for (let col = 0; col < 6; col++) for (let y = 0; y < c.h; y++) for (let x = 0; x < w; x++) {
      const i = (y * c.w + col * 5 + x) * 4;
      if (c.px[i + 3] === 255) seen.push(`${c.px[i]},${c.px[i + 1]! + 256 * c.px[i + 2]!}`);
    }
    expect(seen).toEqual(Array.from({ length: h }, (_, y) => Array.from({ length: w }, (_, x) => `${x},${y}`)).flat());
    // A clear pixel between two columns.
    expect(c.px[4 * 4 + 3]).toBe(0);
  });

  it('the worker is asked for a mip that keeps the columns sharp', async () => {
    const asked: [number, number][] = [];
    const thumbs = new LibraryThumbs(async (id, max) => {
      asked.push([id, max]);
      return { ok: false, reason: 'missing' };
    });
    for (const id of [114, 120, 121, 123]) await thumbs.url(id);
    expect(asked).toEqual([[114, 64], [120, 64], [121, 64], [123, 512]]);
  });
});
