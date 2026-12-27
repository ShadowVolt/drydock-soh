// SPDX-License-Identifier: MIT
// The hull part that is another's mirror image on the ship's other side, by its corners alone: two that a player made alike, whatever they are called.
import * as api from '@drydock-soh/core/api';
import { questions } from '../../shared/questions';
import { ownBox, partRows, rowOf } from '../view/part-rows';

/** Two corners nearer than this are at one place, in feet. */
const SAME_FT = 0.05;

/** 'itself' for one that lies across the middle as its own mirror image, null for one that has none. */
export function partAcross(d: api.Design, id: number): number | 'itself' | null {
  const box = ownBox(d, id);
  const type = rowOf(d, id)?.type;
  if (!box || type === undefined) return null;
  const [min, max] = [[-box.max[0], box.min[1], box.min[2]], [-box.min[0], box.max[1], box.max[2]]];
  const alike = (a: readonly number[], b: readonly number[]): boolean => a.every((x, k) => Math.abs(x - b[k]!) <= SAME_FT);
  const corners = (part: number): ArrayLike<number> => questions.corners({ design: d, companion: api.EMPTY_COMPANION }, part);
  let own: ArrayLike<number> | null = null;
  // Itself first: two alike in one place are each other's as well.
  for (const p of [id, ...partRows(d).flatMap((r) => (r.type === type && r.id !== id ? [r.id] : []))]) {
    const b = ownBox(d, p);
    if (!b || !alike(b.min, min) || !alike(b.max, max)) continue;
    const [here, there] = [(own ??= corners(id)), corners(p)];
    if (allIn(here, there) && allIn(there, here)) return p === id ? 'itself' : p;
  }
  return null;
}

/** Whether each corner of `a`, mirrored across the middle, is one of `b`'s. */
function allIn(a: ArrayLike<number>, b: ArrayLike<number>): boolean {
  const cells = new Map<string, number[]>();
  const cell = (x: number): number => Math.floor(x / SAME_FT);
  for (let i = 0; i + 2 < b.length; i += 3) {
    const key = `${cell(b[i]!)} ${cell(b[i + 1]!)} ${cell(b[i + 2]!)}`;
    const has = cells.get(key);
    if (has) has.push(i);
    else cells.set(key, [i]);
  }
  const near = (x: number, y: number, z: number): boolean => {
    for (const i of [-1, 0, 1]) for (const j of [-1, 0, 1]) for (const k of [-1, 0, 1])
      if (cells.get(`${cell(x) + i} ${cell(y) + j} ${cell(z) + k}`)?.some((n) => Math.hypot(b[n]! - x, b[n + 1]! - y, b[n + 2]! - z) <= SAME_FT)) return true;
    return false;
  };
  for (let i = 0; i + 2 < a.length; i += 3) if (!near(-a[i]!, a[i + 1]!, a[i + 2]!)) return false;
  return true;
}
