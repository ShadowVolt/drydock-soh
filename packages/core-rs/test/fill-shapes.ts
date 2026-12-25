// SPDX-License-Identifier: MIT
// The seeded shapes of fill.test.ts: polygons to fill and lines to stroke. fixtures/fill-pixels.br holds the pixels of
// exactly these, in this order, and can't be made again: change nothing here, nor in rng.
import { rng } from '../../../tools/test/image';

export type P2 = [number, number];
export interface Shape { kind: 'fill' | 'pen'; pts: P2[] }
/** The size of each picture, and how many shapes there are of either kind. */
export const W = 40, H = 24, COUNT = 5000;

type Make = (at: (by?: number) => P2, float: (lo: number, hi: number) => number, k: number) => Shape;
function shapes(make: Make): Shape[] {
  const r = rng(5000), float = (lo: number, hi: number): number => lo + r() * (hi - lo);
  return Array.from({ length: COUNT }, (_, k) => {
    // On whole pixels, their centers, quarters and 64ths, where ties are, and anywhere.
    const grid = [0, 1, 2, 4, 64, 128][Math.floor(k / 10) % 6]!;
    const at = (by = 4): P2 => [float(-by, W + by), float(-by, H + by)].map((v) => (grid ? Math.round(v * grid) / grid : v)) as P2;
    return make(at, float, k);
  });
}

/** Polygons: triangles, self-crossing, degenerate, nearly flat, with a corner far out, and thin rectangles. */
export const polygons = (): Shape[] => shapes((at, float, k) => {
  const [a, b, c] = [at(), at(), at()], j = Math.floor(k / 60);
  switch (k % 6) {
    case 0: return { kind: 'fill', pts: [a, b, c] };
    case 1: return { kind: 'fill', pts: Array.from({ length: 5 + (j % 12) }, () => at()) };
    case 2: return { kind: 'fill', pts: ([[a, a, b, c, c], [a, b, a], [a, b, c, a], [a, [b[0], a[1]], [c[0], a[1]]]] as P2[][])[j % 4]! };
    case 3: { const y = float(0, H), x = float(100, 16_000); return { kind: 'fill', pts: [0.05, 0.3, 1.5].map((d): P2 => [float(-x, x), y + float(0, d)]) }; }
    case 4: { const far = [300, 5000, 32_000, 33_000, 1e6][j % 5]!; return { kind: 'fill', pts: [a, b, [float(-far, far), float(-far, far)]] }; }
    // A thin rectangle, as the game's wide pen makes of an edge.
    default: { const l = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1, t = float(0.1, 2.5) / l, n: P2 = [(a[1] - b[1]) * t, (b[0] - a[0]) * t]; return { kind: 'fill', pts: [[a[0] + n[0], a[1] + n[1]], [b[0] + n[0], b[1] + n[1]], [b[0] - n[0], b[1] - n[1]], [a[0] - n[0], a[1] - n[1]]] }; }
  }
});

/** One line and two joined: every direction and length, inside, across and outside, and far. */
export const lines = (): Shape[] => shapes((at, float, k) => {
  const a = at(6), far = [100, 3000, 40_000][Math.floor(k / 60) % 3]!;
  const b = [at(6), [a[0] + float(-1.5, 1.5), a[1] + float(-1.5, 1.5)], [a[0], at(6)[1]], [at(6)[0], a[1]], [float(-far, far), float(-far, far)]][k % 5] as P2;
  return { kind: 'pen', pts: k % 2 ? [a, b] : [a, b, k % 7 ? at(6) : a] };
});
