// SPDX-License-Identifier: MIT
// Reading and measuring pictures (rust/src/geometry/picture.rs): pictures drawn here, whose edges are known.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import * as api from '../../src/api/index';
import { SohError } from '../../src/errors';

type Color = readonly [number, number, number] | readonly [number, number, number, number];
const PAPER: Color = [230, 232, 235], RED: Color = [200, 30, 30], BLACK: Color = [0, 0, 0], WHITE: Color = [255, 255, 255];

/** A picture by its pixels' colors. */
function drawn(w: number, h: number, at: (x: number, y: number) => Color): Uint8Array {
  const px = new Uint8Array(w * h * 4);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    const c = at(x, y);
    px.set([c[0], c[1], c[2], c[3] ?? 255], (y * w + x) * 4);
  }
  return api.pixelsPng(w, h, px);
}
/** How much of pixel n lies between a and b. */
const share = (n: number, a: number, b: number): number => Math.max(0, Math.min(n + 1, b) - Math.max(n, a));
const mix = (a: Color, b: Color, k: number): Color => [0, 1, 2].map((i) => Math.round(a[i]! + (b[i]! - a[i]!) * k)) as unknown as Color;
/** Red boxes on paper, [x0, y0, x1, y1] each, their edges as soft as the pixels they cut. */
const boxes = (w: number, h: number, ...list: [number, number, number, number][]): Uint8Array =>
  drawn(w, h, (x, y) => mix(PAPER, RED, list.reduce((k, [a, b, c, d]) => k + share(x, a, c) * share(y, b, d), 0)));

/** The drawing the JPEG holds: a red box and a smaller blue one. */
const drawing = drawn(200, 100, (x, y) => (x >= 40 && x < 120 && y >= 20 && y < 70 ? RED : x >= 150 && x < 170 && y >= 60 && y < 80 ? [30, 60, 180] : PAPER));
const jpeg = new Uint8Array(readFileSync(new URL('../fixtures/drawing.jpg', import.meta.url)));
/** The JPEG with an EXIF note of how the camera was held. */
function turned(orientation: number, big = false): Uint8Array {
  const n16 = (n: number): number[] => (big ? [n >> 8, n & 255] : [n & 255, n >> 8]);
  const n32 = (n: number): number[] => (big ? [0, 0, ...n16(n)] : [...n16(n), 0, 0]);
  const tiff = [...(big ? [0x4d, 0x4d] : [0x49, 0x49]), ...n16(42), ...n32(8), ...n16(1), ...n16(0x112), ...n16(3), ...n32(1), ...n16(orientation), 0, 0, ...n32(0)];
  const body = [0x45, 0x78, 0x69, 0x66, 0, 0, ...tiff];
  return Uint8Array.from([0xff, 0xd8, 0xff, 0xe1, 0, body.length + 2, ...body, ...jpeg.subarray(2)]);
}
const pixel = (p: { width: number; pixels: Uint8Array }, x: number, y: number): number[] => [...p.pixels.subarray((y * p.width + x) * 4, (y * p.width + x) * 4 + 4)];
const near = (a: readonly number[], b: readonly number[], by: number): void => a.forEach((v, i) => expect(Math.abs(v - b[i]!), `${a} and ${b}`).toBeLessThanOrEqual(by));
const outlined = (r: ReturnType<typeof api.pictureOutline>) => {
  if ('unclear' in r) throw new Error(r.unclear);
  return r;
};
/** Even noise, the same each run. */
function noise(seed: number): () => number {
  let s = seed;
  return () => ((s = (Math.imul(s, 1103515245) + 12345) >>> 0) >>> 8) / 2 ** 24;
}

describe('reading a picture', () => {
  it('reads a PNG and a JPEG alike', () => {
    const [a, b] = [api.readPicture(drawing), api.readPicture(jpeg)];
    for (const p of [a, b]) expect([p.width, p.height, p.pixels.length]).toEqual([200, 100, 80000]);
    expect(pixel(a, 80, 45)).toEqual([...RED, 255]);
    near(pixel(b, 80, 45), pixel(a, 80, 45), 8);
    near(pixel(b, 160, 70), pixel(a, 160, 70), 8);
    expect(api.pictureSize(drawing)).toEqual([200, 100]);
    expect(api.pictureSize(jpeg)).toEqual([200, 100]);
  });

  it('turns a photo upright', () => {
    for (const big of [false, true]) {
      const photo = turned(6, big);
      expect(api.pictureSize(photo)).toEqual([100, 200]);
      const p = api.readPicture(photo);
      expect([p.width, p.height]).toEqual([100, 200]);
      // A quarter turn clockwise: (x, y) goes to (100 - 1 - y, x).
      near(pixel(p, 99 - 45, 80), [...RED, 255], 8);
      near(pixel(p, 99 - 70, 160), [30, 60, 180, 255], 8);
    }
    // Where the blue box's middle (160, 70) goes for each way a camera is held.
    const at: Record<number, [number, number]> = { 1: [160, 70], 2: [39, 70], 3: [39, 29], 4: [160, 29], 5: [70, 160], 6: [29, 160], 7: [29, 39], 8: [70, 39] };
    for (const [way, [x, y]] of Object.entries(at)) near(pixel(api.readPicture(turned(Number(way))), x, y), [30, 60, 180, 255], 8);
    expect(api.pictureSize(turned(99))).toEqual([200, 100]);
  });

  it('reads a region, and a smaller size of it', () => {
    const cut = api.readPicture(drawing, { region: [110, 10, 20, 20] });
    expect([cut.width, cut.height]).toEqual([20, 20]);
    expect(pixel(cut, 9, 10)).toEqual([...RED, 255]);
    expect(pixel(cut, 10, 10)).toEqual([...PAPER, 255]);
    const small = api.readPicture(drawing, { maxSide: 50 });
    expect([small.width, small.height]).toEqual([50, 25]);
    expect(pixel(small, 20, 11)).toEqual([...RED, 255]);
    expect(api.readPicture(drawing, { maxSide: 5000 }).width).toBe(200);
  });

  it('lays clear pixels over white, and keeps how clear they were', () => {
    const p = api.readPicture(drawn(4, 1, (x) => [0, 0, 0, [0, 128, 255, 255][x]!]));
    expect(pixel(p, 0, 0)).toEqual([255, 255, 255, 0]);
    near(pixel(p, 1, 0), [127, 127, 127, 128], 1);
    expect(pixel(p, 2, 0)).toEqual([0, 0, 0, 255]);
  });
});

describe('edges along a line', () => {
  it('finds an edge to a tenth of a pixel', () => {
    for (const [a, b] of [[40.7, 90.3], [40.5, 90.9], [40, 91], [40.05, 90.65]] as const) {
      const e = api.pictureEdges(boxes(160, 40, [a, 5, b, 35]), [0, 20.5], [160, 20.5]);
      expect(e.length).toBe(2);
      expect(Math.abs(e[0]!.along - a)).toBeLessThanOrEqual(0.1);
      expect(Math.abs(e[1]!.along - b)).toBeLessThanOrEqual(0.1);
      near(e[0]!.before, PAPER, 1);
      near(e[0]!.after, RED, 1);
      near(e[1]!.before, RED, 1);
    }
  });

  it('finds the middle of a blurred edge, and both sides of a thin line', () => {
    const blur = drawn(100, 5, (x) => mix(PAPER, RED, Math.max(0, Math.min(1, (x + 0.5 - 40) / 12))));
    const e = api.pictureEdges(blur, [0, 2.5], [100, 2.5]);
    expect(e.length).toBe(1);
    expect(Math.abs(e[0]!.along - 46)).toBeLessThanOrEqual(0.1);
    for (const wide of [1, 2, 3, 5]) {
      const line = api.pictureEdges(boxes(100, 5, [40, 0, 40 + wide, 5]), [0, 2.5], [100, 2.5]).map((x) => x.along);
      near(line, [40, 40 + wide], 0.1);
      expect(line.length).toBe(2);
    }
  });

  it("gives a slanted line's edges in order", () => {
    const from = [10, 5] as [number, number], to = [150, 75] as [number, number];
    const e = api.pictureEdges(boxes(160, 80, [40, 0, 60, 80], [90, 0, 130, 80]), from, to);
    const long = Math.hypot(140, 70);
    expect(e.length).toBe(4);
    [40, 60, 90, 130].forEach((x, i) => {
      expect(Math.abs(e[i]!.at[0] - x)).toBeLessThanOrEqual(0.15);
      expect(e[i]!.along).toBeGreaterThan(e[i - 1]?.along ?? 0);
      near(e[i]!.at, [10 + (140 / long) * e[i]!.along, 5 + (70 / long) * e[i]!.along], 0.1);
    });
  });

  it('counts a change as an edge by its strength, and keeps steps of the same way apart', () => {
    const steps = drawn(100, 4, (x) => (x < 30 ? [100, 100, 100] : x < 50 ? [112, 112, 112] : x < 70 ? [160, 160, 160] : [240, 240, 240]));
    expect(api.pictureEdges(steps, [0, 2], [100, 2]).map((e) => Math.round(e.along))).toEqual([50, 70]);
    expect(api.pictureEdges(steps, [0, 2], [100, 2], { contrast: 15 }).map((e) => Math.round(e.along))).toEqual([30, 50, 70]);
    expect(api.pictureEdges(steps, [0, 2], [100, 2], { contrast: 120 }).map((e) => Math.round(e.along))).toEqual([70]);
  });

  it('finds the same edges in a JPEG, and under a little noise', () => {
    near(api.pictureEdges(jpeg, [0, 45.5], [200, 45.5]).map((e) => e.along), [40, 120], 0.3);
    const r = noise(7);
    const grain = drawn(160, 40, (x) => mix(PAPER, RED, share(x, 40, 90)).map((v) => Math.max(0, Math.min(255, Math.round(v + (r() - 0.5) * 12)))) as unknown as Color);
    const e = api.pictureEdges(grain, [0, 20.5], [160, 20.5]);
    expect(e.length).toBe(2);
    near(e.map((x) => x.along), [40, 90], 0.3);
  });
});

describe('an outline by stations', () => {
  const two = boxes(160, 80, [40, 10, 60, 70], [90, 10, 130, 70]);

  it('keeps the gaps', () => {
    const r = outlined(api.pictureOutline(two, { along: 'rows', stations: 5 }));
    near(r.background, PAPER, 1);
    expect(r.unsure).toBe(0);
    expect(r.stations.length).toBe(5);
    for (const s of r.stations) {
      expect(s.spans.length).toBe(2);
      near(s.spans.flat(), [40, 60, 90, 130], 1);
    }
    const c = outlined(api.pictureOutline(two, { along: 'columns', every: 10 }));
    expect(c.stations.map((s) => s.at)).toEqual([40.5, 50.5, 60.5, 70.5, 80.5, 90.5, 100.5, 110.5, 120.5]);
    expect(c.stations.map((s) => s.spans.length)).toEqual([1, 1, 0, 0, 0, 1, 1, 1, 1]);
    near(c.stations[0]!.spans.flat(), [10, 70], 1);
  });

  it('says which gaps may be pale parts of the shape', () => {
    // A dark hull with a pale panel, a few levels off the paper, and beside it a hole that is paper.
    const hull = drawn(200, 60, (x, y) => {
      if (x < 20 || x >= 180 || y < 10 || y >= 50) return WHITE;
      if (x >= 60 && x < 80) return [246, 246, 244];
      return x >= 110 && x < 130 ? WHITE : [90, 95, 100];
    });
    const s = outlined(api.pictureOutline(hull, { along: 'rows', stations: 3 })).stations[1]!;
    near(s.spans.flat(), [20, 60, 80, 110, 130, 180], 1);
    expect(s.faint.length).toBe(1);
    near(s.faint[0]!, [60, 80], 1);
    // A lower contrast takes the panel in, and leaves the hole.
    const low = outlined(api.pictureOutline(hull, { along: 'rows', stations: 3, contrast: 8 })).stations[1]!;
    near(low.spans.flat(), [20, 110, 130, 180], 1);
    expect(low.faint).toEqual([]);
  });

  it('reads soft ends to less than a pixel', () => {
    const r = outlined(api.pictureOutline(boxes(160, 80, [40.7, 10, 90.3, 70]), { along: 'rows', stations: 1 }));
    near(r.stations[0]!.spans.flat(), [40.7, 90.3], 0.1);
  });

  it('has 24 stations when none are asked for', () => {
    const r = outlined(api.pictureOutline(two, { along: 'columns' }));
    expect(r.stations.length).toBe(24);
    expect(r.stations[0]!.at).toBe(40.5);
    expect(r.stations[23]!.at).toBe(129.5);
    expect(r.stations[0]!.spans.length).toBe(1);
    expect(r.stations[23]!.spans.length).toBe(1);
    // No more than the shape has rows.
    expect(outlined(api.pictureOutline(boxes(60, 60, [20, 20, 40, 30]), { along: 'rows' })).stations.length).toBe(10);
    const part = outlined(api.pictureOutline(two, { along: 'columns', range: [100, 110], stations: 2 }));
    expect(part.stations.map((s) => s.at)).toEqual([100.5, 109.5]);
  });

  it('goes by the background it is given', () => {
    const inside = outlined(api.pictureOutline(two, { along: 'rows', stations: 1, background: [50, 40] }));
    near(inside.background, RED, 1);
    near(inside.stations[0]!.spans.flat(), [0, 40, 60, 90, 130, 160], 1);
  });

  it('says when it can\'t tell', () => {
    const r = noise(3);
    const mess = drawn(160, 120, (x, y) => [0, 1, 2].map(() => Math.round(60 + (x + y) / 4 + (r() - 0.5) * 60)) as unknown as Color);
    const said = api.pictureOutline(mess, { along: 'rows' });
    expect(said).toEqual({ unclear: expect.any(String) });
    // A glow that fades into the dark has no edge, though the corners agree.
    const glow = drawn(160, 160, (x, y) => mix([10, 10, 10], [200, 200, 200], Math.max(0, 1 - Math.hypot(x - 80, y - 80) / 78)));
    expect(api.pictureOutline(glow, { along: 'rows' })).toHaveProperty('unclear');
    // The noise alone, with a background given.
    expect(api.pictureOutline(mess, { along: 'rows', background: [80, 60] })).toHaveProperty('unclear');
    expect(api.pictureOutline(drawn(20, 20, () => PAPER), { along: 'rows' })).toHaveProperty('unclear');
    // A photo a little out of focus is clear.
    const soft = drawn(160, 60, (x) => mix(PAPER, RED, Math.max(0, Math.min(1, (x + 0.5 - 40) / 8)) - Math.max(0, Math.min(1, (x + 0.5 - 100) / 8))));
    near(outlined(api.pictureOutline(soft, { along: 'rows', stations: 1 })).stations[0]!.spans.flat(), [42, 106], 2);
  });

  it('reads a clear picture as laid over white', () => {
    const clear = drawn(100, 40, (x) => (x >= 30 && x < 60 ? [0, 0, 0, 255] : [0, 0, 0, 0]));
    const r = outlined(api.pictureOutline(clear, { along: 'rows', stations: 1 }));
    expect(r.background).toEqual([255, 255, 255]);
    near(r.stations[0]!.spans.flat(), [30, 60], 0.1);
  });
});

describe('a region enlarged', () => {
  it('enlarges without smoothing', () => {
    const board = drawn(12, 12, (x, y) => ((x + y) % 2 ? BLACK : WHITE));
    const p = api.readPicture(api.pictureZoom(board, [4, 4, 4, 4]));
    expect(Math.max(p.width, p.height)).toBeLessThanOrEqual(1024);
    expect(p.height).toBeGreaterThan(900);
    // The ruler is along the top and the left; the picture's area is the rest.
    let each = 0;
    while (pixel(p, p.width - 1 - each, p.height - 1)[0] === pixel(p, p.width - 1, p.height - 1)[0]) each++;
    expect(each).toBeGreaterThan(200);
    const [x0, y0] = [p.width - 4 * each, p.height - 4 * each];
    expect(x0).toBeGreaterThan(8);
    expect(y0).toBeGreaterThan(8);
    const colors = new Set<string>();
    for (let y = 0; y < 4 * each; y++) for (let x = 0; x < 4 * each; x++) {
      const c = pixel(p, x0 + x, y0 + y);
      colors.add(c.join());
      if (c[0] !== ((Math.floor(x / each) + Math.floor(y / each)) % 2 ? 0 : 255)) throw new Error(`${x}, ${y} is ${c}`);
    }
    expect([...colors].sort()).toEqual(['0,0,0,255', '255,255,255,255']);
    const dark = (from: [number, number], w: number, h: number): boolean => {
      for (let y = from[1]; y < from[1] + h; y++) for (let x = from[0]; x < from[0] + w; x++) if (pixel(p, x, y)[0]! < 128) return true;
      return false;
    };
    expect(dark([x0, 0], 4 * each, y0 - 1)).toBe(true);
    expect(dark([0, y0], x0 - 1, 4 * each)).toBe(true);
  });

  it('shows a large region smaller, and keeps to the size asked for', () => {
    const large = drawn(1600, 400, (x) => (x < 800 ? BLACK : WHITE));
    for (const maxSide of [1024, 300]) {
      const [w, h] = api.pngSize(api.pictureZoom(large, [0, 0, 1600, 400], { maxSide }));
      expect(w).toBeLessThanOrEqual(maxSide);
      expect(w).toBeGreaterThan(maxSide * 0.9);
      expect(h).toBeLessThan(w / 2);
    }
    expect(api.pngSize(api.pictureZoom(turned(6), [0, 0, 100, 200]))[1]).toBeGreaterThan(800);
  });
});

it('a JPEG is kept as a PNG by resizeToLimit', () => {
  for (const limit of [4096, 50]) {
    const { png, from, to } = api.resizeToLimit(turned(6), limit);
    expect([from, to]).toEqual([[100, 200], limit > 200 ? [100, 200] : [25, 50]]);
    expect(api.pngSize(png)).toEqual(to);
    const p = api.readPicture(png);
    near(pixel(p, Math.floor(p.width * 0.54), Math.floor(p.height * 0.4)), [...RED, 255], 8);
  }
});

describe('a picture that can\'t be read', () => {
  const refused = (f: () => unknown): string => {
    try {
      f();
    } catch (e) {
      expect(e).toBeInstanceOf(SohError);
      expect(api.pngSize(drawing)).toEqual([200, 100]);
      return (e as Error).message;
    }
    throw new Error('not refused');
  };

  it('refuses', () => {
    refused(() => api.readPicture(drawing.subarray(0, drawing.length >> 1)));
    refused(() => api.readPicture(jpeg.subarray(0, 40)));
    expect(refused(() => api.readPicture(jpeg.subarray(0, jpeg.length >> 1)))).toMatch(/cut short/);
    expect(refused(() => api.readPicture(new TextEncoder().encode('Notes on the ship, and nothing else.')))).toMatch(/PNG or JPEG/);
    refused(() => api.readPicture(new Uint8Array(0)));
    for (const region of [[190, 0, 20, 20], [-1, 0, 5, 5], [0, 0, 0, 5], [0, 0, NaN, 5]] as [number, number, number, number][]) {
      expect(refused(() => api.readPicture(drawing, { region }))).toMatch(/region/);
      expect(refused(() => api.pictureZoom(drawing, region))).toMatch(/region/);
    }
    expect(refused(() => api.pictureEdges(drawing, [5, 5], [5, 5]))).toMatch(/same place/);
    expect(refused(() => api.pictureEdges(drawing, [5, 5], [201, 5]))).toMatch(/outside the picture/);
    expect(refused(() => api.pictureEdges(drawing, [5, 5], [50, 5], { contrast: 0 }))).toMatch(/contrast/);
    expect(refused(() => api.pictureOutline(drawing, { along: 'rows', stations: 3, every: 4 }))).toMatch(/stations or every/);
    expect(refused(() => api.pictureOutline(drawing, { along: 'rows', stations: 0 }))).toMatch(/stations/);
    expect(refused(() => api.pictureOutline(drawing, { along: 'rows', every: 0.01 }))).toMatch(/every/);
    expect(refused(() => api.pictureOutline(drawing, { along: 'rows', range: [50, 20] }))).toMatch(/range/);
    expect(refused(() => api.pictureOutline(drawing, { along: 'rows', background: [500, 5] }))).toMatch(/outside the picture/);
    expect(refused(() => api.pictureOutline(drawing, { along: 'sideways' as never }))).toMatch(/rows or columns/);
  });

  it('refuses a huge one by its header', () => {
    const huge = jpeg.slice();
    const at = huge.findIndex((b, i) => b === 0xff && huge[i + 1] === 0xc0);
    huge.set([0xff, 0xff, 0xff, 0xff], at + 5);
    expect(refused(() => api.readPicture(huge))).toMatch(/too large/);
    const wide = drawing.slice();
    new DataView(wide.buffer).setUint32(16, 60000);
    new DataView(wide.buffer).setUint32(20, 60000);
    expect(refused(() => api.readPicture(wide))).toMatch(/too large/);
  });

  it('refuses or reads a damaged JPEG, and never breaks', () => {
    const r = noise(11);
    for (let i = 0; i < 400; i++) {
      const bad = jpeg.slice(0, i % 3 ? jpeg.length : Math.floor(r() * jpeg.length));
      for (let k = 0; k < 1 + (i % 5); k++) bad[2 + Math.floor(r() * (bad.length - 2))] = Math.floor(r() * 256);
      try {
        const p = api.readPicture(bad);
        expect(p.pixels.length).toBe(p.width * p.height * 4);
      } catch (e) {
        expect((e as Error).message).toMatch(/^readPicture: /);
        expect(e).toBeInstanceOf(SohError);
      }
    }
    expect(api.pngSize(drawing)).toEqual([200, 100]);
  });
});
