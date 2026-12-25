// SPDX-License-Identifier: MIT
// Where a corner goes by its sides' lengths and angles: snapped to steps of 15 degrees, or held to what was typed. Flat
// numbers in feet; the pointer, the keys and what is drawn are side-guide.ts's.
//
// Each side runs from an end that stays to the corner. Its angle is the one at that end, between it and the side next to it: 180 is
// straight on, 90 square; with no side there, from the drawing's first axis. Steps count from the side next to it and from the axes
// alike. Two sides that both hold meet where their lines cross, when that is as near as either.
//
// Prior art: polar tracking and object snap tracking in CAD programs (rays at set steps from the last point, or square to the last side,
// and the crossing of two), and constraints in sketchers, where a length is a circle round the end and an angle a ray out of it.
import type * as api from '@drydock-soh/core/api';

type V2 = api.Vec2;

export const STEP_DEG = 15;
const RAD = Math.PI / 180;
/** A side catches on a step within this many degrees, however long it is: in line, square and at 45 more readily than at the steps between them. */
const PLAIN_NEAR = 6 * RAD;
const STEP_NEAR = 3 * RAD;

export interface Side {
  /** The end that stays. */
  readonly at: V2;
  /** The way the side next to it leaves that end, in radians; null for none, or a bent one. */
  readonly next: number | null;
  /** More ways to count steps from: the walls of a room that is split. */
  readonly refs?: readonly number[];
  /** Other steps than STEP_DEG. */
  readonly step?: number;
}
/** Something typed: the length of a side in feet, or its angle in degrees. */
export interface Typed {
  readonly side: number;
  readonly of: 'length' | 'angle';
  readonly value: number;
}
export interface Fitted {
  readonly at: V2;
  /** The sides that hold an angle, snapped or typed. */
  readonly held: readonly number[];
  /** It is level with `level` too: the line from there meets the side square. */
  readonly level: boolean;
}

interface Ray {
  readonly side: number;
  readonly from: V2;
  readonly dir: V2;
  readonly cost: number;
}
interface Ring {
  readonly side: number;
  readonly from: V2;
  readonly r: number;
}

const sub = (a: V2, b: V2): V2 => [a[0] - b[0], a[1] - b[1]];
const dot = (a: V2, b: V2): number => a[0] * b[0] + a[1] * b[1];
const across = (a: V2, b: V2): number => a[0] * b[1] - a[1] * b[0];
const far = (a: V2, b: V2): number => Math.hypot(a[0] - b[0], a[1] - b[1]);
const out = (from: V2, dir: V2, t: number): V2 => [from[0] + dir[0] * t, from[1] + dir[1] * t];
const wayOf = (a: number): V2 => [Math.cos(a), Math.sin(a)];
const wrapped = (a: number): number => a - 2 * Math.PI * Math.round(a / (2 * Math.PI));
const wayTo = (s: Side, p: V2): number => Math.atan2(p[1] - s.at[1], p[0] - s.at[0]);

/** The length and angle of a side whose corner is at `p`, in feet and degrees from 0 to 180. */
export const figuresOf = (s: Side, p: V2): { readonly ft: number; readonly deg: number } => ({ ft: far(s.at, p), deg: Math.abs(wrapped(wayTo(s, p) - (s.next ?? 0))) / RAD });

/** The steps a side may snap to with its corner at `p`: those within `near` feet of there, or within a few degrees. */
function raysNear(p: V2, s: Side, side: number, near: number): Ray[] {
  const long = far(s.at, p);
  if (long < 1e-6) return [];
  const now = wayTo(s, p);
  const step = (s.step ?? STEP_DEG) * RAD;
  const found = new Map<number, Ray>();
  for (const base of [...(s.next === null ? [] : [s.next]), 0, ...(s.refs ?? [])]) {
    const n = Math.round((now - base) / step);
    const angle = base + n * step;
    const off = long * Math.abs(Math.sin(now - angle));
    // In line, square and 45 before the steps between them, and the side next to it before the axes, when both are near.
    const plain = Math.abs(Math.round((n * step) / (45 * RAD)) * 45 * RAD - n * step) < 1e-9;
    // Back along the side next to it is no side.
    if (off > Math.max(near, long * Math.sin(plain ? PLAIN_NEAR : STEP_NEAR)) || (s.next !== null && Math.abs(wrapped(angle - s.next)) < 1e-6)) continue;
    const cost = off + near * ((plain ? 0 : 0.25) + (base === s.next ? 0 : 0.1));
    const key = Math.round(wrapped(angle) * 1e6);
    const had = found.get(key);
    if (!had || cost < had.cost) found.set(key, { side, from: s.at, dir: wayOf(angle), cost });
  }
  return [...found.values()];
}

/** The places two of them share. */
function meets(a: Ray | Ring, b: Ray | Ring): V2[] {
  if ('r' in a && 'r' in b) {
    const d = far(a.from, b.from);
    if (d < 1e-9 || d > a.r + b.r + 1e-9 || d < Math.abs(a.r - b.r) - 1e-9) return [];
    const along = (d * d + a.r * a.r - b.r * b.r) / (2 * d);
    const h = Math.sqrt(Math.max(0, a.r * a.r - along * along));
    const dir: V2 = [(b.from[0] - a.from[0]) / d, (b.from[1] - a.from[1]) / d];
    const m = out(a.from, dir, along);
    return [out(m, [-dir[1], dir[0]], h), out(m, [dir[1], -dir[0]], h)];
  }
  if ('r' in a) return meets(b, a);
  if ('r' in b) {
    const w = sub(a.from, b.from);
    const half = dot(a.dir, w);
    const under = half * half - dot(w, w) + b.r * b.r;
    if (under < 0) return [];
    const root = Math.sqrt(under);
    return [-half - root, -half + root].filter((t) => t > 1e-6).map((t) => out(a.from, a.dir, t));
  }
  const det = across(a.dir, b.dir);
  // Two lines nearly one way cross anywhere.
  if (Math.abs(det) < 0.05) return [];
  const w = sub(b.from, a.from);
  const [t, u] = [across(w, b.dir) / det, across(w, a.dir) / det];
  return t > 1e-6 && u > 1e-6 ? [out(a.from, a.dir, t)] : [];
}
const nearest = (l: readonly V2[], p: V2): V2 | null => l.reduce<V2 | null>((x, y) => (x === null || far(y, p) < far(x, p) ? y : x), null);

/** What was typed, as the ray or circle the corner lies on; an angle is on the side of its neighbor where the pointer is. */
function curveOf(t: Typed, s: Side, p: V2): Ray | Ring {
  if (t.of === 'length') return { side: t.side, from: s.at, r: t.value };
  const base = s.next ?? 0;
  const left = wrapped(wayTo(s, p) - base) < 0 ? -1 : 1;
  return { side: t.side, from: s.at, dir: wayOf(base + left * t.value * RAD), cost: 0 };
}

/**
 * The corner for a pointer at `p`: what was typed holds (two at most, the last ones), and with `snap` its sides go to steps within `near`
 * feet. `level`: a corner to line up with along a side that holds, for a shape that closes square. Null: what was typed has no place in common.
 */
export function fitCorner(p: V2, sides: readonly Side[], o: { readonly near: number; readonly snap: boolean; readonly typed?: readonly Typed[]; readonly level?: V2 | undefined }): Fitted | null {
  const typed = (o.typed ?? []).filter((t) => sides[t.side]).slice(-2);
  const held = typed.map((t) => curveOf(t, sides[t.side]!, p));
  const angled = held.flatMap((h) => ('dir' in h ? [h.side] : []));
  if (held.length === 2) {
    const at = nearest(meets(held[0]!, held[1]!), p);
    return at && { at, held: angled, level: false };
  }
  const levelled = (at: V2, r: Ray): { at: V2; level: boolean } => {
    const t = o.level && dot(sub(o.level, r.from), r.dir);
    if (t === undefined || t <= 1e-6 || !o.snap) return { at, level: false };
    const foot = out(r.from, r.dir, t);
    return far(foot, at) <= o.near ? { at: foot, level: true } : { at, level: false };
  };
  const one = held[0];
  if (one) {
    const s = sides[one.side]!;
    let at: V2;
    if ('r' in one) at = far(s.at, p) < 1e-6 ? out(s.at, [1, 0], one.r) : out(s.at, wayOf(wayTo(s, p)), one.r);
    else {
      const t = dot(sub(p, one.from), one.dir);
      at = out(one.from, one.dir, t > 1e-6 ? t : far(p, one.from));
    }
    if (!o.snap) return { at, held: angled, level: false };
    // A step of either side that crosses what was typed near here.
    let best: { at: V2; side: number; cost: number } | null = null;
    sides.forEach((x, i) => {
      if ('dir' in one && i === one.side) return;
      for (const r of raysNear(at, x, i, o.near)) {
        const q = nearest(meets(one, r), at);
        if (q && far(q, at) <= o.near && (!best || r.cost < best.cost)) best = { at: q, side: i, cost: r.cost };
      }
    });
    const found = best as { at: V2; side: number } | null;
    if (found) return { at: found.at, held: [...angled, found.side], level: false };
    return 'dir' in one ? { ...levelled(at, one), held: angled } : { at, held: angled, level: false };
  }
  if (!o.snap) return { at: p, held: [], level: false };
  const rays = sides.map((s, i) => raysNear(p, s, i, o.near));
  let both: { at: V2; held: number[]; cost: number } | null = null;
  for (const a of rays[0] ?? [])
    for (const b of rays[1] ?? [])
      for (const q of meets(a, b)) {
        const cost = far(q, p) + a.cost + b.cost;
        if (far(q, p) <= o.near && (!both || cost < both.cost)) both = { at: q, held: [a.side, b.side], cost };
      }
  if (both) return { at: both.at, held: both.held, level: false };
  const single = rays.flat().reduce<Ray | null>((x, y) => (x === null || y.cost < x.cost ? y : x), null);
  if (!single) return { at: p, held: [], level: false };
  return { ...levelled(out(single.from, single.dir, dot(sub(p, single.from), single.dir)), single), held: [single.side] };
}

/** A side by the places it is drawn between, on whatever surface: its end that stays, and where the side next to it goes from there. */
export interface SidePlace {
  readonly at: V2;
  readonly next: V2 | null;
  readonly refs?: readonly number[];
  readonly step?: number;
  /** It is no wall by itself (the way out of a doorway): its figures show only while it holds. */
  readonly loose?: boolean;
}

/** The two sides of corner `i` of an outline or a path; a bent one has no angle, and isn't there. */
export function sidesOf(corners: readonly api.Corner[], closed: boolean, i: number): SidePlace[] {
  const n = corners.length;
  const at = (k: number): number | null => (closed ? (k + n) % n : k >= 0 && k < n ? k : null);
  const straight = (k: number | null): boolean => k !== null && !corners[k]!.bulge;
  const place = (end: number | null, side: number | null, beyond: number | null, its: number | null): SidePlace[] =>
    end === null || end === i || !straight(side) ? [] : [{ at: corners[end]!.at, next: beyond !== null && beyond !== i && straight(its) ? corners[beyond]!.at : null }];
  const [a, b] = [at(i - 1), at(i + 1)];
  // Side k goes from corner k to the next one.
  return [...place(a, a, at(i - 2), at(i - 2)), ...place(b, i, at(i + 2), b)];
}
