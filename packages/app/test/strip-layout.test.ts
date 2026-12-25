// SPDX-License-Identifier: MIT
// Where the picture and the rows of its strips stand (surface/pane/strip-layout.ts), the shapes between them (strip-shapes.ts), and
// lines of faces put back onto the picture (folded.ts).
import { describe, expect, it } from 'vitest';
import { folded } from '../src/renderer/surface/pane/folded';
import { paneRows, PIECES, rowRoom, spread, stripLayout } from '../src/renderer/surface/pane/strip-layout';
import { dimmed, shapeAt, shapesOf } from '../src/renderer/surface/pane/strip-shapes';
import { sampleUse } from './helpers/trim-use';

const FOUR = [[0, 256], [256, 320], [320, 384], [384, 1024]] as const;
/** `n` strips of one height on a picture `h` px high. */
const even = (n: number, h: number) => Array.from({ length: n }, (_, i) => [(i * h) / n, ((i + 1) * h) / n] as const);

describe('places in order', () => {
  it('stay where they would be, but for those that would overlap', () => {
    expect(spread([10, 12, 14, 100], 20, 10, 190)).toEqual([10, 30, 50, 100]);
    expect(spread([5, 50, 52, 300], 20, 15, 200)).toEqual([15, 41, 61, 200]);
    expect(spread([], 20, 0, 100)).toEqual([]);
  });
  it('run on past the end when they do not fit', () => expect(spread([50, 50, 50], 40, 10, 60)).toEqual([10, 50, 90]));
});

describe('the layout', () => {
  it('stands the picture at the left and each row by its strip', () => {
    const l = stripLayout({ w: 1000, h: 600, size: [256, 1024], rows: FOUR, editing: false });
    expect([l.picture, l.listX, l.rowH, l.tops]).toEqual([[14, 32, 138.5, 554], 225, 50, [76.25, 155.125, 205.125, 387.875]]);
    expect([l.right, l.listW, l.scrollMost, l.wide, l.slim]).toEqual([153, 775, 0, true, false]);
  });

  it('has the picture at one place and size, looking and editing', () => {
    const at = (editing: boolean) => stripLayout({ w: 1180, h: 940, size: [256, 2048], rows: even(22, 2048), editing });
    const [look, edit] = [at(false), at(true)];
    expect(look.picture).toEqual([14, 32, 111.75, 894]);
    expect(edit.picture).toEqual(look.picture);
    expect([look.listX, look.rowH, edit.listX, edit.rowH]).toEqual([198, 41, 890, 34]);
    // While faces are laid the picture repeats up to the shapes.
    expect([look.right, edit.right]).toEqual([126, 864]);
  });

  it('gives up the bars in a narrow pane', () => {
    const l = stripLayout({ w: 560, h: 600, size: [256, 2048], rows: even(22, 2048), editing: false });
    expect([l.listX, l.rowH, l.wide]).toEqual([123, 25, false]);
  });

  it('keeps the picture of a sheet as wide as it is high large', () => {
    const l = stripLayout({ w: 900, h: 800, size: [1024, 1024], rows: even(7, 1024), editing: false });
    expect([l.slim, l.picture, l.listX]).toEqual([true, [14, 32, 524, 524], 610]);
    expect(stripLayout({ w: 900, h: 800, size: [1024, 1024], rows: even(7, 1024), editing: true }).picture).toEqual(l.picture);
  });

  it('scrolls rows that do not fit, and never makes one lower than 22 px', () => {
    const l = stripLayout({ w: 560, h: 600, size: [256, 2048], rows: even(60, 2048), editing: false });
    expect([l.rowH, l.scrollMost, l.tops[0], l.tops[59]]).toEqual([22, 758, 32, 32 + 59 * 22]);
  });

  it('holds in a pane too small for all of it, and with no rows', () => {
    const l = stripLayout({ w: 120, h: 60, size: [1024, 1024], rows: even(3, 1024), editing: true });
    for (const v of [...l.picture, l.listX, l.listW, l.right, ...l.tops]) expect(Number.isFinite(v) && v >= 0).toBe(true);
    expect(stripLayout({ w: 1000, h: 600, size: [256, 1024], rows: [], editing: false })).toMatchObject({ picture: [14, 32, 138.5, 554], tops: [], scrollMost: 0 });
  });

  it('leaves more free under the rows when more stands there, and the picture stays', () => {
    const at = (foot?: number) => stripLayout({ w: 560, h: 600, size: [256, 2048], rows: even(22, 2048), editing: true, ...(foot === undefined ? {} : { foot }) });
    expect(at(120).picture).toEqual(at().picture);
    expect(at(120).tops.at(-1)! + at(120).rowH).toBeLessThanOrEqual(600 - 120 + at(120).scrollMost);
  });
});

describe('the rows', () => {
  it('are the strips from the top down, numbered, and one for all pieces by the middle of what they take', () => {
    const rows = paneRows(sampleUse().places);
    expect(rows.map((r) => [r.id, r.no, r.span])).toEqual([['band-1', 1, [0, 64]], ['band-2', 2, [80, 96]], ['band-3', 3, [112, 240]], [PIECES, null, [244, 254]]]);
    const rect = (y: number, h: number) => [0, y, 64, h] as const;
    const mixed = paneRows([{ id: 'c', kind: 'strip', rect: rect(200, 20) }, { id: 'a', kind: 'strip', rect: rect(0, 20) }, { id: 'p', kind: 'piece', rect: rect(40, 10) }, { id: 'q', kind: 'piece', rect: rect(100, 10) }]);
    expect(mixed.map((r) => r.id)).toEqual(['a', PIECES, 'c']);
    expect(mixed[1]!.span).toEqual([40, 110]);
  });
});

describe('the room in a row', () => {
  /** What is left for what a strip is on: the list less its right margin, the columns and 8 px between two of them. */
  const left = (listW: number, x: ReturnType<typeof rowRoom>) => listW - 8 - x.pic - x.no - x.area - x.laid - 8 * (x.laid ? 4 : 3);
  const need = { what: 118, area: 45 };
  it('has bars in a wide pane, and gives them up before a use is cut', () => {
    expect(rowRoom({ listW: 775, wide: true, slim: false }, need)).toEqual({ pic: 92, no: 20, area: 176, laid: 96, bars: true });
    expect(rowRoom({ listW: 500, wide: true, slim: false }, need)).toEqual({ pic: 92, no: 20, area: 45, laid: 92, bars: false });
  });
  it('gives the area only what it needs in a narrow pane, and lets how it is laid go first', () => {
    // The pane of a window of 1280 x 720: 468 px, of which the rows have 357.
    const at = rowRoom({ listW: 357, wide: false, slim: false }, need);
    expect(at).toEqual({ pic: 54, no: 20, area: 45, laid: 0, bars: false });
    expect(left(357, at)).toBeGreaterThanOrEqual(need.what);
    expect(rowRoom({ listW: 437, wide: false, slim: false }, need).laid).toBe(92);
    expect(rowRoom({ listW: 230, wide: false, slim: false }, need).pic).toBe(36);
  });
  it('is short beside a sheet as wide as it is high', () => expect(rowRoom({ listW: 268, wide: false, slim: true }, need)).toEqual({ pic: 36, no: 16, area: 52, laid: 0, bars: false }));
});

describe('what falls back', () => {
  const rows = paneRows([{ id: 'a', kind: 'strip', rect: [0, 0, 64, 40] }, { id: 'p', kind: 'piece', rect: [0, 60, 20, 30] }, { id: 'q', kind: 'piece', rect: [40, 80, 20, 30] }]);
  const on = (lit: string[], used: string[] = []) => dimmed({ rows, lit: new Set(lit), used: new Set(used) });
  it('is nothing while nothing is lit', () => expect(on([])).toEqual({ rows: [], kept: [] }));
  it('is all that lies beside a lit piece, also what no face shows and so no piece is', () => {
    // From the first row of the pieces to the last, from side to side, but for the lit one.
    expect(on(['p'])).toEqual({ rows: [[0, 40], [60, 110]], kept: [{ strip: false, rect: [0, 60, 20, 30] }] });
  });
  it('is never a strip that holds picked faces', () => expect(on(['p'], ['a']).kept).toEqual([{ strip: true, rect: [0, 0, 64, 40] }, { strip: false, rect: [0, 60, 20, 30] }]));
});

describe('the shapes', () => {
  const u = sampleUse();
  const rows = paneRows(u.places);
  const layout = stripLayout({ w: 1000, h: 600, size: u.size, rows: rows.map((r) => r.span), editing: false });
  const shown = { picture: layout.picture, size: u.size, layout, rows, editing: false, fans: true, scroll: 0 };

  it('run from the strip on the picture to its row', () => {
    const [a] = shapesOf(shown);
    const k = layout.picture[3] / 256;
    expect(a).toMatchObject({ id: 'band-1', x0: layout.right, x1: layout.listX, a: 32, b: 32 + 64 * k });
    expect(a!.c).toBeGreaterThanOrEqual(layout.tops[0]!);
    expect(a!.d).toBeLessThanOrEqual(layout.tops[0]! + layout.rowH);
  });

  it('are found under the pointer all along', () => {
    const shapes = shapesOf(shown);
    for (const s of shapes) for (const k of [0.01, 0.25, 0.5, 0.75, 0.99]) {
      const e = k * k * (3 - 2 * k);
      const [top, bottom] = [s.a + (s.c - s.a) * e, s.b + (s.d - s.b) * e];
      expect(shapeAt(shapes, [s.x0 + (s.x1 - s.x0) * k, (top + bottom) / 2])).toBe(s.id);
    }
    expect(shapeAt(shapes, [layout.right - 1, 60])).toBeNull();
  });

  it('follow the rows as they scroll, and are gone while the pieces are chosen from', () => {
    expect(shapesOf({ ...shown, scroll: 44 })[2]!.d).toBe(shapesOf(shown)[2]!.d - 44);
    expect(shapesOf({ ...shown, fans: false })).toEqual([]);
  });
});

describe('lines put back onto the picture', () => {
  const lines = (...at: number[]) => {
    const got = folded(at);
    return Array.from({ length: got.length / 4 }, (_, i) => [...got.subarray(i * 4, i * 4 + 4)].map((v) => Number(v.toFixed(4))));
  };
  it('are cut where they leave it', () => expect(lines(0.5, 0.25, 2.5, 0.25)).toEqual([[0.5, 0.25, 1, 0.25], [0, 0.25, 1, 0.25], [0, 0.25, 0.5, 0.25]]));
  it('stay as they are inside it, also along its sides', () => {
    expect(lines(0.2, 0.3, 0.4, 0.9)).toEqual([[0.2, 0.3, 0.4, 0.9]]);
    expect(lines(0, 1, 1, 1)).toEqual([[0, 1, 1, 1]]);
    expect(lines(1, 0, 1, 1)).toEqual([[1, 0, 1, 1]]);
  });
  it('come back from the left and from below too', () => expect(lines(-0.25, -0.5, -0.25, 0.5)).toEqual([[0.75, 0.5, 0.75, 1], [0.75, 0, 0.75, 0.5]]));
  it('leave out what is no number', () => expect(lines(NaN, 0, 1, 1)).toEqual([]));
});
