// SPDX-License-Identifier: MIT
// An outline in numbers: corners, each sharp or round, that a form's sections are drawn with. No canvas and no ship.
// The core makes the same points of it (rust/src/companion/outline.rs), number for number; both have the same test cases. Feet.
//
// A half is what lies at u >= 0, from the bottom up; the other half is its mirror image across u = 0. Its first and last corner may stand on
// the middle or off it: off it, a level side joins the corner to its image.
import type * as api from '@drydock-soh/core/api';
import { FEET_PER_METER } from '../../shared/grid-snap';

/** Sharp, or round with a radius. A radius its sides have no room for is as large as they have. */
export interface OutlineCorner {
  /** Its own among the outline's, and never FROM_MIDDLE. */
  readonly id: string;
  /** Across and up. */
  readonly at: api.Vec2;
  /** 0 for a sharp one. */
  readonly radius: number;
}
export interface Outline {
  readonly corners: readonly OutlineCorner[];
  /** The last corner leads back to the first; a half closes over the middle. */
  readonly closed: boolean;
  readonly half: boolean;
}

/** What stands for the line from the middle to a half's first corner. No corner has it for an id. */
export const FROM_MIDDLE = 'middle';
/** How many points a round corner is. */
export const ROUND_POINTS = 5;
/** Nearer to the middle than this is on it. */
const ON_FT = 1e-6;
/** Neighbors nearer than a millimeter are one corner to the eye, and a face between them is none. */
const SHORT_FT = 0.001 * FEET_PER_METER;
/** A corner that turns less than about 2.5 degrees is a straight line, whatever its radius. */
const STRAIGHT_RAD = 1.549;

export interface OutlinePoint {
  readonly at: api.Vec2;
  readonly corner: string;
}
const held = (o: Outline, [u, v]: api.Vec2): api.Vec2 => [o.half ? Math.max(0, u) : u, v];
const mirror = ([u, v]: api.Vec2): api.Vec2 => [0 - u, v];
const onMiddle = ([u]: api.Vec2): boolean => u <= ON_FT;
const far = (a: api.Vec2, b: api.Vec2): number => Math.hypot(b[0] - a[0], b[1] - a[1]);
const indexOf = (o: Outline, id: string): number => o.corners.findIndex((c) => c.id === id);
const withCorners = (o: Outline, corners: readonly OutlineCorner[]): Outline => ({ ...o, corners });

/** Gives a corner a radius, no larger than its sides leave room for beside their other corners as they are now. */
export function roundCorner(o: Outline, id: string, radius: number): Outline {
  const i = indexOf(o, id);
  if (i < 0) return o;
  const most = mostRadius(o, id);
  return withCorners(o, o.corners.map((c, k) => (k === i ? { ...c, radius: Math.max(0, Math.min(radius, most)) } : c)));
}
/** The largest radius a corner can have beside its neighbors as they are; 0 for one that doesn't turn. */
export function mostRadius(o: Outline, id: string): number {
  const i = indexOf(o, id);
  const b = i < 0 ? null : bendOf(o, i);
  if (!b) return 0;
  const taken = cuts(o);
  // Beside its own image a corner has half of the side they share.
  const room = (side: Side): number => (side.with === i ? side.long / 2 : side.long - (side.with === null ? 0 : taken[side.with]!));
  return Math.max(0, Math.min(room(b.before), room(b.after))) * b.tan;
}

// ------------------------------------------------------------------ round corners

/** The side to a neighbor: how long, and which corner stands at its far end; null: the end of a line. */
interface Side {
  readonly to: api.Vec2;
  readonly long: number;
  readonly with: number | null;
}
interface Bend {
  readonly before: Side;
  readonly after: Side;
  /** The tangent of half the angle between its sides: a radius over how much of each side it takes. */
  readonly tan: number;
}

/** What lies on either side of corner `i`; null at the end of a line, and where nothing turns. */
function bendOf(o: Outline, i: number): Bend | null {
  const { corners, closed, half } = o;
  const n = corners.length, { at } = corners[i]!;
  const side = (k: number, image: boolean): Side => {
    const to = image ? mirror(corners[k]!.at) : corners[k]!.at;
    return { to, long: far(at, to), with: k };
  };
  // Past a half's end comes its image: of the corner itself, or of its other neighbor when it stands on the middle.
  const past = (inward: number): Side | null => (!closed || n < 2 ? null : half ? (onMiddle(at) ? side(inward, true) : side(i, true)) : side((i + n + (inward > i ? -1 : 1)) % n, false));
  const before = i > 0 ? side(i - 1, false) : past(1), after = i < n - 1 ? side(i + 1, false) : past(n - 2);
  if (!before || !after || before.long < ON_FT || after.long < ON_FT) return null;
  const cos = ((before.to[0] - at[0]) * (after.to[0] - at[0]) + (before.to[1] - at[1]) * (after.to[1] - at[1])) / (before.long * after.long);
  const angle = Math.acos(Math.max(-1, Math.min(1, cos))) / 2;
  return angle > STRAIGHT_RAD || angle < ON_FT ? null : { before, after, tan: Math.tan(angle) };
}

/** How much of its sides each corner's rounding takes. Two that want more of a side than it has share it by what they want. */
function cuts(o: Outline): readonly number[] {
  const bends = o.corners.map((_, i) => bendOf(o, i));
  const want = o.corners.map((c, i) => (bends[i] && c.radius > 0 ? c.radius / bends[i].tan : 0));
  return want.map((w, i) => {
    const b = bends[i];
    if (!b || w === 0) return 0;
    const share = (s: Side): number => Math.min(1, s.long / (w + (s.with === null ? 0 : want[s.with]!)));
    return w * Math.min(share(b.before), share(b.after));
  });
}

/** The arc in place of corner `i`, from its side before to the one after. */
function arc(o: Outline, i: number, cut: number): readonly api.Vec2[] {
  const { at } = o.corners[i]!;
  const b = cut > 0 ? bendOf(o, i) : null;
  if (!b) return Array.from({ length: ROUND_POINTS }, () => at);
  const way = ({ to, long }: Side): api.Vec2 => [(to[0] - at[0]) / long, (to[1] - at[1]) / long];
  const [p, q] = [way(b.before), way(b.after)];
  const from: api.Vec2 = [at[0] + p[0] * cut, at[1] + p[1] * cut], to: api.Vec2 = [at[0] + q[0] * cut, at[1] + q[1] * cut];
  const r = cut * b.tan, half = Math.atan(b.tan);
  const mid = [p[0] + q[0], p[1] + q[1]] as const, long = Math.hypot(...mid), out = r / Math.sin(half) / long;
  const center = [at[0] + mid[0] * out, at[1] + mid[1] * out] as const;
  // It turns as the outline does, by what is left of a half turn.
  const turn = (Math.PI - 2 * half) * (q[0] * p[1] - q[1] * p[0] > 0 ? 1 : -1);
  const spoke = [from[0] - center[0], from[1] - center[1]] as const;
  return Array.from({ length: ROUND_POINTS }, (_, k): api.Vec2 => {
    if (k === 0) return from;
    if (k === ROUND_POINTS - 1) return to;
    const [c, s] = [Math.cos((turn * k) / (ROUND_POINTS - 1)), Math.sin((turn * k) / (ROUND_POINTS - 1))];
    return [center[0] + spoke[0] * c - spoke[1] * s, center[1] + spoke[0] * s + spoke[1] * c];
  });
}

/**
 * The points it is made of, in order: one a sharp corner, five a round one; of one that stands on a half's middle only those of this half. A
 * radius that its sides have no room for is drawn as large as they have. `round`: corners that get their five points all the same, in one place
 * when they are sharp, as every section of a form has as many.
 */
export function pointsOf(o: Outline, round: (id: string) => boolean = () => false): readonly OutlinePoint[] {
  const taken = cuts(o);
  const last = o.corners.length - 1, middle = (ROUND_POINTS - 1) / 2;
  return o.corners.flatMap((c, i): readonly OutlinePoint[] => {
    if (taken[i] === 0 && !round(c.id)) return [{ at: c.at, corner: c.id }];
    const all = arc(o, i, taken[i]!);
    const mine = o.half && o.closed && onMiddle(c.at) ? (i === 0 ? all.slice(middle) : i === last ? all.slice(0, middle + 1) : all) : all;
    return mine.map((at) => ({ at: held(o, at), corner: c.id }));
  });
}

/** The way round all of it: a half with its image, which has the same corners' ids. */
export function loopOf(o: Outline, round?: (id: string) => boolean): readonly OutlinePoint[] {
  const own = pointsOf(o, round);
  if (!o.half) return own;
  const image = own.filter((p, i) => !((i === 0 || i === own.length - 1) && onMiddle(p.at))).map((p) => ({ ...p, at: mirror(p.at) }));
  return [...own, ...image.reverse()];
}

// ------------------------------------------------------------------ what can't be

/** The corners alone, all the way round. */
function cornersRound(o: Outline): readonly api.Vec2[] {
  return loopOf(withCorners(o, o.corners.map((c) => ({ ...c, radius: 0 })))).map((p) => p.at);
}

/**
 * Why nothing can be made of it: its line crosses or touches itself, or two neighbors are in one place, or too few corners are left. A form may
 * have neighbors in one place, so its pane heeds 'crosses' alone.
 */
export function whyNot(o: Outline): 'crosses' | 'short' | null {
  const all = cornersRound(o);
  const line = all.filter((p, i) => i === 0 || far(all[i - 1]!, p) > SHORT_FT);
  while (o.closed && line.length > 1 && far(line[0]!, line.at(-1)!) <= SHORT_FT) line.pop();
  const n = line.length, sides = o.closed ? n : n - 1;
  for (let i = 0; i < sides; i++) {
    const a = line[i]!, b = line[(i + 1) % n]!;
    // The next side may not go back over this one.
    if (n > 2 && (o.closed || i + 2 < n)) {
      const c = line[(i + 2) % n]!;
      if (Math.abs(turn(a, b, c)) <= ON_FT * far(a, b) && (c[0] - b[0]) * (b[0] - a[0]) + (c[1] - b[1]) * (b[1] - a[1]) < 0) return 'crosses';
    }
    for (let k = i + 2; k < sides; k++) {
      if (o.closed && (k + 1) % n === i) continue;
      if (meet(a, b, line[k]!, line[(k + 1) % n]!)) return 'crosses';
    }
  }
  return line.length < all.length || (o.closed ? n < 3 : n < 2) ? 'short' : null;
}
/** Twice the area of a triangle, over 0 where it turns left. */
const turn = (a: api.Vec2, b: api.Vec2, c: api.Vec2): number => (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
/** Whether two sides have a place in common, their ends included. */
function meet(a: api.Vec2, b: api.Vec2, c: api.Vec2, d: api.Vec2): boolean {
  const between = (p: api.Vec2, q: api.Vec2, x: api.Vec2): boolean => [0, 1].every((k) => Math.min(p[k]!, q[k]!) - ON_FT <= x[k]! && x[k]! <= Math.max(p[k]!, q[k]!) + ON_FT);
  const zero = (t: number, p: api.Vec2, q: api.Vec2): boolean => Math.abs(t) <= ON_FT * far(p, q);
  const [t1, t2, t3, t4] = [turn(a, b, c), turn(a, b, d), turn(c, d, a), turn(c, d, b)];
  if ((zero(t1, a, b) && between(a, b, c)) || (zero(t2, a, b) && between(a, b, d)) || (zero(t3, c, d) && between(c, d, a)) || (zero(t4, c, d) && between(c, d, b))) return true;
  return t1 > 0 !== t2 > 0 && t3 > 0 !== t4 > 0;
}
