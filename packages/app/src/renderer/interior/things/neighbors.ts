// SPDX-License-Identifier: MIT
// What a piece that is dragged catches on by itself: flush sides, back to back, middles in line, and equal gaps in a row. Reckoned here, without the worker, on the boxes of
// what stands near.
//
// Prior art: the smart guides of drawing programs, which line a shape up with the edges and middles of its neighbors and repeat the gap between two.
import type * as api from '@drydock-soh/core/api';
import { placed } from '../draw';

export type CaughtBy = 'flush' | 'back' | 'middle' | 'gap';
export interface Caught {
  /** How far the piece goes from where the pointer has it, in the ship. */
  readonly by: api.Vec3;
  /** What it lines up with, as lines in the ship. */
  readonly lines: readonly (readonly [api.Vec3, api.Vec3])[];
  /** In what way, once along each of the surface's two ways that caught. */
  readonly how: readonly CaughtBy[];
}
type Boxed = { readonly id: number; readonly box: api.Box };
type Axis = 0 | 1;

/** Something farther to the side than this is no neighbor to line up with, in feet. */
const BESIDE_FT = 12;
/** Two things this near to touching stand at the same height, and a row's gaps this near are equal. */
const SAME_FT = 0.02;
/** Of two that are as near, the one that says more: touching, then a side, a middle, a gap. */
const ORDER: readonly CaughtBy[] = ['back', 'flush', 'middle', 'gap'];

interface Catch {
  readonly how: CaughtBy;
  readonly by: number;
  /** In the surface's own axes. */
  lines(moved: api.Box): (readonly [api.Vec3, api.Vec3])[];
}

const apart = (a: api.Box, b: api.Box, k: 0 | 1 | 2): number => Math.max(a.min[k] - b.max[k], b.min[k] - a.max[k]);
const mid = (b: api.Box, k: 0 | 1 | 2): number => (b.min[k] + b.max[k]) / 2;
/** A place by its two ways along the surface, `k` first, on the moving piece's foot. */
const point = (k: Axis, along: number, across: number, z: number): api.Vec3 => (k === 0 ? [along, across, z] : [across, along, z]);
const shifted = (b: api.Box, by: readonly [number, number]): api.Box => ({ min: [b.min[0] + by[0], b.min[1] + by[1], b.min[2]], max: [b.max[0] + by[0], b.max[1] + by[1], b.max[2]] });

/** What `moving` catches on among `others`, in the axes of `frame` (the floor or the wall it is on); all boxes are in that frame, whose z leads out of the surface. Null for nothing within `nearFt`. */
export function catches(moving: api.Box, others: readonly Boxed[], frame: api.Mat4, nearFt: number): Caught | null {
  const near = others.map((o) => o.box).filter((b) => apart(moving, b, 2) < SAME_FT);
  const found = ([0, 1] as const).map((k) => nearest(moving, near, k, nearFt));
  if (!found.some(Boolean)) return null;
  const by: [number, number] = [found[0]?.by ?? 0, found[1]?.by ?? 0];
  const there = shifted(moving, by);
  const o = placed(frame, [0, 0, 0]);
  const way = placed(frame, [by[0], by[1], 0]);
  return {
    by: [way[0] - o[0], way[1] - o[1], way[2] - o[2]],
    lines: found.flatMap((c) => c?.lines(there) ?? []).map(([a, b]) => [placed(frame, a), placed(frame, b)] as const),
    how: found.flatMap((c) => (c ? [c.how] : [])),
  };
}

function nearest(m: api.Box, others: readonly api.Box[], k: Axis, nearFt: number): Catch | null {
  const j: Axis = k === 0 ? 1 : 0;
  let best: Catch | null = null;
  const offer = (how: CaughtBy, by: number, lines: Catch['lines']): void => {
    const far = Math.abs(by);
    if (far > nearFt) return;
    const less = best ? far - Math.abs(best.by) : -1;
    if (less < -1e-6 || (less <= 1e-6 && ORDER.indexOf(how) < ORDER.indexOf(best!.how))) best = { how, by, lines };
  };
  /** A line across way `k` at `at`, past both boxes. */
  const across = (o: api.Box, at: number): Catch['lines'] => (now) => [[point(k, at, Math.min(o.min[j], now.min[j]), now.min[2]), point(k, at, Math.max(o.max[j], now.max[j]), now.min[2])]];
  for (const o of others) {
    const aside = apart(m, o, j);
    if (aside > BESIDE_FT) continue;
    offer('flush', o.min[k] - m.min[k], across(o, o.min[k]));
    offer('flush', o.max[k] - m.max[k], across(o, o.max[k]));
    offer('middle', mid(o, k) - mid(m, k), across(o, mid(o, k)));
    // Touching counts only for what stands beside it.
    if (aside >= -SAME_FT) continue;
    offer('back', o.max[k] - m.min[k], across(o, o.max[k]));
    offer('back', o.min[k] - m.max[k], across(o, o.min[k]));
  }
  // A row: what stands beside it along `k`, from one end to the other.
  const row = others.filter((o) => apart(m, o, j) < -SAME_FT).sort((a, b) => a.min[k] - b.min[k]);
  const wide = m.max[k] - m.min[k];
  /** A gap from `a` to `b`, drawn through the middle of the moving piece. */
  const gap = (a: number, b: number) => (now: api.Box): readonly [api.Vec3, api.Vec3] => [point(k, a, mid(now, j), now.min[2]), point(k, b, mid(now, j), now.min[2])];
  for (let i = 1; i < row.length; i++) {
    const [a, b] = [row[i - 1]!, row[i]!];
    const free = b.min[k] - a.max[k];
    if (free <= SAME_FT) continue;
    offer('gap', b.max[k] + free - m.min[k], (now) => [gap(a.max[k], b.min[k])(now), gap(b.max[k], now.min[k])(now)]);
    offer('gap', a.min[k] - free - m.max[k], (now) => [gap(now.max[k], a.min[k])(now), gap(a.max[k], b.min[k])(now)]);
    if (free > wide + SAME_FT) offer('gap', a.max[k] + (free - wide) / 2 - m.min[k], (now) => [gap(a.max[k], now.min[k])(now), gap(now.max[k], b.min[k])(now)]);
  }
  return best;
}
