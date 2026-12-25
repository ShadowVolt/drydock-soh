// SPDX-License-Identifier: MIT
// The core's polygon fill and one-pixel pen (rust/src/geometry/fill.rs) against pictures. The game draws its silhouettes
// and counts its volume with Qt 5.15's painter, not smoothed, so each pixel has to be the same.
//
// Where the pixels come from: PAINTED was painted by Qt 5.15.19 itself, the game client's Qt5Gui.dll, through the probe that
// the game's fill has. fixtures/fill-pixels.br was painted on 2026-12-22 by a port of Qt's fill and
// cosmetic pen that was held to such pictures and is no longer in the repository. It holds the port's output alone: for each
// of the polygons of fill-shapes.ts, then each of the lines, W x H pixels, one bit each, row by row, compressed with Brotli.
import { readFileSync } from 'node:fs';
import { brotliDecompressSync } from 'node:zlib';
import { expect, it } from 'vitest';
import { loadCoreSync } from '../src/loader';
import { COUNT, H, lines, polygons, W, type P2, type Shape } from './fill-shapes';

/** Rust's picture of each shape, one after another, a byte a pixel. Its kinds are 0, the odd-even fill, and 2, the pen. */
function rust(shapes: readonly Shape[], w = W, h = H): Uint8Array {
  let n = 0;
  const ends = Uint32Array.from(shapes, (s) => (n += s.pts.length));
  return loadCoreSync({ harness: true }).call('harness.fill', {
    w, h, pts: Float64Array.from(shapes.flatMap((s) => s.pts.flat())), ends, kinds: Uint8Array.from(shapes, (s) => (s.kind === 'fill' ? 0 : 2)), each: true, times: 1,
  } as never) as unknown as Uint8Array;
}
const draw = (b: Uint8Array, w = W): string => Array.from({ length: b.length / w }, (_, y) => Array.from(b.subarray(y * w, (y + 1) * w), (v) => (v ? '#' : '.')).join('')).join('\n');

const bits = brotliDecompressSync(readFileSync(new URL('./fixtures/fill-pixels.br', import.meta.url)));
/** Each shape's picture against the stored one, the first of them the `from`th; at least a quarter must paint something. */
function compare(shapes: readonly Shape[], from: number): void {
  expect([bits.length, shapes.length]).toEqual([(2 * COUNT * W * H) / 8, COUNT]);
  const got = rust(shapes);
  let painted = 0;
  shapes.forEach((s, i) => {
    const at = (from + i) * W * H, want = Uint8Array.from({ length: W * H }, (_, k) => (bits[(at + k) >> 3]! >> (7 - ((at + k) & 7))) & 1);
    const mine = got.subarray(i * W * H, (i + 1) * W * H);
    if (want.includes(1)) painted++;
    if (Buffer.compare(want, mine)) expect(draw(mine), `${s.kind} ${JSON.stringify(s.pts)}`).toBe(draw(want));
  });
  expect(painted).toBeGreaterThan(COUNT / 4);
}

it('fills polygons as Qt does: on ties, self-crossing, degenerate, nearly flat, and with corners far out', () => compare(polygons(), 0));

it('strokes one line and two joined as Qt does: every direction and length, inside, across and outside, and far', () => compare(lines(), COUNT));

/**
 * Triangles on square pictures of so many pixels, filled, or filled and then stroked along their first two sides: corners on
 * the half-pixel lattice, whose edges pass through pixels' centers; a corner far out; a second side that doubles back on the
 * first; ends that are nearly the same point, and exactly the same.
 */
const PAINTED: [kind: 'fill' | 'both', size: number, pts: P2[], picture: string][] = [
  ['fill', 12, [[9.5, 8.5], [9.5, 2.5], [7, 7]], '............|............|............|.........#..|........##..|........##..|.......###..|........##..|.........#..|............|............|............'],
  ['fill', 12, [[5.5, 3.5], [2.5, 9.5], [1.5, 1]], '............|............|..##........|..###.......|..###.......|..###.......|..##........|..##........|..#.........|..#.........|............|............'],
  ['fill', 12, [[2, 5.5], [1, 6], [9.5, 9.5]], '............|............|............|............|............|............|..##........|.....#......|.......#....|.........#..|............|............'],
  ['fill', 12, [[5.5, 9.5], [5, 8], [0.5, 4.5]], '............|............|............|............|............|............|............|............|............|.....#......|............|............'],
  ['fill', 8, [[1, 1], [7, 2], [4e8, 3e8]], '........|..##....|...#####|....####|......##|.......#|........|........'],
  ['both', 12, [[4.023289442062378, 10.363435506820679], [8.350977659225464, 3.609771490097046], [6.311993370697792, 6.79175090476042]], '............|............|............|............|........#...|.......#....|......#.....|......#.....|.....#......|....#.......|....#.......|............'],
  ['both', 12, [[4.683143854141235, 3.5729668140411377], [5.173532724380493, 7.860314607620239], [4.683143854141235, 3.5729668140412376]], '............|............|............|....#.......|....#.......|....#.......|.....#......|.....#......|............|............|............|............'],
  ['both', 12, [[5.8912158608436584, 10.026832580566406], [7.717777252197266, 1.3139495849609375], [5.8912158608436584, 10.026832580566406]], '............|.......#....|.......#....|.......#....|.......#....|......#.....|......#.....|......#.....|......#.....|......#.....|.....#......|.....#......'],
];
it('paints the triangles that Qt itself painted', () => {
  for (const [kind, size, pts, picture] of PAINTED) {
    const of = (k: Shape['kind']): Uint8Array => Uint8Array.from(rust([{ kind: k, pts }], size, size));
    const mine = of('fill');
    if (kind === 'both') of('pen').forEach((v, i) => { if (v) mine[i] = 1; });
    expect(draw(mine, size), JSON.stringify(pts)).toBe(picture.replaceAll('|', '\n'));
  }
});
