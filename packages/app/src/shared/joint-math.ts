// SPDX-License-Identifier: MIT
// The small geometry the Interior's joints share between the page and the worker: vectors, frames as the api has them
// (16 numbers, row by row, a turn and a move), and the outlines a door, an opening or a window starts with.
import type * as api from '@drydock-soh/core/api';

type V3 = api.Vec3;

export const add = (a: V3, b: V3): V3 => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
export const sub = (a: V3, b: V3): V3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
export const times = (a: V3, k: number): V3 => [a[0] * k, a[1] * k, a[2] * k];
/** `a` and `k` times `b`. */
export const toward = (a: V3, b: V3, k: number): V3 => [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k];
export const dot = (a: V3, b: V3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
export const cross = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
export const long = (a: V3): number => Math.hypot(a[0], a[1], a[2]);
export const between = (a: V3, b: V3, t: number): V3 => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
/** `a` as a direction; null when it has none to speak of. */
export function unit(a: V3): V3 | null {
  const l = long(a);
  return l > 1e-9 ? times(a, 1 / l) : null;
}
/** What of `a` is square to the unit `z`, as a direction. */
export const squareTo = (a: V3, z: V3): V3 | null => unit(toward(a, z, -dot(a, z)));
/** Some direction square to `z`: the ship's x where it can be. */
export const anyAcross = (z: V3): V3 => squareTo([1, 0, 0], z) ?? squareTo([0, 1, 0], z)!;

/** A frame's x, y or z axis (0 to 2), or its origin (3). */
export const col = (m: api.Mat4, i: 0 | 1 | 2 | 3): V3 => [m[i]!, m[4 + i]!, m[8 + i]!];
export const frameOf = (x: V3, y: V3, z: V3, at: V3): api.Mat4 => [x[0], y[0], z[0], at[0], x[1], y[1], z[1], at[1], x[2], y[2], z[2], at[2], 0, 0, 0, 1];
/** The frame with this z and y, both unit and square to each other. */
export const facing = (z: V3, y: V3, at: V3): api.Mat4 => frameOf(cross(y, z), y, z, at);
/** A place or, with `w` 0, a direction in the frame `m`, in the ship. */
export const placed = (m: api.Mat4, p: V3, w: 0 | 1 = 1): V3 => [0, 4, 8].map((r) => m[r]! * p[0] + m[r + 1]! * p[1] + m[r + 2]! * p[2] + m[r + 3]! * w) as unknown as V3;
/** A place in the ship, in the frame `m`. */
export function into(m: api.Mat4, p: V3): V3 {
  const d = sub(p, col(m, 3));
  return [dot(d, col(m, 0)), dot(d, col(m, 1)), dot(d, col(m, 2))];
}
/** `m` moved by `by`, given in its own axes. */
export const shifted = (m: api.Mat4, by: V3): api.Mat4 => frameOf(col(m, 0), col(m, 1), col(m, 2), placed(m, by));

// ------------------------------------------------------------------ outlines

/** A quarter of a circle, and a half, as a corner's bulge. */
const QUARTER = Math.tan(Math.PI / 8);
export type OutlineShape = 'square' | 'arched' | 'round';

/** An outline of a size, counterclockwise: standing on y = 0, or round the middle with `centered`. An arch too wide for its height is rounded as far as it goes. */
export function outlineOf(shape: OutlineShape, [w, h]: api.Vec2, centered = false): api.Corner[] {
  const x = w / 2;
  const low = centered ? -h / 2 : 0;
  const top = low + h;
  if (shape === 'round') {
    // An ellipse can't be drawn with bends, so the four quarters are as round as the lesser half, with straight stretches between.
    const r = Math.min(x, h / 2);
    const out: api.Corner[] = [
      { at: [-x + r, low] }, { at: [x - r, low], bulge: QUARTER }, { at: [x, low + r] }, { at: [x, top - r], bulge: QUARTER },
      { at: [x - r, top] }, { at: [-x + r, top], bulge: QUARTER }, { at: [-x, top - r] }, { at: [-x, low + r], bulge: QUARTER },
    ];
    return out.filter((c, i) => {
      const next = out[(i + 1) % out.length]!;
      return Math.hypot(next.at[0] - c.at[0], next.at[1] - c.at[1]) > 1e-6;
    });
  }
  if (shape === 'arched') {
    const r = Math.min(x, h / 2);
    const out: api.Corner[] = [{ at: [-x, low] }, { at: [x, low] }, { at: [x, top - r], bulge: QUARTER }, { at: [x - r, top] }, { at: [-x + r, top], bulge: QUARTER }, { at: [-x, top - r] }];
    return x - r > 1e-6 ? out : [out[0]!, out[1]!, out[2]!, out[3]!, out[5]!].map((c, i) => (i === 3 ? { at: c.at, bulge: QUARTER } : c));
  }
  return [{ at: [-x, low] }, { at: [x, low] }, { at: [x, top] }, { at: [-x, top] }];
}

/** The box round an outline's line, its bends included. */
export function outlineBox(o: readonly api.Corner[]): { readonly min: api.Vec2; readonly max: api.Vec2 } {
  const l = outlineLine(o);
  const of = (f: (...n: number[]) => number, i: 0 | 1): number => f(...l.map((p) => p[i]));
  return { min: [of(Math.min, 0), of(Math.min, 1)], max: [of(Math.max, 0), of(Math.max, 1)] };
}
export function outlineSize(o: readonly api.Corner[]): api.Vec2 {
  const { min, max } = outlineBox(o);
  return [max[0] - min[0], max[1] - min[1]];
}
/** The place `t` (0 to 1) along the side from `a` to `b` that `a`'s bulge bends. */
export function alongSide(a: api.Vec2, b: api.Vec2, bulge: number, t: number): api.Vec2 {
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  if (Math.abs(bulge) < 1e-9) return [a[0] + dx * t, a[1] + dy * t];
  const turn = 4 * Math.atan(bulge);
  // From the circle's middle, on the left of the straight line for a bend to the left under half a turn.
  const k = 1 / (2 * Math.tan(turn / 2));
  const [mx, my] = [a[0] + dx / 2 - dy * k, a[1] + dy / 2 + dx * k];
  const [c, s] = [Math.cos(turn * t), Math.sin(turn * t)];
  const [rx, ry] = [a[0] - mx, a[1] - my];
  return [mx + rx * c - ry * s, my + rx * s + ry * c];
}
/** An outline as straight stretches, closed: its first place isn't given again. */
export function outlineLine(o: readonly api.Corner[]): api.Vec2[] {
  return o.flatMap((c, i) => {
    const next = o[(i + 1) % o.length]!;
    const n = c.bulge ? Math.max(2, Math.ceil(Math.abs(4 * Math.atan(c.bulge)) / (Math.PI / 16))) : 1;
    return Array.from({ length: n }, (_, k) => alongSide(c.at, next.at, c.bulge ?? 0, k / n));
  });
}
/** An outline made another size, its lowest edge and its middle across where they were; its bends stay round only where both sides grow alike. */
export function resized(o: readonly api.Corner[], [w, h]: api.Vec2): api.Corner[] {
  const { min, max } = outlineBox(o);
  const [kx, ky] = [w / Math.max(max[0] - min[0], 1e-9), h / Math.max(max[1] - min[1], 1e-9)];
  const mid = (min[0] + max[0]) / 2;
  const to = (p: api.Vec2): api.Vec2 => [mid + (p[0] - mid) * kx, min[1] + (p[1] - min[1]) * ky];
  if (Math.abs(kx - ky) < 1e-9 || !o.some((c) => c.bulge)) return o.map((c) => ({ ...c, at: to(c.at) }));
  // A bend stretched one way is no circle's any more: it is kept as the straight stretches it is drawn with.
  return outlineLine(o).map((p) => ({ at: to(p) }));
}
