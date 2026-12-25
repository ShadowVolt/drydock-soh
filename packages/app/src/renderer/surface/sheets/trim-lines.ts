// SPDX-License-Identifier: MIT
// Strips and pieces on a picture as the hand draws them (the trim sheet of a finished picture): what is under the pointer,
// and what a drag makes of it, in whole pixels of the picture, rows top first. A strip runs over the whole width; a piece is
// a box. Strips never lie over one another, so an edge stops at its neighbor's, and one that two strips share moves both.
// Pieces lie clear of each other too, but may lie on a strip. No DOM.
//
// Prior art: guides and slices in image editors, and Zen UV's trims drawn on the texture, which snap to pixels.

/** [x, y, width, height] in pixels. */
export type PxBox = readonly [number, number, number, number];
export interface Region {
  readonly id: string;
  readonly piece: boolean;
  readonly box: PxBox;
}
export type Size = readonly [number, number];
type Pt = readonly [number, number];

/** What a press takes hold of: an edge or two of a region (-1 the left or top one, 1 the right or bottom one), or all of it (0, 0). */
export interface Hold {
  readonly id: string;
  readonly x: -1 | 0 | 1;
  readonly y: -1 | 0 | 1;
}

const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));
const inside = (b: PxBox, [x, y]: Pt): boolean => x >= b[0] && x <= b[0] + b[2] && y >= b[1] && y <= b[1] + b[3];

/** What is under `at`, edges within `near` pixels first, then what the pointer is in; a piece before the strip it lies on, the smallest first. A strip's edge is taken from inside it: right beside it the next strip begins. Null on empty picture. */
export function holdAt(all: readonly Region[], at: Pt, near: number): Hold | null {
  const order = [...all].sort((a, b) => Number(b.piece) - Number(a.piece) || a.box[2] * a.box[3] - b.box[2] * b.box[3]);
  const side = (v: number, lo: number, len: number): -1 | 0 | 1 => {
    const a = Math.abs(v - lo), b = Math.abs(v - lo - len);
    // On a region thinner than the reach the nearer edge is meant.
    return Math.min(a, b) > near ? 0 : a < b ? -1 : 1;
  };
  for (const r of order) {
    const [x, y, w, h] = r.box;
    if (!inside(r.piece ? [x - near, y - near, w + 2 * near, h + 2 * near] : r.box, at)) continue;
    const hold: Hold = { id: r.id, x: r.piece ? side(at[0], x, w) : 0, y: side(at[1], y, h) };
    if (hold.x || hold.y) return hold;
    if (r.piece && inside(r.box, at)) return hold;
  }
  const under = order.find((r) => inside(r.box, at));
  return under ? { id: under.id, x: 0, y: 0 } : null;
}

/** The free rows round row `y`, [from, to), or null when a strip has it. */
export function gapAt(all: readonly Region[], y: number, height: number): readonly [number, number] | null {
  let from = 0, to = height;
  for (const { piece, box: [, top, , h] } of all) {
    if (piece) continue;
    if (y >= top && y < top + h) return null;
    if (top + h <= y) from = Math.max(from, top + h);
    else to = Math.min(to, top);
  }
  return from < to ? [from, to] : null;
}

/** Whether `box` lies over a piece other than `but`. */
const onPiece = (all: readonly Region[], [x, y, w, h]: PxBox, but?: string): boolean => all.some((r) => r.piece && r.id !== but && x < r.box[0] + r.box[2] && r.box[0] < x + w && y < r.box[1] + r.box[3] && r.box[1] < y + h);

/** The box a drag from `a` to `b` draws: a piece's, or a strip's, kept off the strips above and below where it began, and flush with them, or with the picture's end, where it comes within `near` of one. Null for one too thin, begun on a strip, or over another piece. */
export function drawn(all: readonly Region[], a: Pt, b: Pt, piece: boolean, [w, h]: Size, near = 0): PxBox | null {
  const on = (v: number, hi: number): number => clamp(Math.round(v), 0, hi);
  let [y0, y1] = [on(Math.min(a[1], b[1]), h), on(Math.max(a[1], b[1]), h)];
  if (!piece) {
    const gap = gapAt(all, clamp(Math.floor(a[1]), 0, h - 1), h);
    if (!gap) return null;
    [y0, y1] = [clamp(y0, ...gap), clamp(y1, ...gap)];
    if (y1 - y0 > 2 * near) [y0, y1] = [y0 - gap[0] <= near ? gap[0] : y0, gap[1] - y1 <= near ? gap[1] : y1];
    return y1 > y0 ? [0, y0, w, y1 - y0] : null;
  }
  const x0 = on(Math.min(a[0], b[0]), w), x1 = on(Math.max(a[0], b[0]), w);
  const box: PxBox = [x0, y0, x1 - x0, y1 - y0];
  return x1 > x0 && y1 > y0 && !onPiece(all, box) ? box : null;
}

/** `all` after `hold` was dragged by `by` pixels: only the regions whose box is another, by id. Nothing gets thinner than a pixel or leaves the picture. Null where a piece would lie over another. */
export function dragged(all: readonly Region[], hold: Hold, by: Pt, [w, h]: Size): ReadonlyMap<string, PxBox> | null {
  const out = new Map<string, PxBox>();
  const r = all.find((x) => x.id === hold.id);
  if (!r) return out;
  const [x, y, bw, bh] = r.box, dx = Math.round(by[0]), dy = Math.round(by[1]);
  const put = (id: string, was: PxBox, box: PxBox): void => {
    if (box.some((v, i) => v !== was[i])) out.set(id, box);
  };
  /** A span [lo, lo + len) with an edge, or all of it, moved, held in [from, to). */
  const span = (at: -1 | 0 | 1, lo: number, len: number, d: number, from: number, to: number): readonly [number, number] => {
    if (at === 0) return [clamp(lo + d, from, to - len), len];
    if (at === 1) return [lo, clamp(lo + len + d, lo + 1, to) - lo];
    const top = clamp(lo + d, from, lo + len - 1);
    return [top, lo + len - top];
  };
  if (r.piece) {
    const whole = hold.x === 0 && hold.y === 0;
    const [nx, nw] = whole || hold.x ? span(hold.x, x, bw, dx, 0, w) : [x, bw];
    const [ny, nh] = whole || hold.y ? span(hold.y, y, bh, dy, 0, h) : [y, bh];
    put(r.id, r.box, [nx, ny, nw, nh]);
    return onPiece(all, [nx, ny, nw, nh], r.id) ? null : out;
  }
  const strips = all.filter((s) => !s.piece && s.id !== r.id);
  const above = strips.filter((s) => s.box[1] + s.box[3] <= y).sort((a, b) => b.box[1] - a.box[1])[0];
  const below = strips.filter((s) => s.box[1] >= y + bh).sort((a, b) => a.box[1] - b.box[1])[0];
  const from = above ? above.box[1] + above.box[3] : 0, to = below ? below.box[1] : h;
  const beside = hold.y === -1 && above && from === y ? above : hold.y === 1 && below && to === y + bh ? below : null;
  // A shared edge may go as far as leaves the neighbor a row.
  const [ny, nh] = span(hold.y, y, bh, dy, beside && hold.y === -1 ? beside.box[1] + 1 : from, beside && hold.y === 1 ? beside.box[1] + beside.box[3] - 1 : to);
  put(r.id, r.box, [x, ny, bw, nh]);
  if (beside) {
    const b = beside.box;
    put(beside.id, b, hold.y === -1 ? [b[0], b[1], b[2], ny - b[1]] : [b[0], ny + nh, b[2], b[1] + b[3] - ny - nh]);
  }
  return out;
}
