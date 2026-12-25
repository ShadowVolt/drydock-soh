// SPDX-License-Identifier: MIT
// A corridor's path as the hand changes it: a stretch moved aside, bent or rolled, a corner moved, an end raised. Plain
// numbers in, a new run out, always worked out from the run a drag began with. A stretch keeps its id, so the doors in its
// side stay on it; a new one takes the next free number.
//
// Prior art: the connectors of diagram editors (draw.io, Figma): a stretch dragged aside slides its two corners along the
// neighbors, and where there is no neighbor to slide on, or it runs the same way, a new pair of corners is put in. An end
// that holds on to something never turns, so what it holds on to stays joined.
import type * as api from '@drydock-soh/core/api';
import { between, toward } from '../../shared/joint-math';

/** What of a corridor is held. A joint's leg is the one that ends there; null is the start. */
export type LegHandle =
  | { readonly kind: 'joint'; readonly leg: string | null }
  /** A stretch moved aside, or a bent one bent further. */
  | { readonly kind: 'bend'; readonly leg: string }
  /** A straight stretch made a curve through the place. */
  | { readonly kind: 'curve'; readonly leg: string }
  | { readonly kind: 'roll'; readonly leg: string }
  | { readonly kind: 'height'; readonly end: 'start' | 'end' };

/** Which ends are at a doorway: they stay where they are and as they face. */
export interface HeldEnds {
  readonly start: boolean;
  readonly end: boolean;
}

type V3 = api.Vec3;
export type Flat = readonly [number, number];
/** Two stretches this near to one way can't slide on each other. */
const ONE_WAY = 0.1;
/** Where along a stretch it steps aside when an end holds it. */
const ASIDE = 0.25;
const LEAST_FT = 0.05;
/** A hair over the least radius, so that rounding never puts a held bend under it. */
const CLEAR = 1 + 1e-6;

const flat = (a: V3, b: V3): Flat | null => {
  const [x, y] = [b[0] - a[0], b[1] - a[1]];
  const l = Math.hypot(x, y);
  return l > 1e-6 ? [x / l, y / l] : null;
};
const across = (a: Flat, b: Flat): number => a[0] * b[1] - a[1] * b[0];

/** The run's places in order: its start, then each leg's end. */
export const runPoints = (run: api.Run): V3[] => [run.start, ...run.legs.map((l) => l.to)];

/** The middle of a leg, on its curve. */
export function legMiddle(run: api.Run, i: number): V3 {
  const [a, b] = [runPoints(run)[i]!, run.legs[i]!.to];
  const mid = between(a, b, 0.5);
  const bulge = run.legs[i]!.bulge ?? 0;
  // A bend to the left swells to the right of the straight line.
  return [mid[0] + ((b[1] - a[1]) / 2) * bulge, mid[1] - ((b[0] - a[0]) / 2) * bulge, mid[2]];
}
/** The way a leg goes at its middle, level. */
export const legWay = (run: api.Run, i: number): Flat => flat(runPoints(run)[i]!, run.legs[i]!.to) ?? [1, 0];

/** The bulge of the curve that leaves `a` in the direction `way` and ends at `b`: 0 for straight on. */
export function smoothBulge(way: Flat, a: V3, b: V3): number {
  const chord = flat(a, b);
  if (!chord) return 0;
  // The curve turns by twice the angle between the way it leaves and the straight line; its bulge is the tangent of a quarter of that.
  const half = Math.atan2(across(way, chord), way[0] * chord[0] + way[1] * chord[1]);
  return Math.abs(half) < 1e-3 ? 0 : Math.max(-4, Math.min(4, Math.tan(half / 2)));
}
/** The way a leg goes where it ends. */
export function endWay(a: V3, leg: Pick<api.Leg, 'to' | 'bulge'>): Flat {
  const c = flat(a, leg.to) ?? [1, 0];
  const turn = 2 * Math.atan(leg.bulge ?? 0);
  return [c[0] * Math.cos(turn) - c[1] * Math.sin(turn), c[0] * Math.sin(turn) + c[1] * Math.cos(turn)];
}

const turnOf = (a: Flat, b: Flat): number => Math.atan2(across(a, b), a[0] * b[0] + a[1] * b[1]);

/** A way into a doorway: one or two bends, each from the end of the last. Or how far off the last place would have to be, the same way, for one that is wide enough; Infinity: from there no two bends reach it. */
export type WayIn = { readonly legs: readonly { readonly to: V3; readonly bulge: number }[] } | { readonly needsFt: number };

/**
 * The curve that leaves `a` in the direction `way` and arrives at `b` in the direction `into`: two arcs that share a direction where
 * they meet (a biarc), so there is no corner on the way and none at the door. `width`: the corridor's, no arc tighter than half of it.
 *
 * Prior art: Bolton, "Biarc curves" (1975). With the meeting place on the line between the two ends' tangents, `p` feet out of `a` and
 * `k * p` feet back from `b`, those two points are `p + k * p` apart: a square equation in p with one root over 0. Which k is best is
 * left open there: here it's the one that turns little and keeps its tighter arc wide.
 */
export function curveInto(a: V3, way: Flat, b: V3, into: Flat, width: number): WayIn {
  const v: Flat = [b[0] - a[0], b[1] - a[1]];
  const far = Math.hypot(v[0], v[1]);
  const least = (width / 2) * CLEAR;
  const [va, vb, c] = [v[0] * way[0] + v[1] * way[1], v[0] * into[0] + v[1] * into[1], way[0] * into[0] + way[1] * into[1]];
  interface Biarc {
    readonly mid: Flat;
    /** How far each arc turns, to the left over 0. */
    readonly turns: Flat;
    readonly tightest: number;
    readonly cost: number;
  }
  const at = (log: number): Biarc | null => {
    const k = Math.exp(log);
    const [A, B] = [2 * k * (c - 1), -2 * (va + k * vb)];
    const p = Math.abs(A) < 1e-9 ? -(far * far) / B : (-B - Math.sqrt(B * B - 4 * A * far * far)) / (2 * A);
    if (!(p > 1e-6) || !Number.isFinite(p)) return null;
    const q = k * p;
    const from: Flat = [a[0] + way[0] * p, a[1] + way[1] * p];
    const to: Flat = [b[0] - into[0] * q, b[1] - into[1] * q];
    const t: Flat = [(to[0] - from[0]) / (p + q), (to[1] - from[1]) / (p + q)];
    const turns: Flat = [turnOf(way, t), turnOf(t, into)];
    const radius = (tangent: number, turn: number): number => (Math.abs(turn) < 1e-6 ? Infinity : tangent / Math.tan(Math.abs(turn) / 2));
    const tightest = Math.min(radius(p, turns[0]), radius(q, turns[1]));
    return { mid: [from[0] + t[0] * p, from[1] + t[1] * p], turns, tightest, cost: Math.abs(turns[0]) + Math.abs(turns[1]) + least / tightest };
  };
  if (far < 1e-6) return { needsFt: Infinity };
  // The best of a few shares, then nearer to it, so that the curve doesn't jump as the pointer moves.
  const STEP = 0.35;
  const all = Array.from({ length: 21 }, (_, i) => (i - 10) * STEP).flatMap((log) => {
    const w = at(log);
    return w ? [{ log, w }] : [];
  });
  const wide = all.filter((x) => x.w.tightest >= least);
  if (!wide.length) {
    const most = Math.max(0, ...all.map((x) => x.w.tightest));
    // The same shape grown until its tighter arc is wide enough. One many times over is no advice.
    const grown = most > 0 ? (far * least) / most : Infinity;
    return { needsFt: grown > 8 * Math.max(far, width) ? Infinity : grown };
  }
  let best = wide.reduce((x, y) => (y.w.cost < x.w.cost ? y : x));
  for (let step = STEP / 2; step > 1e-4; step /= 2) {
    for (const log of [best.log - step, best.log + step]) {
      const w = at(log);
      if (w && w.tightest >= least && w.cost < best.w.cost) best = { log, w };
    }
  }
  const { mid, turns } = best.w;
  const [m, n] = [Math.hypot(mid[0] - a[0], mid[1] - a[1]), Math.hypot(b[0] - mid[0], b[1] - mid[1])];
  const bulge = (turn: number): number => (Math.abs(turn) < 1e-3 ? 0 : Math.tan(turn / 4));
  if (m < LEAST_FT || n < LEAST_FT || (!bulge(turns[0]) && !bulge(turns[1]))) return { legs: [{ to: b, bulge: bulge(turns[0] + turns[1]) }] };
  // Its height goes evenly along both.
  const long = (chord: number, turn: number): number => (Math.abs(turn) < 1e-6 ? chord : (chord * Math.abs(turn)) / (2 * Math.sin(Math.abs(turn) / 2)));
  const [l, r] = [long(m, turns[0]), long(n, turns[1])];
  return { legs: [{ to: [mid[0], mid[1], a[2] + ((b[2] - a[2]) * l) / (l + r)], bulge: bulge(turns[0]) }, { to: b, bulge: bulge(turns[1]) }] };
}

/** The way a leg goes where it starts, at `a`. */
export function startWay(a: V3, leg: Pick<api.Leg, 'to' | 'bulge'>): Flat {
  const [x, y] = endWay(a, { to: leg.to, bulge: -(leg.bulge ?? 0) });
  return [x, y];
}

function nextId(legs: readonly api.Leg[]): () => string {
  const stem = /^(\D*)\d+$/.exec(legs[0]?.id ?? '')?.[1] ?? 'l';
  let n = Math.max(0, ...legs.map((l) => Number(/(\d+)$/.exec(l.id)?.[1] ?? 0)));
  return () => `${stem}${++n}`;
}
/** A leg without a bulge of nothing. */
function legOf(l: api.Leg, to: V3, bulge = l.bulge): api.Leg {
  const { bulge: _, ...rest } = l;
  return { ...rest, to, ...(bulge ? { bulge } : {}) };
}
/** A leg that goes straight the way its ends are, not leaning between them. */
function squared(l: api.Leg): api.Leg {
  const { facing: _, ...rest } = l;
  return rest;
}

/** `now` with a bent stretch at a doorway still square to it, as it was in `was`: its other end moved, so it takes another bend. */
function squareEnds(was: api.Run, now: api.Run, held: HeldEnds): api.Run {
  if (now.closed) return now;
  const legs = [...now.legs];
  const [a, z] = [was.legs[0], was.legs.at(-1)];
  const last = legs.length - 1;
  if (held.start && a?.bulge && legs[0]!.id === a.id) legs[0] = legOf(legs[0]!, legs[0]!.to, smoothBulge(startWay(was.start, a), now.start, legs[0]!.to));
  if (held.end && z?.bulge && legs[last]!.id === z.id && !(held.start && last === 0)) {
    const into = endWay(runPoints(was).at(-2)!, z);
    legs[last] = legOf(legs[last]!, legs[last]!.to, -smoothBulge([-into[0], -into[1]], legs[last]!.to, runPoints(now).at(-2)!));
  }
  return { ...now, legs };
}

/** `run` with leg `i` moved `by` feet to its left. */
function aside(run: api.Run, i: number, by: number, held: HeldEnds): api.Run {
  const p = runPoints(run);
  const n = run.legs.length;
  const way = legWay(run, i);
  const left: Flat = [-way[1], way[0]];
  const moved = (q: V3): V3 => [q[0] + left[0] * by, q[1] + left[1] * by, q[2]];
  const id = nextId(run.legs);
  /** How one end of the leg goes: its new place, and the corners put in before it where it can't. */
  const end = (at: V3, far: V3, other: number | null, fixed: boolean): { to: V3; step: V3 | null } => {
    const straight = other !== null && !run.legs[other]!.bulge;
    const on = straight ? legWay(run, other) : null;
    const slides = on !== null && Math.abs(across(way, on)) > ONE_WAY;
    if (slides) {
      const k = by / (on[0] * left[0] + on[1] * left[1]);
      return { to: [at[0] + on[0] * k, at[1] + on[1] * k, at[2]], step: null };
    }
    if (!fixed && (other === null || !straight)) return { to: moved(at), step: null };
    // A leg that leans leaves its door square again, as the new bit there does.
    const f = run.legs[i]!.facing;
    const out = f ? ((far[0] - at[0]) * f[0] + (far[1] - at[1]) * f[1]) * ASIDE : 0;
    const step: V3 = f ? [at[0] + f[0] * out, at[1] + f[1] * out, between(at, far, ASIDE)[2]] : between(at, far, ASIDE);
    return { to: moved(step), step };
  };
  const before = i > 0 ? i - 1 : run.closed && n > 1 ? n - 1 : null;
  const after = i < n - 1 ? i + 1 : run.closed && n > 1 ? 0 : null;
  const a = end(p[i]!, p[i + 1]!, before, i === 0 && !run.closed && held.start);
  const b = end(p[i + 1]!, p[i]!, after, i === n - 1 && !run.closed && held.end);
  const legs: api.Leg[] = [];
  let start = run.start;
  run.legs.forEach((l, k) => {
    if (k === i) {
      if (a.step) legs.push({ id: id(), to: a.step }, { id: id(), to: a.to });
      legs.push(legOf(a.step || b.step ? squared(l) : l, b.to));
      if (b.step) legs.push({ id: id(), to: b.step }, { id: id(), to: p[i + 1]! });
      return;
    }
    legs.push(k === before && !a.step && (k === i - 1 || run.closed) ? legOf(l, a.to) : l);
  });
  if (i === 0 && !a.step) start = a.to;
  // A loop's last corner is its start.
  if (run.closed) {
    if (i === n - 1 && !b.step) start = b.to;
    const last = legs.length - 1;
    legs[last] = legOf(legs[last]!, start);
  }
  return squareEnds(run, { ...run, start, legs }, held);
}

/** Whether a corner can go anywhere: not between two stretches that both hold on to a doorway. */
export function jointMoves(run: api.Run, i: number, held: HeldEnds): boolean {
  const n = run.legs.length;
  if (run.closed) return n > 1;
  if (i === 0) return !held.start || n > 0;
  return !(held.start && i === 1 && held.end && i === n - 1);
}

/** `run` with its place `i` (0 the start) at `to`; its height stays. A stretch at a doorway keeps its way, so the corner by it slides along it. */
function corner(run: api.Run, i: number, to: V3, held: HeldEnds): api.Run {
  const p = runPoints(run);
  const n = run.legs.length;
  const was = p[i]!;
  let at: V3 = [to[0], to[1], was[2]];
  const along = (way: Flat): void => {
    const k = (at[0] - was[0]) * way[0] + (at[1] - was[1]) * way[1];
    at = [was[0] + way[0] * k, was[1] + way[1] * k, was[2]];
  };
  if (!run.closed) {
    // An end at a doorway takes its door along the wall: its whole stretch goes aside, facing the same way.
    if ((i === 0 && held.start) || (i === n && held.end)) {
      const leg = i === 0 ? 0 : n - 1;
      const way = legWay(run, leg);
      return aside(run, leg, (at[0] - was[0]) * -way[1] + (at[1] - was[1]) * way[0], { start: i !== 0 && held.start, end: i !== n && held.end });
    }
    if (i === 1 && held.start && !run.legs[0]!.bulge) along(legWay(run, 0));
    else if (i === n - 1 && held.end && !run.legs[n - 1]!.bulge) along(legWay(run, n - 1));
  }
  const legs = run.legs.map((l, k) => (k === i - 1 || (run.closed && i === 0 && k === n - 1) ? legOf(l, at) : l));
  const start = i === 0 || (run.closed && i === n) ? at : run.start;
  return squareEnds(run, { ...run, start, legs }, held);
}

/** The bulge with which leg `i` goes through the place `to`. */
function through(run: api.Run, i: number, to: V3): number {
  const [a, b] = [runPoints(run)[i]!, run.legs[i]!.to];
  const way = legWay(run, i);
  const half = Math.hypot(b[0] - a[0], b[1] - a[1]) / 2;
  const [mx, my] = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
  // How far to the right of the straight line, over half its length; a half circle at most.
  const k = ((to[0] - mx) * way[1] - (to[1] - my) * way[0]) / Math.max(half, 1e-6);
  const most = mostBulge(run, i);
  return Math.abs(k) * half < LEAST_FT ? 0 : Math.max(-most, Math.min(most, k));
}

/**
 * The most leg `i` bends, up to a half circle: core takes no bend whose radius is under half the corridor's width, as its
 * inner wall would fold over (rust/src/interior/runs.rs). The radius is c(1 + b²) / 4b, with c the straight line's length.
 */
export function mostBulge(run: api.Run, i: number): number {
  const [a, b] = [runPoints(run)[i]!, run.legs[i]!.to];
  const [c, w] = [Math.hypot(b[0] - a[0], b[1] - a[1]), run.width * CLEAR];
  return c >= w ? 1 : c / (w + Math.sqrt(w * w - c * c));
}
/** Whether leg `i` is bent as far as the corridor's width lets it, short of a half circle. */
export function atLeastRadius(run: api.Run, i: number): boolean {
  const most = mostBulge(run, i);
  return most < 1 && Math.abs(run.legs[i]!.bulge ?? 0) >= most - 1e-9;
}
/** The end of a leg that leaves `a` with a bend of `bulge`: at `b`, or further out the same way where the bend would be too tight. */
export function roomToBend(a: V3, b: V3, bulge: number, width: number): V3 {
  const c = Math.hypot(b[0] - a[0], b[1] - a[1]);
  const least = (2 * width * CLEAR * Math.abs(bulge)) / (1 + bulge * bulge);
  return c >= least || c < 1e-6 ? b : [a[0] + ((b[0] - a[0]) * least) / c, a[1] + ((b[1] - a[1]) * least) / c, b[2]];
}

/** Whether a leg can be a curve: not one that ends at a doorway, which it has to meet straight. */
export const mayCurve = (run: api.Run, i: number, held: HeldEnds): boolean => run.closed || !((i === 0 && held.start) || (i === run.legs.length - 1 && held.end));

/** `run` with the handle at `to` (in the run's frame), or rolled (radians) or raised (feet) by `by`; legs keep their ids, so side doors stay on them. */
export function runWith(run: api.Run, held: LegHandle, to: api.Vec3 | { readonly by: number }, ends: HeldEnds = { start: false, end: false }): api.Run {
  const by = 'by' in to ? to.by : 0;
  const at: V3 = 'by' in to ? [0, 0, 0] : to;
  if (held.kind === 'height') {
    if (held.end === 'start') return { ...run, start: toward(run.start, [0, 0, 1], by) };
    const last = run.legs.length - 1;
    return { ...run, legs: run.legs.map((l, i) => (i === last ? { ...l, to: toward(l.to, [0, 0, 1], by) } : l)) };
  }
  if (held.kind === 'joint') {
    const i = held.leg === null ? 0 : run.legs.findIndex((l) => l.id === held.leg) + 1;
    return held.leg !== null && i === 0 ? run : corner(run, i, at, ends);
  }
  const i = run.legs.findIndex((l) => l.id === held.leg);
  const leg = run.legs[i];
  if (!leg) return run;
  const put = (l: api.Leg): api.Run => ({ ...run, legs: run.legs.map((x, k) => (k === i ? l : x)) });
  if (held.kind === 'roll') {
    const roll = (leg.roll ?? 0) + by;
    const { roll: _, ...rest } = leg;
    return put(Math.abs(roll) < 1e-9 ? rest : { ...rest, roll });
  }
  if (held.kind === 'curve' || leg.bulge) return mayCurve(run, i, ends) ? put(legOf(leg, leg.to, through(run, i, at))) : run;
  const [mid, way] = [legMiddle(run, i), legWay(run, i)];
  return aside(run, i, (at[0] - mid[0]) * -way[1] + (at[1] - mid[1]) * way[0], ends);
}

/** Whether two runs are the same to the eye: a drag back where it began. */
export function sameRun(a: api.Run, b: api.Run): boolean {
  const near = (x: number, y: number): boolean => Math.abs(x - y) < 1e-6;
  const at = (p: V3, q: V3): boolean => p.every((x, i) => near(x, q[i]!));
  return a.closed === b.closed && near(a.width, b.width) && near(a.height, b.height) && at(a.start, b.start) && a.legs.length === b.legs.length &&
    a.legs.every((l, i) => l.id === b.legs[i]!.id && at(l.to, b.legs[i]!.to) && near(l.bulge ?? 0, b.legs[i]!.bulge ?? 0) && near(l.roll ?? 0, b.legs[i]!.roll ?? 0));
}
