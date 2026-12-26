// SPDX-License-Identifier: MIT
// A form's cross-sections in numbers: a shape in, a shape out, with no page and no ship. All sections have the same corners in the same order. A
// corner that one section doesn't show lies there on the straight line between two that it does, or in one place with another: it goes along with
// them when they move, and makes way for a rounding beside it. So a side stays four-sided from the first section to the last.
//
// What a section looks like is its outline's (drawing/outline-model.ts), number for number as the core makes it. Feet.
import type * as api from '@drydock-soh/core/api';
import { FEET_PER_METER } from '../../../shared/grid-snap';
import { FROM_MIDDLE, loopOf, mostRadius, pointsOf, ROUND_POINTS, roundCorner, type Outline, type OutlinePoint } from '../../drawing/outline-model';
import type { Reach } from './form-state';

const M = FEET_PER_METER;
type Shape = api.FormShape;
type Section = api.FormSection;
type Axis = Shape['axis'];

/** Which places of a section are across and up, by the form's direction, as FormSection.places says. */
export const ACROSS_UP: Readonly<Record<Axis, readonly [across: 0 | 1, up: 1 | 2]>> = { y: [0, 2], x: [1, 2], z: [0, 1] };
/** Which of a place's three numbers runs along the form. */
export const ALONG: Readonly<Record<Axis, 0 | 1 | 2>> = { x: 0, y: 1, z: 2 };

/** Corners nearer to each other than this are one to the eye and to the hand. */
const SAME_FT = 0.002 * M;
/** A corner that turns less than two degrees lies on a straight line. */
const STRAIGHT_RAD = 0.035;
const NONE_FT = 1e-6;
/** A section dragged this near to its neighbor stands on the same spot: a step in the hull. */
export const STEP_FT = 0.04 * M;
/** The least a section can be made, across and up, and how near to another one a click puts none. */
export const LEAST_FT = 0.01 * M;
/** Between two sections nearer than this the form runs straight, smooth or not. */
const CURVE_FT = 0.25 * M;

const far = (a: api.Vec2, b: api.Vec2): number => Math.hypot(b[0] - a[0], b[1] - a[1]);
const mix = (a: number, b: number, t: number): number => a + (b - a) * t;
const mix2 = (a: api.Vec2, b: api.Vec2, t: number): api.Vec2 => [mix(a[0], b[0], t), mix(a[1], b[1], t)];
const mirror = ([u, v]: api.Vec2): api.Vec2 => [0 - u, v];
const clamp = (v: number, lo: number, hi: number): number => Math.max(lo, Math.min(hi, v));
const inOrder = (l: readonly number[]): readonly number[] => [...l].sort((a, b) => a - b);

// ------------------------------------------------------------------ one section

const outlineOf = (f: Shape, s: Section): Outline => {
  const [a, u] = ACROSS_UP[f.axis];
  return { corners: f.corners.map((id, i) => ({ id, at: [s.places[i]![a]!, s.places[i]![u]!], radius: s.radii[i]! })), closed: true, half: f.half };
};
/** A section as an outline: its corners across and up, with their radii. */
export function outlineOfSection(f: Shape, section: number): Outline {
  return outlineOf(f, f.sections[section]!);
}
/** `s` with that outline. How far along the form each corner stands is as it was. */
function drawnAs(f: Shape, s: Section, o: Outline): Section {
  const [a, u] = ACROSS_UP[f.axis];
  const places = s.places.map((p, i): api.Vec3 => {
    const q: [number, number, number] = [p[0], p[1], p[2]];
    [q[a], q[u]] = o.corners[i]!.at;
    return q;
  });
  return { ...s, places, radii: o.corners.map((c) => c.radius) };
}
const withSectionAs = (f: Shape, i: number, s: Section): Shape => ({ ...f, sections: f.sections.map((x, k) => (k === i ? s : x)) });

/** How many corners the way round has with those of `list` alone: a half's twice, but for one on the middle. */
const countRound = ({ corners, half }: Outline, list: readonly number[]): number => (half ? list.reduce((n, i) => n + (corners[i]!.at[0] > NONE_FT ? 2 : 1), 0) : list.length);

/** The corners that show in an outline, by their places in the list; those in `hold` always do. */
function showing(o: Outline, hold: ReadonlySet<number>): readonly number[] {
  const { corners, half } = o;
  const same = (i: number, k: number): boolean => far(corners[i]!.at, corners[k]!.at) < SAME_FT;
  const spots: number[][] = [];
  corners.forEach((_, i) => {
    const last = spots.at(-1);
    if (last && same(last.at(-1)!, i)) last.push(i);
    else spots.push([i]);
  });
  if (!half && spots.length > 1 && same(spots.at(-1)!.at(-1)!, 0)) spots[0] = [...spots.pop()!, ...spots[0]!];
  // Of several in one place the one in hand stands for all, or else the round one.
  const all = spots.map((l) => l.find((i) => hold.has(i)) ?? l.find((i) => corners[i]!.radius > 0) ?? l[l.length >> 1]!);
  const n = all.length;
  if (n <= (half ? 2 : 3)) return inOrder(all);
  const at = (m: number): api.Vec2 => corners[all[m]!]!.at;
  /** The next one over; past a half's ends comes its image. */
  const beside = (m: number, by: 1 | -1): api.Vec2 => {
    const k = m + by;
    if (k >= 0 && k < n) return at(k);
    return half ? mirror(at(at(m)[0] <= NONE_FT ? m - by : m)) : at((k + n) % n);
  };
  const bends = all.filter((i, m) => {
    if (hold.has(i) || corners[i]!.radius > 0) return true;
    const [a, b, c] = [beside(m, -1), at(m), beside(m, 1)];
    const [p, q] = [[b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]] as const;
    return Math.abs(Math.atan2(p[0] * q[1] - p[1] * q[0], p[0] * q[0] + p[1] * q[1])) > STRAIGHT_RAD;
  });
  return inOrder(countRound(o, bends) >= 3 ? bends : all);
}

/** What lies between two corners that show, and how far along the line from one to the other; null for an end: a half's middle. */
interface Span {
  readonly from: number | null;
  readonly to: number | null;
  readonly inner: readonly { readonly i: number; readonly t: number }[];
}
/** The two ends of a span as the outline is now. A half closes level over its middle. */
function endsOf({ corners }: Outline, s: Pick<Span, 'from' | 'to'>): readonly [api.Vec2, api.Vec2] {
  const [a, b] = [s.from === null ? null : corners[s.from]!.at, s.to === null ? null : corners[s.to]!.at];
  return [a ?? [0, b![1]], b ?? [0, a![1]]];
}
function spansOf(o: Outline, shown: readonly number[]): readonly Span[] {
  const n = o.corners.length;
  const span = (from: number | null, to: number | null): Span => {
    const inner: number[] = [];
    if (from === null) for (let i = 0; i < to!; i++) inner.push(i);
    else for (let i = from + 1; to === null ? i < n : i % n !== to; i++) inner.push(i % n);
    const [a, b] = endsOf(o, { from, to });
    return {
      from, to,
      inner: inner.map((i) => {
        const [before, after] = [far(a, o.corners[i]!.at), far(o.corners[i]!.at, b)];
        return { i, t: before + after < NONE_FT ? 0 : before / (before + after) };
      }),
    };
  };
  if (o.half) return [span(null, shown[0]!), ...shown.map((i, k) => span(i, shown[k + 1] ?? null))];
  return shown.map((i, k) => span(i, shown[(k + 1) % shown.length]!));
}
/** The outline with what lies between its corners put on their lines again, clear of the roundings. */
function settled(o: Outline, shown: readonly number[], spans: readonly Span[]): Outline {
  if (spans.every((s) => s.inner.length === 0)) return o;
  const drawn = pointsOf({ ...o, corners: shown.map((i) => o.corners[i]!) });
  const pointsAt = (i: number): readonly OutlinePoint[] => drawn.filter((p) => p.corner === o.corners[i]!.id);
  const corners = [...o.corners];
  for (const s of spans) {
    if (!s.inner.length) continue;
    const [a, b] = endsOf(o, s);
    const long = far(a, b);
    const first = s.from === null ? 0 : far(a, pointsAt(s.from).at(-1)!.at);
    const last = Math.max(first, long - (s.to === null ? 0 : far(b, pointsAt(s.to)[0]!.at)));
    for (const { i, t } of s.inner) corners[i] = { ...corners[i]!, at: long < NONE_FT ? a : mix2(a, b, clamp(t * long, first, last) / long), radius: 0 };
  }
  return { ...o, corners };
}
/** Section `s` changed by `change`, which moves or rounds corners that show; those in `hold` do. What lies between them goes along. */
function reshaped(f: Shape, s: Section, hold: ReadonlySet<number>, change: (o: Outline, shown: readonly number[]) => Outline): Section {
  const o = outlineOf(f, s);
  const shown = showing(o, hold);
  const spans = spansOf(o, shown);
  return drawnAs(f, s, settled(change(o, shown), shown, spans));
}
/** Corner `k` and those in one place with it, which the hand takes as one. */
function together({ corners }: Outline, k: number): ReadonlySet<number> {
  const out = new Set([k]);
  for (const by of [1, -1]) for (let i = k + by; corners[i] && far(corners[i]!.at, corners[k]!.at) < SAME_FT; i += by) out.add(i);
  return out;
}

/** A corner as one sees it in a section. */
export interface FormCorner {
  readonly id: string;
  /** Where its two sides meet. */
  readonly at: api.Vec2;
  /** Where one takes hold of it: on the hull, in the middle of its rounding. */
  readonly handle: api.Vec2;
  readonly radius: number;
  /** Lies straight along an edge in this section (an active rail from another section). */
  readonly rail?: boolean;
}
/** Where corner `id` sits on the drawn outline of `section` (its rounding's middle if rounded, else its point); null if not in the form. */
export function cornerPlace(f: Shape, section: number, id: string): api.Vec2 | null {
  const s = f.sections[section];
  if (!s) return null;
  const i = f.corners.indexOf(id);
  if (i < 0) return null;
  const o = outlineOf(f, s);
  const c = o.corners[i]!;
  const mine = pointsOf(o).filter((p) => p.corner === id);
  if (!mine.length) return c.at;
  const middle = o.half && c.at[0] <= NONE_FT && mine.length > 1 ? (i === 0 ? 0 : mine.length - 1) : mine.length >> 1;
  return mine[middle]!.at;
}
/** Where a new corner along stretch `after` at `t` would sit in `section`; null if `after` or `section` doesn't exist. */
export function edgePointInSection(f: Shape, section: number, after: string, t: number): api.Vec2 | null {
  const s = f.sections[section];
  if (!s) return null;
  const i = after === FROM_MIDDLE ? -1 : f.corners.indexOf(after);
  const n = f.corners.length;
  if (after !== FROM_MIDDLE && i < 0) return null;
  const to = i + 1 < n ? i + 1 : f.half ? -1 : 0;
  const o = outlineOf(f, s);
  const drawn = pointsOf(o);
  const p = i < 0 ? ([0, o.corners[0]!.at[1]] as const) : drawn.filter((x) => x.corner === f.corners[i]).at(-1)?.at;
  const q = to < 0 ? ([0, o.corners[n - 1]!.at[1]] as const) : drawn.find((x) => x.corner === f.corners[to])?.at;
  return p && q ? mix2(p, q, t) : null;
}
/** The corners of a section that one sees, in order. `inHand` is among them though it doesn't bend yet. */
export function cornersOf(f: Shape, section: number, inHand: string | null = null): readonly FormCorner[] {
  const o = outlineOfSection(f, section);
  const drawn = pointsOf(o);
  const k = inHand === null ? -1 : f.corners.indexOf(inHand);
  return showing(o, new Set(k < 0 ? [] : [k])).map((i) => {
    const c = o.corners[i]!;
    const mine = drawn.filter((p) => p.corner === c.id);
    // Of one round on a half's middle only the points of this half are there: its own middle is the first or the last of them.
    const middle = o.half && c.at[0] <= NONE_FT && mine.length > 1 ? (i === 0 ? 0 : mine.length - 1) : mine.length >> 1;
    return { id: c.id, at: c.at, handle: mine[middle]!.at, radius: c.radius };
  });
}
/** Existing corners from other sections that lie straight along an edge in `section` (not stacked on a shown corner). */
export function railCornersOf(f: Shape, section: number, inHand: string | null = null): readonly FormCorner[] {
  const o = outlineOfSection(f, section);
  const k = inHand === null ? -1 : f.corners.indexOf(inHand);
  const shown = showing(o, new Set(k < 0 ? [] : [k]));
  const shownSet = new Set(shown);
  const onShown = (i: number): boolean => shown.some((s) => far(o.corners[i]!.at, o.corners[s]!.at) < SAME_FT);
  const groups: number[][] = [];
  o.corners.forEach((_, i) => {
    if (shownSet.has(i) || onShown(i)) return;
    const last = groups.at(-1);
    if (last && far(o.corners[last.at(-1)!]!.at, o.corners[i]!.at) < SAME_FT) last.push(i);
    else groups.push([i]);
  });
  return groups.map((g) => {
    const pick = g[g.length >> 1]!;
    const c = o.corners[pick]!;
    return { id: c.id, at: c.at, handle: c.at, radius: 0, rail: true };
  });
}
/** Whether corner `id` bends (or is rounded) in `section`, as opposed to lying straight on an edge. */
export function isActiveCorner(f: Shape, section: number, id: string): boolean {
  const k = f.corners.indexOf(id);
  if (k < 0) return false;
  return showing(outlineOfSection(f, section), new Set()).includes(k);
}
/** 3D longitudinal rail polyline(s) for corner `id` across all sections in ship coordinates (two polylines when mirrored). */
export function railWorld(f: Shape, id: string): readonly (readonly api.Vec3[])[] {
  const ci = f.corners.indexOf(id);
  if (ci < 0 || f.sections.length < 2) return [];
  const [a, u] = ACROSS_UP[f.axis], k = ALONG[f.axis];
  const pts = f.sections.map((s, si): readonly [api.Vec2, number] => [cornerPlace(f, si, id) ?? [s.places[ci]![a]!, s.places[ci]![u]!], s.places[ci]![k]!]);
  const line = (side: 1 | -1): api.Vec3[] => pts.map(([uv, along]) => {
    const q: [number, number, number] = [0, 0, 0];
    [q[a], q[u], q[k]] = [side * uv[0], uv[1], along];
    return inShip(f, q);
  });
  const own = line(1);
  return f.half && pts.some(([uv]) => uv[0] > NONE_FT) ? [own, line(-1)] : [own];
}
/** How many corners the whole section shows, a half's image counted. */
export function cornerCount(f: Shape, section: number): number {
  const o = outlineOfSection(f, section);
  return countRound(o, showing(o, new Set()));
}

/** The way round a section in the form's own frame, its roundings and a half's image in it. */
export function ringOf(f: Shape, s: Section): readonly api.Vec3[] {
  const [a, u] = ACROSS_UP[f.axis], k = ALONG[f.axis];
  const along = new Map(f.corners.map((id, i) => [id, s.places[i]![k]!]));
  return loopOf(outlineOf(f, s)).map(({ at, corner }): api.Vec3 => {
    const q: [number, number, number] = [0, 0, 0];
    [q[a], q[u], q[k]] = [at[0], at[1], along.get(corner)!];
    return q;
  });
}

/** How large a section is, and where. */
export interface SectionSize {
  readonly width: number;
  readonly height: number;
  /** The height of its lowest point, and of its middle. */
  readonly low: number;
  readonly middle: number;
  /** Half way across it. */
  readonly center: number;
}
const sizeOfOutline = (o: Outline): SectionSize => {
  const all = loopOf(o).map((p) => p.at);
  const [u0, u1, v0, v1] = [Math.min(...all.map((p) => p[0])), Math.max(...all.map((p) => p[0])), Math.min(...all.map((p) => p[1])), Math.max(...all.map((p) => p[1]))];
  return { width: u1 - u0, height: v1 - v0, low: v0, middle: (v0 + v1) / 2, center: (u0 + u1) / 2 };
};
export const sizeOf = (f: Shape, section: number): SectionSize => sizeOfOutline(outlineOfSection(f, section));

// ------------------------------------------------------------------ corners

/** How much of a move each section takes. */
function shares(f: Shape, section: number, reach: Reach): readonly number[] {
  if (reach === 'all') return f.sections.map(() => 1);
  if (reach === 'one') return f.sections.map((_, i) => (i === section ? 1 : 0));
  const at = f.sections.map((s) => s.at);
  const wide = Math.max(1.2 * M, (Math.max(...at) - Math.min(...at)) * 0.22);
  return at.map((v) => (1 - Math.min(1, Math.abs(v - at[section]!) / wide) ** 2) ** 2);
}
/** The sections a move reaches, each made anew by how much of it it takes. */
const reached = (f: Shape, section: number, reach: Reach, make: (s: Section, share: number, i: number) => Section): Shape => {
  const share = shares(f, section, reach);
  return { ...f, sections: f.sections.map((s, i) => (share[i]! > 0 ? make(s, share[i]!, i) : s)) };
};

/** Moves corner `id` of a section by `by`, and the other sections with it as far as `reach` has them. One of a half stops at the middle. */
export function movedCorner(f: Shape, section: number, id: string, by: api.Vec2, reach: Reach): Shape {
  const k = f.corners.indexOf(id);
  if (k < 0) return f;
  const along = together(outlineOfSection(f, section), k);
  const across = (u: number): number => (f.half ? Math.max(0, u) : u);
  return reached(f, section, reach, (s, w) =>
    reshaped(f, s, along, (o) => ({ ...o, corners: o.corners.map((c, i) => (along.has(i) ? { ...c, at: [across(c.at[0] + by[0] * w), c.at[1] + by[1] * w] } : c)) })));
}

/** One more corner after corner `after` ('middle': before a half's first), `t` of the straight way to the next, in every section, on the edge where it changes nothing. */
export function withCorner(f: Shape, after: string, t: number): { readonly shape: Shape; readonly corner: string } {
  const [a, u] = ACROSS_UP[f.axis], k = ALONG[f.axis];
  const i = after === FROM_MIDDLE ? -1 : f.corners.indexOf(after);
  const n = f.corners.length;
  const corner = newCorners(f, 1)[0]!;
  const put = <T,>(l: readonly T[], x: T): readonly T[] => [...l.slice(0, i + 1), x, ...l.slice(i + 1)];
  // Past the last corner comes the first, or a half's middle.
  const to = i + 1 < n ? i + 1 : f.half ? -1 : 0;
  const sections = f.sections.map((s): Section => {
    const o = outlineOf(f, s);
    const drawn = pointsOf(o);
    const p = i < 0 ? ([0, o.corners[0]!.at[1]] as const) : drawn.filter((x) => x.corner === f.corners[i]).at(-1)!.at;
    const q = to < 0 ? ([0, o.corners[n - 1]!.at[1]] as const) : drawn.find((x) => x.corner === f.corners[to])!.at;
    const at = mix2(p, q, t);
    // One that leans goes on leaning along the edge.
    const [from, next] = [s.places[i < 0 ? to : i]!, s.places[to < 0 ? i : to]!];
    const [e0, e1] = endsOf(o, { from: i < 0 ? null : i, to: to < 0 ? null : to });
    const long = far(e0, e1);
    const place: [number, number, number] = [0, 0, 0];
    [place[a], place[u], place[k]] = [at[0], at[1], mix(from[k]!, next[k]!, long < NONE_FT ? 0 : far(e0, at) / long)];
    return { ...s, places: put(s.places, place as api.Vec3), radii: put(s.radii, 0) };
  });
  return { shape: { ...f, corners: put(f.corners, corner), sections }, corner };
}

/** Takes a corner out of one section: it lies on the straight line between its neighbors there, and the others keep it. Prunes it from the form if straight in every section. Null for the last ones. */
export function withoutCorner(f: Shape, section: number, id: string): Shape | null {
  const k = f.corners.indexOf(id);
  const s = f.sections[section]!;
  const o = outlineOf(f, s);
  if (k < 0) return null;
  const gone = together(o, k);
  const left = showing(o, new Set([k])).filter((i) => !gone.has(i));
  if (countRound(o, left) < 3) return null;
  const next = withSectionAs(f, section, drawnAs(f, s, settled(o, left, spansOf(o, left))));
  // Drop corners that no longer bend or round in any section so dead rails don't pile up.
  const drop = [...gone].filter((idx) => next.sections.every((sec) => {
    const so = outlineOf(next, sec);
    return sec.radii[idx] === 0 && !showing(so, new Set()).includes(idx);
  }));
  if (!drop.length) return next;
  const dropSet = new Set(drop);
  const keptIdx = next.corners.map((_, i) => i).filter((i) => !dropSet.has(i));
  if (next.sections.some((sec) => countRound(outlineOf(next, sec), keptIdx) < 3)) return next;
  return {
    ...next,
    corners: keptIdx.map((i) => next.corners[i]!),
    sections: next.sections.map((sec) => ({
      ...sec,
      places: keptIdx.map((i) => sec.places[i]!),
      radii: keptIdx.map((i) => sec.radii[i]!),
    })),
  };
}

/** The largest radius a corner of a section has room for. */
export function radiusRoom(f: Shape, section: number, id: string): number {
  const o = outlineOfSection(f, section);
  const shown = showing(o, new Set([f.corners.indexOf(id)]));
  return mostRadius({ ...o, corners: shown.map((i) => o.corners[i]!) }, id);
}
/** Gives a corner a radius, no larger than its sides have room for, in the sections that `reach` has and that bend there. */
export function withRadius(f: Shape, section: number, id: string, radius: number, reach: Reach): Shape {
  const k = f.corners.indexOf(id);
  if (k < 0) return f;
  return reached(f, section, reach, (s, w, i) => {
    const plain = outlineOf(f, s);
    // Where it lies on a straight line there is nothing to round.
    if (i !== section && !showing(plain, new Set()).some((x) => together(plain, k).has(x))) return s;
    return reshaped(f, s, new Set([k]), (o, shown) => {
      const round = roundCorner({ ...o, corners: shown.map((x) => o.corners[x]!) }, id, mix(o.corners[k]!.radius, radius, w));
      return { ...o, corners: o.corners.map((c, x) => (x === k ? round.corners.find((r) => r.id === id)! : c)) };
    });
  });
}

// ------------------------------------------------------------------ whole sections

/** Puts a section to `at` along the form, never past its neighbors; close to one it stands on the same spot, which is a step. `free`: the first or last may go back past its neighbor, which makes a dish. Keeps Custom holes in 1-to-1 lockstep. */
export function movedSection(f: Shape, section: number, at: number, free = false): Shape {
  const s = f.sections[section]!, k = ALONG[f.axis];
  const [before, after] = [f.sections[section - 1]?.at, f.sections[section + 1]?.at];
  // Each neighbor stops it from the side it is on, which in a dish isn't the one its place in the list says.
  const beside = [before, after].filter((v) => v !== undefined);
  const lo = Math.max(-Infinity, ...beside.filter((v) => v < s.at), ...(before === s.at ? [before] : []));
  const hi = Math.min(Infinity, ...beside.filter((v) => v > s.at), ...(after === s.at ? [after] : []));
  let to = free && beside.length < 2 ? at : clamp(at, lo, hi);
  for (const next of beside) if (Math.abs(next - to) < STEP_FT) to = next;
  const by = to - s.at;
  if (by === 0) return f;
  const shiftSection = (sec: Section): Section => {
    const places = sec.places.map((p): api.Vec3 => {
      const q: [number, number, number] = [p[0], p[1], p[2]];
      q[k] += by;
      return q;
    });
    return { ...sec, at: to, places };
  };
  const next = withSectionAs(f, section, shiftSection(s));
  if (!f.holes?.length) return next;
  return {
    ...next,
    holes: f.holes.map((h) => (h.mode === 'custom' && h.sections?.[section]
      ? { ...h, sections: h.sections.map((hs, idx) => (idx === section ? shiftSection(hs) : hs)) }
      : h)),
  };
}

/** The form's skin between section `i` and the next, `t` of the way: straight, or on the curve of a smooth one, whose slope never goes past a neighbor. */
export function sectionBetween(f: Shape, i: number, t: number): Section {
  const [a, b] = [f.sections[i]!, f.sections[i + 1]!];
  const k = ALONG[f.axis];
  const h = b.at - a.at;
  const curved = f.smooth && f.sections.length > 2 && Math.abs(h) >= CURVE_FT;
  const [before, after] = [f.sections[i - 1], f.sections[i + 2]];
  const slope = (ahead: number, by: number): number => (ahead * by <= 0 ? 0 : Math.sign(ahead) * Math.min(Math.abs(ahead), 3 * Math.abs(by)));
  const places = a.places.map((p, c): api.Vec3 => {
    const q = b.places[c]!;
    const on = (x: 0 | 1 | 2): number => {
      const [v, w] = [p[x], q[x]];
      if (!curved || x === k) return mix(v, w, t);
      const by = w - v;
      const m0 = slope(before && b.at !== before.at ? ((w - before.places[c]![x]) / (b.at - before.at)) * h : by, by);
      const m1 = slope(after && after.at !== a.at ? ((after.places[c]![x] - v) / (after.at - a.at)) * h : by, by);
      const [t2, t3] = [t * t, t * t * t];
      return (2 * t3 - 3 * t2 + 1) * v + (t3 - 2 * t2 + t) * m0 + (3 * t2 - 2 * t3) * w + (t3 - t2) * m1;
    };
    return [on(0), on(1), on(2)];
  });
  return { id: a.id, at: mix(a.at, b.at, t), places, radii: a.radii.map((r, c) => mix(r, b.radii[c]!, t)) };
}

const freeSection = (f: Shape): string => `s${f.sections.reduce((n, s) => Math.max(n, Number(/^s(\d+)$/.exec(s.id)?.[1] ?? 0)), 0) + 1}`;
const withSectionIn = (f: Shape, i: number, s: Section): { readonly shape: Shape; readonly section: number } => ({ shape: { ...f, sections: [...f.sections.slice(0, i), s, ...f.sections.slice(i)] }, section: i });

/** One more section between two, on the form's own skin, so the form stays as it is; null outside of the first and last. Keeps Custom holes in 1-to-1 lockstep. */
export function withSection(f: Shape, at: number): { readonly shape: Shape; readonly section: number } | null {
  const i = f.sections.findIndex((s, k) => k + 1 < f.sections.length && (at - s.at) * (at - f.sections[k + 1]!.at) < 0);
  if (i < 0) return null;
  const [a, b] = [f.sections[i]!.at, f.sections[i + 1]!.at];
  const t = (at - a) / (b - a);
  const id = freeSection(f);
  const next = withSectionIn(f, i + 1, { ...sectionBetween(f, i, t), id });
  if (!f.holes?.length) return next;
  const holes = f.holes.map((h): api.FormHole => {
    const hs = holeAsShape(f, h);
    if (!hs || h.mode !== 'custom' || !h.sections || h.sections.length <= i + 1) return h;
    const inserted: Section = { ...sectionBetween(hs, i, t), id, at };
    return { ...h, sections: [...h.sections.slice(0, i + 1), inserted, ...h.sections.slice(i + 1)] };
  });
  return { shape: { ...next.shape, holes }, section: next.section };
}
/** Position `by` past the start or end section, moving outward along the form's actual direction. */
export function endAt(f: Shape, end: 'start' | 'end', by: number): number {
  const [first, last] = [f.sections[0]!, f.sections.at(-1)!];
  const base = end === 'start' ? first : last;
  const neighbor = end === 'start' ? f.sections[1]! : f.sections.at(-2)!;
  const dir = base.at !== neighbor.at ? Math.sign(base.at - neighbor.at)
    : first.at !== last.at ? Math.sign(end === 'start' ? first.at - last.at : last.at - first.at)
    : end === 'start' ? -1 : 1;
  return base.at + dir * by;
}
/** One more section past the first or the last, the same as that one: the form gets longer. Keeps Custom holes in 1-to-1 lockstep. */
export function withEnd(f: Shape, at: number, end?: 'start' | 'end'): { readonly shape: Shape; readonly section: number } {
  const [first, last] = [f.sections[0]!, f.sections.at(-1)!];
  const i = end === 'start' ? 0 : end === 'end' ? f.sections.length : Math.abs(at - first.at) < Math.abs(at - last.at) ? 0 : f.sections.length;
  const like = i === 0 ? first : last;
  const k = ALONG[f.axis];
  const id = freeSection(f);
  const extend = (sec: Section): Section => {
    const places = sec.places.map((p): api.Vec3 => {
      const q: [number, number, number] = [p[0], p[1], p[2]];
      q[k] += at - sec.at;
      return q;
    });
    return { ...sec, id, at, places };
  };
  const next = withSectionIn(f, i, extend(like));
  if (!f.holes?.length) return next;
  const holes = f.holes.map((h): api.FormHole => {
    if (h.mode !== 'custom' || !h.sections?.length) return h;
    const hLike = i === 0 ? h.sections[0]! : h.sections.at(-1)!;
    const hSec = extend(hLike);
    return { ...h, sections: [...h.sections.slice(0, i), hSec, ...h.sections.slice(i)] };
  });
  return { shape: { ...next.shape, holes }, section: next.section };
}
/** Null when only two are left. Keeps Custom holes in 1-to-1 lockstep. */
export function withoutSection(f: Shape, section: number): Shape | null {
  if (f.sections.length <= 2) return null;
  const next: Shape = { ...f, sections: f.sections.filter((_, i) => i !== section) };
  if (!f.holes?.length) return next;
  return {
    ...next,
    holes: f.holes.map((h) => (h.mode === 'custom' && h.sections
      ? { ...h, sections: h.sections.filter((_, i) => i !== section) }
      : h)),
  };
}

/** A section made as wide or as high as said, about its middle, or its lowest point for the height. Roundings keep their radius. */
export function resized(f: Shape, section: number, of: 'width' | 'height', to: number, reach: Reach): Shape {
  const x = of === 'width' ? 0 : 1;
  const o = outlineOfSection(f, section);
  const goal = Math.max(LEAST_FT, to);
  // Lying flat a section has no lowest point: up is fore and aft there.
  const fixed = (s: SectionSize): number => (x === 0 ? s.center : f.axis === 'z' ? s.middle : s.low);
  const scaled = (p: Outline, by: number, about: number): Outline => ({
    ...p,
    corners: p.corners.map((c) => ({ ...c, at: x === 0 ? [about + (c.at[0] - about) * by, c.at[1]] : [c.at[0], about + (c.at[1] - about) * by] })),
  });
  const own = sizeOfOutline(o), was = own[of];
  if (was < NONE_FT) return f;
  // A round corner in a slanted side doesn't grow with it: a few rounds find the size asked for.
  let by = goal / was;
  for (let i = 0; i < 8; i++) {
    const now = sizeOfOutline(scaled(o, by, fixed(own)))[of];
    if (Math.abs(now - goal) < 1e-7 || now < NONE_FT) break;
    by *= goal / now;
  }
  return reached(f, section, reach, (s, w) => reshaped(f, s, new Set(), (p) => scaled(p, 1 + (by - 1) * w, fixed(sizeOfOutline(p)))));
}
/** The highest or the lowest line of a section pulled up or down by `by`, the other one staying where it is. */
export function pulledEdge(f: Shape, section: number, edge: 'high' | 'low', by: number, reach: Reach): Shape {
  const out = edge === 'high' ? by : -by;
  return reached(f, section, reach, (s, w) => reshaped(f, s, new Set(), (o) => {
    const { low, height } = sizeOfOutline(o);
    if (height < NONE_FT) return o;
    const about = edge === 'high' ? low : low + height;
    const more = Math.max(LEAST_FT, height + out * w) / height;
    return { ...o, corners: o.corners.map((c) => ({ ...c, at: [c.at[0], about + (c.at[1] - about) * more] })) };
  }));
}
/** A section moved whole in its own plane, across and up: a wing's sweep, a nose's droop. One of a form with both halves alike goes up and down alone. */
export function shifted(f: Shape, section: number, by: api.Vec2, reach: Reach): Shape {
  const [a, u] = ACROSS_UP[f.axis];
  return reached(f, section, reach, (s, w) => ({
    ...s,
    places: s.places.map((p): api.Vec3 => {
      const q: [number, number, number] = [p[0], p[1], p[2]];
      if (!f.half) q[a] += by[0] * w;
      q[u] += by[1] * w;
      return q;
    }),
  }));
}

// ------------------------------------------------------------------ both halves alike, or each by itself

/** Under the image of a half's corner, before its id. A form whose halves differ has the corners of the other half by the same ids, so that paint and lines find their sides. */
const IMAGE = '-';
/** Two outlines nearer to each other than this are the same. */
const ALIKE_FT = 0.001 * M;

/** `n` ids that no corner of the form has, on either half. */
function newCorners(f: Shape, n: number): readonly string[] {
  const most = f.corners.reduce((m, id) => Math.max(m, Number(/^-?c(\d+)$/.exec(id)?.[1] ?? 0)), 0);
  return Array.from({ length: n }, (_, i) => `c${most + 1 + i}`);
}
/** What lies between corners put on its line again in every section. */
const allSettled = (f: Shape): Shape => ({ ...f, sections: f.sections.map((s) => reshaped(f, s, new Set(), (o) => o)) });

/** The same form with the other half's corners as corners of their own. A corner on the middle in every section has no twin. */
export function apart(f: Shape): Shape {
  if (!f.half) return f;
  const [a] = ACROSS_UP[f.axis];
  const twins = f.corners.map((_, i) => i).filter((i) => f.sections.some((s) => s.places[i]![a]! > NONE_FT)).reverse();
  const at = (p: api.Vec3, side: 1 | -1): api.Vec3 => {
    const q: [number, number, number] = [p[0], p[1], p[2]];
    q[a] = side * Math.max(0, p[a]!) + 0;
    return q;
  };
  return allSettled({
    ...f, half: false, corners: [...f.corners, ...twins.map((i) => IMAGE + f.corners[i]!)],
    sections: f.sections.map((s) => ({ ...s, places: [...s.places.map((p) => at(p, 1)), ...twins.map((i) => at(s.places[i]!, -1))], radii: [...s.radii, ...twins.map((i) => s.radii[i]!)] })),
  });
}

/** The half that counts for both, as the ship has it; for a form that is turned the one that is drawn at the right. */
export type KeptHalf = 'starboard' | 'forward' | 'right';
export const keptHalf = (f: Shape): KeptHalf => (!shipLine(f, ACROSS_UP[f.axis][0]) ? 'right' : f.axis === 'x' ? 'forward' : 'starboard');

/**
 * The form with one half for both: starboard, or forward for one across the ship's width. `changed`: they weren't alike, so the other half is another now.
 * The middle is the frame's own where a section reaches over it, else the first section's, and a section that lies beside it comes to it. Null where that half has
 * too few corners to make a form of.
 */
export function alike(f: Shape): { readonly shape: Shape; readonly changed: boolean } | null {
  if (f.half) return { shape: f, changed: false };
  const [a, u] = ACROSS_UP[f.axis], k = ALONG[f.axis], n = f.corners.length;
  const sizes = f.sections.map((_, i) => sizeOf(f, i));
  const over = (s: SectionSize, x: number): boolean => s.center - s.width / 2 < x - SAME_FT && s.center + s.width / 2 > x + SAME_FT;
  const middle = sizes.some((s) => over(s, 0)) ? 0 : sizes[0]!.center;
  // The half may lie at the frame's other side: its mirror image is as good, as the two are alike from now on.
  const side = shipLine(f, a)?.way ?? 1;
  const seen = f.sections.map((s, i) => {
    const m = over(sizes[i]!, middle) ? middle : sizes[i]!.center;
    return s.places.map((p): api.Vec2 => [side * (p[a]! - m), p[u]!]);
  });
  const mean = (i: number): number => seen.reduce((t, l) => t + l[i]![0], 0) / seen.length;
  const mine = f.corners.map((_, i) => mean(i) > NONE_FT || seen.every((l) => Math.abs(l[i]![0]) <= NONE_FT));
  // The longest row of them that follow one another.
  let run: number[] = [];
  for (let i = 0; i < n; i++) {
    if (!mine[i] || mine[(i + n - 1) % n]) continue;
    const l = [i];
    while (l.length < n && mine[(i + l.length) % n]) l.push((i + l.length) % n);
    if (l.length > run.length) run = l;
  }
  if (!run.length) return null;

  /** Where the outline goes over the middle beside an end of that row, in each section; null where it is level there, as a half closes by itself. */
  const crossing = (own: number, next: number): readonly api.Vec2[] | null => {
    const at = seen.map((l): api.Vec2 => {
      const [p, q] = [l[own]!, l[next]!];
      return [0, p[0] > NONE_FT && q[0] < 0 ? mix(p[1], q[1], p[0] / (p[0] - q[0])) : p[1]];
    });
    return at.some((v, i) => Math.abs(v[1] - seen[i]![own]![1]) > SAME_FT) ? at : null;
  };
  const [first, last] = [run[0]!, run.at(-1)!];
  const ends = [crossing(first, (first + n - 1) % n), crossing(last, (last + 1) % n)];
  // An id says where a place was. The kept half's own are right where it lies at the frame's right side, and its twins' names at the other.
  const fresh = newCorners(f, run.length + 2);
  const used = new Set<string>();
  const id = (i: number, j: number): string => {
    const was = f.corners[i]!;
    const twin = was.startsWith(IMAGE);
    const right = (side > 0) === !twin || (!twin && seen.every((l) => Math.abs(l[i]![0]) <= NONE_FT));
    const name = right ? (twin ? was.slice(IMAGE.length) : was) : fresh[j]!;
    const now = used.has(name) ? fresh[j]! : name;
    used.add(now);
    return now;
  };
  interface Kept { readonly id: string; readonly from: number; readonly at: (section: number) => api.Vec2; readonly radius: (section: number) => number }
  const crossed = (at: readonly api.Vec2[], from: number, name: string): Kept => ({ id: name, from, at: (i) => at[i]!, radius: () => 0 });
  const kept: Kept[] = [
    ...(ends[0] ? [crossed(ends[0], first, fresh[run.length]!)] : []),
    ...run.map((i, j): Kept => ({ id: id(i, j), from: i, at: (q) => [Math.max(0, seen[q]![i]![0]), seen[q]![i]![1]], radius: (q) => f.sections[q]!.radii[i]! })),
    ...(ends[1] ? [crossed(ends[1], last, fresh[run.length + 1]!)] : []),
  ];
  // From the bottom up.
  const high = (x: Kept): number => seen.reduce((t, _, i) => t + x.at(i)[1], 0);
  if (high(kept[0]!) > high(kept.at(-1)!)) kept.reverse();
  if (kept.length < 2) return null;
  const { frame } = f;
  const shape = allSettled({
    ...f, half: true, corners: kept.map((x) => x.id),
    frame: middle === 0 ? frame : (frame.map((v, i) => (i < 12 && i % 4 === 3 ? v + frame[i - 3 + a]! * middle : v)) as unknown as api.Mat4),
    sections: f.sections.map((s, i) => ({
      ...s,
      places: kept.map((x): api.Vec3 => {
        const q: [number, number, number] = [0, 0, 0];
        [q[a], q[u], q[k]] = [...x.at(i), s.places[x.from]![k]!];
        return q;
      }),
      radii: kept.map((x) => x.radius(i)),
    })),
  });
  // One that comes to a point or an edge has so few in both.
  if (shape.sections.some((_, i) => cornerCount(shape, i) < Math.min(3, cornerCount(f, i)))) return null;
  const line = (g: Shape, i: number, by: number): readonly api.Vec2[] => loopOf(outlineOfSection(g, i)).map(({ at }) => [at[0] + by, at[1]]);
  return { shape, changed: f.sections.some((_, i) => offLine(line(f, i, 0), line(shape, i, middle)) > ALIKE_FT || offLine(line(shape, i, middle), line(f, i, 0)) > ALIKE_FT) };
}
/** How far the places of one closed line lie from another, the farthest of them. */
function offLine(places: readonly api.Vec2[], line: readonly api.Vec2[]): number {
  return Math.max(...places.map((p) => Math.min(...line.map((a, i) => {
    const b = line[(i + 1) % line.length]!;
    const [dx, dy] = [b[0] - a[0], b[1] - a[1]], l2 = dx * dx + dy * dy;
    const t = l2 === 0 ? 0 : clamp(((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2, 0, 1);
    return Math.hypot(a[0] + dx * t - p[0], a[1] + dy * t - p[1]);
  }))));
}

// ------------------------------------------------------------------ a new one

export type FormStart = 'block' | 'ellipse' | 'roundedBox';
/** What the round starts can be told before anything is drawn. */
export interface StartOptions {
  /** Points round a section: an ellipse's corners, or a rounded box's. */
  readonly points: number;
  /** A rounded box's radius as a share of its shorter side, 0 to 0.5. */
  readonly corner: number;
}
/** The fewest and the most points round. */
export const POINTS = { least: 8, most: 64 } as const;
/** A rounded box of four round corners, whose radius stays open to change. With another count its points are corners of their own. */
export const ROUND_BOX_POINTS = 4 * ROUND_POINTS;
export const startOptions = (start: FormStart): StartOptions => ({ points: start === 'roundedBox' ? ROUND_BOX_POINTS : 16, corner: 0.25 });

const LONG_FT = 12 * M;
const BOX: api.Vec2 = [4 * M, 3 * M];
const ELLIPSE: api.Vec2 = [3 * M, 3 * M];

/** The starboard half of an ellipse of `n` points standing on 0, from the bottom up: one of them is its top. */
function halfEllipse([w, h]: api.Vec2, n: number): readonly api.Vec2[] {
  return Array.from({ length: Math.floor(n / 2) + 1 }, (_, j): api.Vec2 => {
    const turn = (2 * Math.PI * j) / n;
    return [j === 0 || 2 * j === n ? 0 : (w / 2) * Math.sin(turn), (h / 2) * (1 + Math.cos(turn))];
  }).reverse();
}
/** The starboard half of a box of `n` points with rounded corners. What four corners alike leave over stands in the middle of its sides. */
function halfBox([w, h]: api.Vec2, r: number, n: number): readonly api.Vec2[] {
  const each = Math.floor(n / 4), over = n - 4 * each;
  const arc = (v: number, from: number): readonly api.Vec2[] => Array.from({ length: each }, (_, j): api.Vec2 => {
    const turn = from + ((Math.PI / 2) * j) / (each - 1);
    return [w / 2 - r + r * Math.cos(turn), v + r * Math.sin(turn)];
  });
  return [...(over ? [[0, 0] as const] : []), ...arc(r, -Math.PI / 2), ...(over === 3 ? [[w / 2, h / 2] as const] : []), ...arc(h - r, 0), ...(over === 2 ? [[0, h] as const] : [])];
}

/** What a new form starts as: two sections 12 m apart round `at`, one after the other along `axis` of the ship, standing on its height. One along the ship has both halves alike. */
export function newShape(start: FormStart, axis: Axis, at: api.Vec3, o: StartOptions = startOptions(start)): Shape {
  const [a, u] = ACROSS_UP[axis], k = ALONG[axis];
  const r = o.corner * Math.min(...BOX);
  const round = start === 'roundedBox' && o.points === ROUND_BOX_POINTS && r > 0;
  const box: readonly api.Vec2[] = [[BOX[0] / 2, 0], [BOX[0] / 2, BOX[1]]];
  const half = start === 'ellipse' ? halfEllipse(ELLIPSE, o.points) : start === 'block' || round ? box : halfBox(BOX, r, o.points);
  // Lying flat it has the place in its middle.
  const down = axis === 'z' ? (start === 'ellipse' ? ELLIPSE : BOX)[1] / 2 : 0;
  const section = (id: string, along: number): Section => ({
    id, at: along,
    places: half.map((p): api.Vec3 => {
      const q: [number, number, number] = [0, 0, 0];
      [q[a], q[u], q[k]] = [p[0], p[1] - down, along];
      return q;
    }),
    radii: half.map(() => (round ? r : 0)),
  });
  const form: Shape = {
    axis, frame: [1, 0, 0, at[0], 0, 1, 0, at[1], 0, 0, 1, at[2], 0, 0, 0, 1], corners: half.map((_, i) => `c${i + 1}`), half: true,
    sections: [section('s1', -LONG_FT / 2), section('s2', LONG_FT / 2)], smooth: false, ends: 'both',
  };
  return axis === 'y' ? form : apart(form);
}

// ------------------------------------------------------------------ in the ship

/** A place of the form's own frame in the ship. */
export function inShip({ frame: m }: Pick<Shape, 'frame'>, [x, y, z]: api.Vec3): api.Vec3 {
  return [m[0]! * x + m[1]! * y + m[2]! * z + m[3]!, m[4]! * x + m[5]! * y + m[6]! * z + m[7]!, m[8]! * x + m[9]! * y + m[10]! * z + m[11]!];
}
/** What undoes a frame. */
export function undone(m: api.Mat4): api.Mat4 {
  const [a, b, c, x, d, e, f, y, g, h, i, z] = m as unknown as readonly number[] as [number, number, number, number, number, number, number, number, number, number, number, number];
  const by = 1 / (a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g));
  const r = [[e * i - f * h, c * h - b * i, b * f - c * e], [f * g - d * i, a * i - c * g, c * d - a * f], [d * h - e * g, b * g - a * h, a * e - b * d]].map((row) => row.map((v) => v * by));
  return [...r.flatMap((row) => [...row, -(row[0]! * x + row[1]! * y + row[2]! * z)]), 0, 0, 0, 1] as unknown as api.Mat4;
}
/** The form with every length in its own frame a length in the ship: a resize of its part may stand in the frame. */
export function trueSize(f: Shape): Shape {
  const long = [0, 1, 2].map((k) => Math.hypot(f.frame[k]!, f.frame[4 + k]!, f.frame[8 + k]!)) as [number, number, number];
  if (long.every((l) => Math.abs(l - 1) < 1e-9) || long.some((l) => l < NONE_FT)) return f;
  const [a, u] = ACROSS_UP[f.axis];
  const rScale = Math.sqrt(long[a] * long[u]);
  const scaleSec = (s: Section): Section => ({
    ...s,
    at: s.at * long[ALONG[f.axis]],
    places: s.places.map((p): api.Vec3 => [p[0] * long[0], p[1] * long[1], p[2] * long[2]]),
    radii: s.radii.map((r) => r * rScale),
  });
  const holes = f.holes?.map((h): api.FormHole => ({
    ...h,
    thickness: h.thickness * rScale,
    ...(h.sections ? { sections: h.sections.map(scaleSec) } : {}),
  }));
  return {
    ...f,
    frame: f.frame.map((v, i) => (i < 12 && i % 4 < 3 ? v / long[i % 4 as 0 | 1 | 2] : v)) as unknown as api.Mat4,
    sections: f.sections.map(scaleSec),
    ...(holes ? { holes } : {}),
  };
}
/** Which way axis `k` of the form's frame runs on the ship's own, and where it has its 0 there; null for a form that is turned. */
export function shipLine({ frame: m }: Pick<Shape, 'frame'>, k: 0 | 1 | 2): { readonly from: number; readonly way: 1 | -1 } | null {
  const c = m[5 * k]!;
  return Math.abs(c) > 0.9999 ? { from: m[4 * k + 3]!, way: c > 0 ? 1 : -1 } : null;
}
/** A number along axis `k` as the ship has it, for what the user reads; the form's own for one that is turned. */
export const toShip = (f: Pick<Shape, 'frame'>, k: 0 | 1 | 2, v: number): number => {
  const l = shipLine(f, k);
  return l ? l.from + l.way * v : v;
};
export const fromShip = (f: Pick<Shape, 'frame'>, k: 0 | 1 | 2, v: number): number => {
  const l = shipLine(f, k);
  return l ? (v - l.from) * l.way : v;
};

// ------------------------------------------------------------------ multi-hole helpers

const HOLE_OFF_CENTER_FT = 0.01;
const MIN_BACK_WALL_FT = 0.25;

/** Next unique hole id within `f`, e.g. 'hole-1', 'hole-2'. */
export function nextHoleId(f: Shape): string {
  const max = (f.holes ?? []).reduce((m, h) => Math.max(m, Number(/^hole-(\d+)$/.exec(h.id)?.[1] ?? 0)), 0);
  return `hole-${max + 1}`;
}

/** Twice the signed area of a closed 2D polygon (positive = CCW). */
export function polygonSignedArea(poly: readonly api.Vec2[]): number {
  let sum = 0;
  for (let i = 0; i < poly.length; i++) {
    const a = poly[i]!;
    const b = poly[(i + 1) % poly.length]!;
    sum += a[0] * b[1] - b[0] * a[1];
  }
  return sum / 2;
}

/**
 * 2D inward mitered polygon offset by distance `d` (with miter clamp at 4*d).
 * Works for either CCW or CW input winding and preserves vertex order.
 */
export function insetPolygon(poly: readonly api.Vec2[], d: number): api.Vec2[] {
  const n = poly.length;
  if (n < 3 || !(d > 0)) return poly.map((p): api.Vec2 => [p[0], p[1]]);
  const ccw = polygonSignedArea(poly) >= 0;
  const edgeNormal = (a: api.Vec2, b: api.Vec2): api.Vec2 => {
    const dx = b[0] - a[0];
    const dy = b[1] - a[1];
    const len = Math.hypot(dx, dy);
    if (len < NONE_FT) return [0, 0];
    // For CCW, inward normal is (-dy, dx)/len; for CW, (dy, -dx)/len.
    return ccw ? [-dy / len, dx / len] : [dy / len, -dx / len];
  };
  const out: api.Vec2[] = [];
  const miterLimit = 4 * d;
  for (let i = 0; i < n; i++) {
    const prev = poly[(i + n - 1) % n]!;
    const curr = poly[i]!;
    const next = poly[(i + 1) % n]!;
    const n1 = edgeNormal(prev, curr);
    const n2 = edgeNormal(curr, next);
    const p1: api.Vec2 = [curr[0] + n1[0] * d, curr[1] + n1[1] * d];
    const p2: api.Vec2 = [curr[0] + n2[0] * d, curr[1] + n2[1] * d];
    const d1: api.Vec2 = [curr[0] - prev[0], curr[1] - prev[1]];
    const d2: api.Vec2 = [next[0] - curr[0], next[1] - curr[1]];
    const denom = d1[0] * d2[1] - d1[1] * d2[0];
    if (Math.abs(denom) < 1e-10) {
      out.push([(p1[0] + p2[0]) / 2, (p1[1] + p2[1]) / 2]);
      continue;
    }
    const t = ((p2[0] - p1[0]) * d2[1] - (p2[1] - p1[1]) * d2[0]) / denom;
    let ix = p1[0] + d1[0] * t;
    let iy = p1[1] + d1[1] * t;
    const dx = ix - curr[0];
    const dy = iy - curr[1];
    const dist = Math.hypot(dx, dy);
    if (dist > miterLimit) {
      const s = miterLimit / dist;
      ix = curr[0] + dx * s;
      iy = curr[1] + dy * s;
    }
    out.push([ix, iy]);
  }
  return out;
}

/** Inward-offset 2D ring for a Follow-mode hole at `section`. */
export function followHoleRing(f: Shape, section: number, thickness: number): api.Vec2[] {
  const outer = loopOf(outlineOfSection(f, section)).map((q) => q.at);
  return insetPolygon(outer, thickness);
}

/** Default wall thickness when adding the first Follow hole: min(0.5 ft, 0.25 * narrowest outer span). */
export function defaultHoleThickness(f: Shape): number {
  let narrowest = Infinity;
  for (let i = 0; i < f.sections.length; i++) {
    const s = sizeOf(f, i);
    narrowest = Math.min(narrowest, s.width, s.height);
  }
  if (!Number.isFinite(narrowest) || narrowest <= 0) return 0.25;
  return Math.max(0.05, Math.min(0.5, 0.25 * narrowest));
}

/** Axial back-wall inset for a recessed pocket when `Ends` is `start` or `end`. */
export function backWallInset(f: Shape, hole: api.FormHole): number {
  const n = f.sections.length;
  if (n < 2) return Math.max(hole.thickness, MIN_BACK_WALL_FT);
  const span = f.ends === 'start'
    ? Math.abs(f.sections[1]!.at - f.sections[0]!.at)
    : Math.abs(f.sections[n - 1]!.at - f.sections[n - 2]!.at);
  return Math.min(Math.max(hole.thickness, MIN_BACK_WALL_FT), 0.4 * span);
}

/**
 * Option B symmetry check: true when `half === true` and all corners lie strictly on one side of `u = 0`
 * (>= 0.01 ft away), meaning the closed loop mirrors into a twin-bore pair rather than a single centerline loop.
 */
export function isOffCenterHole(o: Outline): boolean {
  if (!o.half || o.corners.length < 3) return false;
  return o.corners.every((c) => c.at[0] >= HOLE_OFF_CENTER_FT) || o.corners.every((c) => c.at[0] <= -HOLE_OFF_CENTER_FT);
}

/** Wrap a Custom hole into a temporary FormShape so existing outline/corner helpers work directly. */
export function holeAsShape(f: Shape, hole: api.FormHole): Shape | null {
  if (hole.mode !== 'custom' || !hole.corners?.length || !hole.sections?.length) return null;
  const o0 = (() => {
    const [a, u] = ACROSS_UP[f.axis];
    const s0 = hole.sections[0]!;
    return {
      corners: hole.corners.map((id, i) => ({ id, at: [s0.places[i]![a]!, s0.places[i]![u]!] as api.Vec2, radius: s0.radii[i]! })),
      closed: true,
      half: Boolean(hole.half),
    };
  })();
  // Off-center twin-bore holes edit as a free closed loop on one side (never clamped to u = 0).
  const editHalf = Boolean(hole.half) && !isOffCenterHole(o0);
  return {
    axis: f.axis,
    frame: f.frame,
    corners: hole.corners,
    half: editHalf,
    sections: hole.sections,
    smooth: f.smooth,
    ends: 'none',
  };
}

/** Write an edited hole FormShape back into `f.holes`. */
export function withHoleShape(f: Shape, holeId: string, hs: Shape): Shape {
  if (!f.holes?.length) return f;
  return {
    ...f,
    holes: f.holes.map((h) => (h.id === holeId
      ? { ...h, corners: hs.corners, sections: hs.sections }
      : h)),
  };
}

/**
 * 2D contour loop(s) of a hole at `section` in section `(across, up)` space.
 * Returns 1 loop normally, or 2 mirrored loops for an off-center `half: true` twin-bore hole.
 */
export function holeLoopsOf(f: Shape, hole: api.FormHole, section: number): readonly (readonly api.Vec2[])[] {
  if (hole.mode === 'follow') {
    const ring = followHoleRing(f, section, hole.thickness);
    return ring.length >= 3 ? [ring] : [];
  }
  const s = hole.sections?.[section];
  if (!hole.corners?.length || !s) return [];
  const [a, u] = ACROSS_UP[f.axis];
  const o: Outline = {
    corners: hole.corners.map((id, i) => ({ id, at: [s.places[i]![a]!, s.places[i]![u]!] as api.Vec2, radius: s.radii[i]! })),
    closed: true,
    half: Boolean(hole.half),
  };
  if (isOffCenterHole(o)) {
    const primary = loopOf({ ...o, half: false }).map((q) => q.at);
    const twin = primary.map((p): api.Vec2 => [-p[0], p[1]]);
    return [primary, twin];
  }
  return [loopOf(o).map((q) => q.at)];
}

/** World-space 3D polyline(s) for a hole at `section`, for FormView overlays. */
export function holeRingWorld(f: Shape, hole: api.FormHole, section: number): readonly (readonly api.Vec3[])[] {
  const sec = f.sections[section];
  if (!sec) return [];
  const [a, u] = ACROSS_UP[f.axis];
  const k = ALONG[f.axis];
  return holeLoopsOf(f, hole, section).map((loop) => loop.map(([across, up]): api.Vec3 => {
    const q: [number, number, number] = [0, 0, 0];
    q[a] = across;
    q[u] = up;
    q[k] = sec.at;
    return inShip(f, q);
  }));
}

/** Resample a closed 2D polygon to `count` evenly spaced points starting near bottom-most (-PI/2). */
function resampleClosed(poly: readonly api.Vec2[], count: number): api.Vec2[] {
  if (poly.length === 0 || count < 3) return [];
  if (poly.length === count) return poly.map((p): api.Vec2 => [p[0], p[1]]);
  const segLen: number[] = [];
  let total = 0;
  for (let i = 0; i < poly.length; i++) {
    const a = poly[i]!;
    const b = poly[(i + 1) % poly.length]!;
    const l = Math.hypot(b[0] - a[0], b[1] - a[1]);
    segLen.push(l);
    total += l;
  }
  if (total < NONE_FT) return poly.slice(0, count);
  // Start at the lowest vertex so loops stay consistently oriented across sections.
  let startIdx = 0;
  for (let i = 1; i < poly.length; i++) {
    if (poly[i]![1] < poly[startIdx]![1] - 1e-9 || (Math.abs(poly[i]![1] - poly[startIdx]![1]) <= 1e-9 && poly[i]![0] < poly[startIdx]![0])) {
      startIdx = i;
    }
  }
  const ordered = [...poly.slice(startIdx), ...poly.slice(0, startIdx)];
  const orderedLen = [...segLen.slice(startIdx), ...segLen.slice(0, startIdx)];
  const out: api.Vec2[] = [];
  for (let j = 0; j < count; j++) {
    let target = (total * j) / count;
    let idx = 0;
    while (idx + 1 < ordered.length && target > orderedLen[idx]!) {
      target -= orderedLen[idx]!;
      idx++;
    }
    const a = ordered[idx]!;
    const b = ordered[(idx + 1) % ordered.length]!;
    const l = orderedLen[idx]!;
    const t = l < NONE_FT ? 0 : target / l;
    out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
  }
  return out;
}

/**
 * Materialize a Follow hole into a Custom hole with 1-to-1 lockstep sections matching outer `at` stations.
 */
export function materializeHole(f: Shape, hole: api.FormHole): api.FormHole {
  if (hole.mode === 'custom' && hole.corners?.length && hole.sections?.length === f.sections.length) return hole;
  const [a, u] = ACROSS_UP[f.axis];
  const k = ALONG[f.axis];
  const rawLoops = f.sections.map((_, i) => followHoleRing(f, i, hole.thickness));
  const counts = rawLoops.map((l) => l.length);
  const allSame = counts.length > 0 && counts.every((c) => c === counts[0]);
  const n = allSame && counts[0]! >= 3 && counts[0]! <= 24 ? counts[0]! : Math.max(4, Math.min(16, counts[0] ?? 8));
  const corners = Array.from({ length: n }, (_, i) => `c${i + 1}`);
  const sections: Section[] = f.sections.map((sec, i) => {
    const pts = resampleClosed(rawLoops[i]!, n);
    const places: api.Vec3[] = pts.map(([across, up]) => {
      const q: [number, number, number] = [0, 0, 0];
      q[a] = across;
      q[u] = up;
      q[k] = sec.at;
      return q;
    });
    return { id: sec.id, at: sec.at, places, radii: pts.map(() => 0) };
  });
  return { id: hole.id, mode: 'custom', thickness: hole.thickness, corners, half: false, sections };
}

/** Create a starter Custom hole positioned inside available space, lockstep with outer sections. */
export function starterCustomHole(f: Shape): api.FormHole {
  const [a, u] = ACROSS_UP[f.axis];
  const k = ALONG[f.axis];
  const s0 = sizeOf(f, 0);
  let minW = s0.width;
  let minH = s0.height;
  for (let i = 1; i < f.sections.length; i++) {
    const si = sizeOf(f, i);
    minW = Math.min(minW, si.width);
    minH = Math.min(minH, si.height);
  }
  const r = Math.max(0.1, Math.min(0.8, 0.18 * Math.min(minW, minH)));
  // Find a horizontal offset that avoids existing holes' centers if possible.
  let cx = s0.center;
  const cy = s0.middle;
  const existing = (f.holes ?? []).filter((h) => h.mode === 'custom');
  if (existing.length > 0) {
    const step = 2.4 * r;
    const candidates = [cx + step, cx - step, cx + 2 * step, cx - 2 * step];
    for (const c of candidates) {
      if (Math.abs(c - s0.center) + r < minW / 2 - 0.05) {
        cx = c;
        break;
      }
    }
  }
  const n = 8;
  const corners = Array.from({ length: n }, (_, i) => `c${i + 1}`);
  const sections: Section[] = f.sections.map((sec) => {
    const places: api.Vec3[] = Array.from({ length: n }, (_, j) => {
      const ang = (2 * Math.PI * j) / n - Math.PI / 2;
      const q: [number, number, number] = [0, 0, 0];
      q[a] = cx + r * Math.cos(ang);
      q[u] = cy + r * Math.sin(ang);
      q[k] = sec.at;
      return q;
    });
    return { id: sec.id, at: sec.at, places, radii: Array.from({ length: n }, () => 0) };
  });
  return {
    id: nextHoleId(f),
    mode: 'custom',
    thickness: Math.min(0.5, Math.max(0.1, 0.15 * Math.min(minW, minH))),
    corners,
    half: false,
    sections,
  };
}
