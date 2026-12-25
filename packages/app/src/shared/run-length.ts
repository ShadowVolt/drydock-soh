// SPDX-License-Identifier: MIT
// How long a hallway's way is, for the page and its document worker alike.
import type * as api from '@drydock-soh/core/api';

/** The feet along a hallway's way, its bends and slopes counted. */
export function runLength(run: api.Run): number {
  let from = run.start;
  let sum = 0;
  for (const l of run.legs) {
    const flat = Math.hypot(l.to[0] - from[0], l.to[1] - from[1]);
    const half = 2 * Math.atan(Math.abs(l.bulge ?? 0));
    sum += Math.hypot(half > 1e-9 ? (flat * half) / Math.sin(half) : flat, l.to[2] - from[2]);
    from = l.to;
  }
  return sum;
}

/** The corners of a hallway's cross-section at a share of its way, a half's images included: feet to the left of the middle, looking the way on, and over the floor. A box's four where it has no shape. */
export function sectionAt(run: api.Run, share: number): api.Vec2[] {
  const { width: w, height: h, shape } = run;
  if (!shape) return [[-w / 2, 0], [w / 2, 0], [w / 2, h], [-w / 2, h]];
  const all = shape.sections;
  const i = all.findIndex((s) => s.at > share);
  const [a, b] = [all[i < 0 ? all.length - 1 : Math.max(0, i - 1)]!, all[i < 0 ? all.length - 1 : i]!];
  const t = b.at > a.at ? Math.max(0, (share - a.at) / (b.at - a.at)) : 0;
  const own = a.places.map((p, k): api.Vec2 => [-(p[0] + (b.places[k]![0] - p[0]) * t) * w, (p[1] + (b.places[k]![1] - p[1]) * t) * h]);
  return shape.half ? [...own, ...own.map((p): api.Vec2 => [-p[0], p[1]]).reverse()] : own;
}
