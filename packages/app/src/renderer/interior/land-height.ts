// SPDX-License-Identifier: MIT
// How high a drawing starts: inside what one points at. The first of these that holds: the floor of the room there; the picked room's floor, when it lies in the hull part
// there, or when none is there; halfway through a room that floats, or a hull part, along the pointer's line, and level with a floor near by; the ship's zero height. A typed
// height comes before them all, and so does a floor that shows (place-tool.ts landOn). No DOM and no scene: land-aim.ts looks up what the line passes.
import type * as api from '@drydock-soh/core/api';
import type { RoomId } from '../../shared/interior-protocol';

/** `given`: the surface was there before, as the floor that shows is, or the one the corner before lies on. */
export type HeightFrom = 'given' | 'typed' | 'room' | 'picked' | 'floating' | 'hull' | 'zero';
/** One thing along the pointer's line. */
export interface Met {
  readonly of: { readonly room: RoomId } | { readonly part: number };
  /** Where the line goes in and first comes out again; null where it doesn't come out. */
  readonly enter: api.Vec3;
  readonly leave: api.Vec3 | null;
  /** A room's floor; null for none that lies level. */
  readonly floorZ: number | null;
  readonly floats: boolean;
  /** The hull parts a room was made of. */
  readonly madeOf?: readonly number[];
}
export interface Height {
  /** Where the drawing starts, on `z`; null: wherever the pointer meets that height. */
  readonly at: api.Vec3 | null;
  readonly z: number;
  readonly from: HeightFrom;
  /** The thing it goes by; null for none. */
  readonly of: Met['of'] | null;
  /** Something else lies along the line, which the key for the part behind goes on to. */
  readonly more: boolean;
}

/** The hull parts a thing is. */
export const hullOf = (m: Met): readonly number[] => ('part' in m.of ? [m.of.part] : (m.madeOf ?? []));

/** Beside a height that is asked for, the line's own end counts as at it: floors this near are one (state.ts SAME_FLOOR_FT). */
const NEAR_FT = 0.25;

/** The place at height `z` in `m`: where the pointer's line has that height, else, and for what stands round the pointer, over or under the middle of the line's way through. */
function placeAt(m: Met, z: number, round: boolean): api.Vec3 | null {
  const { enter, leave } = m;
  if (!leave) return null;
  const rise = leave[2] - enter[2];
  const s = (z - enter[2]) / rise;
  const near = NEAR_FT / Math.abs(rise);
  const t = !round && s > -near && s < 1 + near ? Math.min(1, Math.max(0, s)) : 0.5;
  return [enter[0] + (leave[0] - enter[0]) * t, enter[1] + (leave[1] - enter[1]) * t, z];
}

export function heightFor(q: {
  /** What the line passes, the thing that is pointed at first and then those behind it (pointedFirst). */
  readonly met: readonly Met[];
  /** Presses of the key for the part behind; past the last it begins again. */
  readonly behind: number;
  /** The picked room, with those of the hull parts met that its floor lies in. */
  readonly picked: { readonly floorZ: number; readonly inParts: ReadonlySet<number> } | null;
  /** Floors beside what is met, to be level with, and how near one has to be. */
  readonly floors: readonly number[];
  readonly reachFt: number;
  /** What is drawn has its middle so far over its floor: half a room's height, 0 for a platform. */
  readonly middleFt: number;
  readonly typed: number | null;
  /** What is drawn stands round the pointer, as a room of a size does, and doesn't begin there with a corner. */
  readonly round?: boolean;
}): Height {
  const m = q.met.length ? q.met[q.behind % q.met.length]! : null;
  const round = q.round ?? false;
  const height = (z: number, from: HeightFrom, at: api.Vec3 | null): Height => ({ at, z, from, of: m?.of ?? null, more: q.met.length > 1 });

  if (q.typed !== null) return height(q.typed, 'typed', m && placeAt(m, q.typed, round));
  if (m && m.floorZ !== null && !m.floats) return height(m.floorZ, 'room', placeAt(m, m.floorZ, false));
  if (q.picked && (!m || hullOf(m).some((p) => q.picked!.inParts.has(p)))) return height(q.picked.floorZ, 'picked', m && placeAt(m, q.picked.floorZ, false));
  if (m?.leave) {
    const middle = (m.enter[2] + m.leave[2]) / 2 - q.middleFt;
    const level = q.floors.reduce<number | null>((best, f) => (Math.abs(f - middle) <= Math.abs((best ?? Infinity) - middle) ? f : best), null);
    const z = level !== null && Math.abs(level - middle) <= q.reachFt ? level : middle;
    return height(z, 'room' in m.of ? 'floating' : 'hull', placeAt(m, z, round));
  }
  return height(0, 'zero', null);
}

// ------------------------------------------------------------------ what the line passes

/** Where the line goes through a surface, in feet from the eye: into the thing, or out of it. */
export interface Crossing {
  readonly at: number;
  readonly into: boolean;
}
export type Span = readonly [from: number, to: number];

/**
 * The stretches of the line that lie in a thing, from what it crosses, nearest first. `within`: the eye may be in it, and then the line begins there. A sheet that nothing
 * closes behind has none. Shells of one part that run into each other count as one.
 */
export function spansOf(crossings: readonly Crossing[], within: boolean): Span[] {
  let depth = 0;
  if (within) {
    let [now, least] = [0, 0];
    for (const c of crossings) least = Math.min(least, (now += c.into ? 1 : -1));
    depth = -least;
  }
  const out: Span[] = [];
  let from = 0;
  let last: number | null = null;
  for (const c of crossings) {
    if (c.into) {
      if (depth++ === 0) [from, last] = [c.at, null];
    } else if (depth > 0) {
      last = c.at;
      if (--depth === 0) out.push([from, c.at]);
    }
  }
  // An edge between two faces may count twice on the way in: the last way out ends it then.
  if (depth > 0 && last !== null) out.push([from, last]);
  return out;
}

/** Stretches as one where they meet, or nearly: a room's walked space is cut into parts that overlap a little. */
export function joined(spans: readonly Span[], gapFt = 0.2): Span[] {
  const out: Span[] = [];
  for (const s of [...spans].sort((a, b) => a[0] - b[0])) {
    const last = out.at(-1);
    if (last && s[0] <= last[1] + gapFt) out[out.length - 1] = [last[0], Math.max(last[1], s[1])];
    else out.push(s);
  }
  return out;
}

/** A thing with where the line first meets a surface of it, which for one that the eye is in is its way out, and where it leaves it for good. */
export interface Along extends Met {
  readonly from: number;
  readonly to: number;
}
/** Hull parts no farther apart than this are one hull: plates, and forms built of several. */
const ONE_HULL_FT = 2;
/** So little of a room outside another one is rounding, and the overlap of their walked spaces. */
const EDGE_FT = 0.2;

/**
 * The things along the line in the order the key goes through them, the one that is pointed at first: the nearest, but a room in the hull that is met there comes before that hull,
 * and a room in a room, as a platform is, before the one round it. After the last come those before the first.
 */
export function pointedFirst<T extends Along>(things: readonly T[]): T[] {
  const all = [...things].sort((a, b) => a.from - b.from);
  let at = 0;
  let to = all[0]?.to ?? 0;
  for (let i = 1; i < all.length; i++) {
    const [now, next] = [all[at]!, all[i]!];
    const inHull = 'part' in now.of;
    if (next.from > to + (inHull ? ONE_HULL_FT : 0)) break;
    if ('part' in next.of) {
      if (inHull) to = Math.max(to, next.to);
    } else if (inHull || (next.from < to - EDGE_FT && next.to <= to + EDGE_FT)) [at, to] = [i, next.to];
  }
  return [...all.slice(at), ...all.slice(0, at)];
}

/** The lines at height `z` round a form of these triangles, nine numbers each: one short line for every triangle that reaches through it. */
export function sectionAt(corners: ArrayLike<number>, z: number): (readonly [api.Vec3, api.Vec3])[] {
  const out: (readonly [api.Vec3, api.Vec3])[] = [];
  for (let i = 0; i + 8 < corners.length; i += 9) {
    const over = [corners[i + 2]! - z, corners[i + 5]! - z, corners[i + 8]! - z] as const;
    if (over[0] >= 0 === over[1] >= 0 && over[1] >= 0 === over[2] >= 0) continue;
    const ends: api.Vec3[] = [];
    for (let k = 0; k < 3; k++) {
      const [a, b] = [over[k]!, over[(k + 1) % 3]!];
      if (a >= 0 === b >= 0) continue;
      const [p, q, t] = [i + 3 * k, i + 3 * ((k + 1) % 3), a / (a - b)];
      ends.push([corners[p]! + (corners[q]! - corners[p]!) * t, corners[p + 1]! + (corners[q + 1]! - corners[p + 1]!) * t, z]);
    }
    out.push([ends[0]!, ends[1]!]);
  }
  return out;
}
