// SPDX-License-Identifier: MIT
// Proportional editing as the page draws it while a move runs: how much of the move each point takes for its distance, and a
// matrix taken in part. The same rules as the core's (core-rs/rust/src/build/hull/falloff.rs), which makes the edit; DETAIL.md,
// "Proportional editing", has the formulas. No DOM, no call into core.
import type * as api from '@drydock-soh/core/api';

type V3 = readonly [number, number, number];

/** How much of a move a point at `distance` takes, from 0 to 1: all of it at distance 0, nothing from `reach` on. */
export function shareAt(shape: api.FalloffShape, distance: number, reach: number): number {
  if (distance === 0) return 1;
  const t = 1 - distance / reach;
  if (!(t > 0)) return 0;
  switch (shape) {
    case 'smooth':
      return t * t * (3 - 2 * t);
    case 'sphere':
      return Math.sqrt(t * (2 - t));
    case 'root':
      return Math.sqrt(t);
    case 'sharp':
      return t * t;
    case 'linear':
      return t;
    case 'constant':
      return 1;
  }
}

/** How far a proportional move can be made to reach, in feet. */
const REACH_MIN_FT = 0.001;
const REACH_MAX_FT = 10_000;
/** One notch of the wheel, or one press of its key. */
const REACH_STEP = 1.1;

/** The reach `notches` farther (below 0: less far) than `ft`. */
export function reachBy(ft: number, notches: number): number {
  return Math.min(REACH_MAX_FT, Math.max(REACH_MIN_FT, ft * REACH_STEP ** notches));
}

const dot = (a: V3, b: V3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: V3, b: V3): [number, number, number] => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const unit = (a: V3): [number, number, number] => {
  const l = Math.hypot(a[0], a[1], a[2]);
  return [a[0] / l, a[1] / l, a[2] / l];
};

/** A turn: a point on its axis, the axis, the angle in radians from 0 to pi, and the way along the axis. */
interface Turn {
  through: V3;
  axis: V3;
  angle: number;
  along: number;
}

// As falloff.rs: how far from a true turn a matrix may be, and the turn too small to be taken as one.
const TURN_OFF = 1e-7;
const LEAST_TURN = 1e-7;

function turnOf(m: api.Mat4): Turn | null {
  const r: V3[] = [[m[0]!, m[1]!, m[2]!], [m[4]!, m[5]!, m[6]!], [m[8]!, m[9]!, m[10]!]];
  for (let i = 0; i < 3; i++) for (let j = i; j < 3; j++) if (Math.abs(dot(r[i]!, r[j]!) - (i === j ? 1 : 0)) > TURN_OFF) return null;
  if (!(dot(cross(r[0]!, r[1]!), r[2]!) > 0)) return null;
  // The axis times twice the sine, and twice the cosine.
  const w: V3 = [r[2]![1] - r[1]![2], r[0]![2] - r[2]![0], r[1]![0] - r[0]![1]];
  const c2 = r[0]![0] + r[1]![1] + r[2]![2] - 1;
  const angle = Math.atan2(Math.hypot(w[0], w[1], w[2]), c2);
  if (!(angle > LEAST_TURN)) return null;
  let axis: V3;
  if (c2 > 0) axis = unit(w);
  else {
    // Near half a turn the sine says little: the axis is the longest column of (R + Rt) / 2 - cos I.
    let k = 0;
    for (let i = 1; i < 3; i++) if (r[i]![i]! > r[k]![k]!) k = i;
    const n = [0, 1, 2].map((i) => (r[i]![k]! + r[k]![i]!) / 2 - (i === k ? c2 / 2 : 0)) as unknown as V3;
    axis = unit(dot(n, w) < 0 ? [-n[0], -n[1], -n[2]] : n);
  }
  const t: V3 = [m[3]!, m[7]!, m[11]!];
  const along = dot(t, axis);
  const across: V3 = [t[0] - axis[0] * along, t[1] - axis[1] * along, t[2] - axis[2] * along];
  const side = cross(axis, across);
  const cot = Math.cos(angle / 2) / Math.sin(angle / 2);
  return { through: [0, 1, 2].map((i) => (across[i]! + side[i]! * cot) / 2) as unknown as V3, axis, angle, along };
}

/**
 * A matrix taken in part: a turn by its angle about its own axis, the shorter way round, anything else by the straight way from
 * the point to its place. All of it is exactly the matrix's place.
 */
export class Partly {
  private readonly turn: Turn | null;

  constructor(private readonly m: api.Mat4) {
    this.turn = turnOf(m);
  }

  place(p: V3, share: number): [number, number, number] {
    if (!(share > 0)) return [p[0], p[1], p[2]];
    const m = this.m;
    const t = this.turn;
    if (share >= 1 || !t) {
      const q = [0, 4, 8].map((k) => m[k]! * p[0] + m[k + 1]! * p[1] + m[k + 2]! * p[2] + m[k + 3]!) as [number, number, number];
      return share >= 1 ? q : [p[0] + (q[0] - p[0]) * share, p[1] + (q[1] - p[1]) * share, p[2] + (q[2] - p[2]) * share];
    }
    const q: V3 = [p[0] - t.through[0], p[1] - t.through[1], p[2] - t.through[2]];
    const [c, s] = [Math.cos(t.angle * share), Math.sin(t.angle * share)];
    const n = cross(t.axis, q);
    const k = dot(t.axis, q) * (1 - c) + t.along * share;
    return [0, 1, 2].map((i) => t.through[i]! + q[i]! * c + n[i]! * s + t.axis[i]! * k) as [number, number, number];
  }
}
