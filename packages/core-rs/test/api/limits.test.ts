// SPDX-License-Identifier: MIT
// What a file from outside can ask of the core: a font built to run away is refused in words or drawn, never held in
// memory, looped over or left out without a word; and a mesh file past Drydock's limit is refused from its count, before
// any of it is parsed. No clock here: one of these that lost its bound hangs, or ends the module.
import { describe, expect, it } from 'vitest';
import * as api from '../../src/api/index';
import { SohError } from '../../src/errors';
import { boxChars, boxGlyph, cff, cmapOf, ENDCHAR, format12, hugeGlyph, index, num, patchTable, simple, ttf, w16, w32, zigzag, type FontMetrics } from './font-build';

const E = new Uint8Array(0);
const boxFont = (o: FontMetrics = {}): Uint8Array => ttf([E, boxGlyph()], o);
const letter = (text: string, font: Uint8Array, more: object = {}): unknown => api.generateTexture('lettering', { text, font, ...more });

/** The words of a refusal; null when `f` gave something. Any other error fails the test. */
function refusal(f: () => unknown): string | null {
  try {
    f();
    return null;
  } catch (e) {
    expect(e, String(e).slice(0, 200)).toBeInstanceOf(SohError);
    return (e as Error).message;
  }
}

describe('a hostile font', () => {
  const ends = (list: number[]): Uint8Array => ttf([E, simple(list, [1, 1, 1, 1, ...new Array<number>(40).fill(0)])]);
  /** A composite glyph of the glyphs `gs`, each moved by (1, 1). */
  const comp = (gs: readonly number[]): Uint8Array => new Uint8Array([0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0, ...gs.flatMap((g, i) => [...w16((i < gs.length - 1 ? 0x20 : 0) | 2), ...w16(g), 1, 1])]);
  const chain = (n: number): Uint8Array => ttf([E, ...Array.from({ length: n }, (_, i) => comp([i + 2])), boxGlyph()]);
  const groups = (n: number, length?: number): Uint8Array => patchTable(boxFont(), 'cmap', (v, o) => {
    if (length !== undefined) v.setUint32(o + 16, length);
    v.setUint32(o + 24, n);
  });
  /** 'A' calls `levels` subroutines, one inside the next, the last drawing a box. */
  const nested = (levels: number): Uint8Array =>
    cff([ENDCHAR, [...num(-107), 29, 14]], [...Array.from({ length: levels - 1 }, (_, i) => [...num(i + 1 - 107), 29, 11]), [...boxChars().slice(0, -1), 11]], [[11]]);
  /** A CID font whose FDArray has `n` dicts, each other one claiming the same `data` bytes. */
  const overlapping = (n: number, data: number): Uint8Array => {
    const a = new Uint8Array(3 + 4 * (n + 1) + data).fill(139), v = new DataView(a.buffer);
    a.set([n >> 8, n & 255, 4]);
    for (let i = 0; i <= n; i++) v.setUint32(3 + 4 * i, i % 2 ? data : 1);
    return cff([ENDCHAR, ENDCHAR], [], [], {}, { fdarray: a, fdselect: [0, 0, 0] });
  };

  const REFUSED: readonly (readonly [string, () => Uint8Array, RegExp])[] = [
    ['contour ends that go back, which would exhaust the heap', () => ends([...Array.from({ length: 500 }, () => [65535, 0]).flat(), 0]), /contour/],
    ['a contour end that repeats', () => ends([1, 1, 3]), /contour/],
    ['a contour end past the last point', () => ends([9, 3]), /contour/],
    ['a component the font does not have', () => ttf([E, comp([2, 999]), boxGlyph()]), /component/],
    ['components nested too deep', () => chain(40), /nest/],
    ['flags repeated past the last point', () => ttf([E, simple([2], [0x31 | 8, 200, ...new Array<number>(20).fill(0)])]), /point/],
    ...[0xffffffff, 0x80000001, 0x7fffffff, 2].map((n) => [`a character map claiming ${n} groups`, () => groups(n), /character map/] as const),
    ['a character map whose length is false too', () => groups(0xffffffff, 0x7fffffff), /character map/],
    ['17 levels of subroutine', () => nested(17), /nests/],
    ['a subroutine that calls itself', () => cff([ENDCHAR, [...num(-107), 29, 14]], [[...num(-107), 29, 11]], [[11]]), /nests/],
    ['40,000 font dicts that overlap', () => overlapping(40_000, 400_000), /font dicts/],
    ['a drawing operator with too few operands', () => cff([ENDCHAR, [...num(0), 21, ...num(10), 8, 14]], [], [[11]]), /operands/],
    ['a call of a subroutine it lacks', () => cff([ENDCHAR, [...num(500), 29, 14]], [], [[11]]), /subroutine/],
  ];
  it.each(REFUSED)('%s is refused', (_, font, words) => {
    expect(refusal(() => letter('A', font()))).toMatch(words);
  });

  it('many different huge glyphs are refused for their detail', () => {
    const font = ttf([E, hugeGlyph()], { cps: 800, adv: 0 }, 400), text = String.fromCodePoint(...Array.from({ length: 400 }, (_, i) => 0x41 + 2 * i));
    expect(refusal(() => letter(text, font, { sizePx: 16 }))).toMatch(/detail/);
  });

  const SELECT = [3, ...w16(65535), ...Array.from({ length: 65535 }, () => [0, 0, 0]).flat(), ...w16(0)];
  const EITHER: readonly (readonly [string, string, () => Uint8Array, object])[] = [
    ['a glyph of 60,000 edges', 'A', () => ttf([E, zigzag(60_000, 700)]), {}],
    ['50 of them on each other', 'A'.repeat(50), () => ttf([E, zigzag(60_000, 700)], { adv: 0 }), {}],
    ['one of them at 1,000 pixels', 'A', () => ttf([E, zigzag(60_000, 700)]), { sizePx: 1000 }],
    ['10,000 boxes on each other', 'A'.repeat(10_000), () => boxFont({ adv: 0 }), { sizePx: 1024 }],
    ['an ascender far taller than the ink', 'A', () => boxFont({ asc: 32767 }), { sizePx: 1024 }],
    ['no height at all', 'A', () => boxFont({ asc: 0, desc: 0 }), {}],
    ['an FDSelect of 65,535 ranges', String.fromCodePoint(...Array.from({ length: 1000 }, (_, i) => 0x41 + i)), () => cff([ENDCHAR, ...Array.from({ length: 1000 }, boxChars)], [], [], { cps: 1000 }, { fdarray: new Uint8Array(index([[139]])), fdselect: SELECT }), { sizePx: 4 }],
  ];
  it.each(EITHER)('%s: drawn, or refused in words', (_, text, font, more) => {
    refusal(() => letter(text, font(), more));
  });

  it('the good ones beside them are drawn', () => {
    const planes = [...w16(12), 0, 0, ...w32(40), ...w32(0), ...w32(2), ...w32(0x41), ...w32(0x41), ...w32(1), ...w32(0x1f680), ...w32(0x1f680), ...w32(1)];
    for (const font of [boxFont(), chain(8), nested(16), boxFont({ cmap: cmapOf(planes) }), boxFont({ cmap: cmapOf(format12(1)) })]) expect(refusal(() => letter('A', font))).toBeNull();
  });
  it('an outline, a weight and a padding too large are refused by name, or drawn', () => {
    expect(refusal(() => api.generateTexture('lettering', { text: 'A', paddingPx: 1e9 }))).toMatch(/paddingPx/);
    expect(refusal(() => api.generateTexture('lettering', { text: 'WWWW', sizePx: 900, outline: [0, 0, 0], outlinePx: 1900 })) ?? 'outlinePx').toMatch(/outlinePx|too large|larger/);
  });
});

it('a 64 MB OBJ of 7,100,000 triangles is refused from its count, not from its triangles', () => {
  // A no-break space after each `f`, as one parser may count and another not.
  const file = new TextEncoder().encode('v 0 0 0\nv 1 0 0\nv 0 1 0\n' + 'f\u00a01 2 3\n'.repeat(7_100_000));
  expect(file.length).toBeLessThan(64 * 1024 * 1024);
  const hull = { format: 'obj', unitsToFeet: 1, upAxis: 'z', target: 'hull' } as const, d = api.newDesign('spacecraft'), before = process.memoryUsage().rss;
  expect(refusal(() => api.previewImport(d, file, hull))).toMatch(/holds 7,100,000 triangles/);
  expect(refusal(() => api.applyEdit(d, api.importMesh(file, hull)))).toMatch(/holds 7,100,000 triangles/);
  // The file itself crosses to the module once.
  expect(process.memoryUsage().rss - before).toBeLessThan(400e6);
});
