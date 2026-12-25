// SPDX-License-Identifier: MIT
// Where the walls of rooms stand open, seen from above: what the view leaves out of a wall, and where a person walks through it. Feet, x to
// starboard and y toward the bow. Nothing here knows the DOM, the host or three.js.
import type * as api from '@drydock-soh/core/api';
import type { LinkView, RoomId } from '../../shared/interior-protocol';
import { col, outlineBox } from '../../shared/joint-math';

/** An opening's outline as it lies in its wall: across from its middle, and up from its place. */
export interface OpeningSize {
  readonly min: api.Vec2;
  readonly max: api.Vec2;
}
export interface Opening {
  readonly rooms: readonly (RoomId | null)[];
  readonly kind: LinkView['kind'];
  /** Its place on the wall of each room it joins. */
  readonly ends: readonly api.Vec2[];
  /** Along the wall, and through it: of length 1. */
  readonly along: api.Vec2;
  readonly through: api.Vec2;
  /** Its two sides, along the wall from its place; its sill and its top in the ship. */
  readonly from: number;
  readonly to: number;
  readonly lo: number;
  readonly hi: number;
}

/** What a door is where the record says nothing of its size. */
const USUAL: OpeningSize = { min: [-1.5, 0], max: [1.5, 7] };
/** How far off a wall's line the place of its door may lie. */
const NEAR_FT = 0.75;
const KINDS: ReadonlySet<LinkView['kind']> = new Set(['door', 'opening', 'window', 'entrance']);

/** The size of a joint as the record has it. */
export function sizesIn(links: api.RoomsEntry['links'] | undefined): (l: LinkView) => OpeningSize | null {
  return (l) => {
    const outline = links?.[l.key]?.outline;
    return outline && outline.length > 1 ? outlineBox(outline) : null;
  };
}

/** The joints that stand in upright walls. One that is only planned, or that has come apart, opens nothing. */
export function openingsOf(links: readonly LinkView[], sizeOf: (l: LinkView) => OpeningSize | null = () => null): Opening[] {
  return links.flatMap((l): Opening[] => {
    const at = l.at[0];
    if (!at || l.gap || l.planned || !KINDS.has(l.kind)) return [];
    const [x, y, z] = [col(at, 0), col(at, 1), col(at, 2)];
    const [along, through] = [flat(x), flat(z)];
    // A hatch lies in a floor.
    if (!along || !through || Math.abs(z[2]) > 0.5) return [];
    const { min, max } = sizeOf(l) ?? USUAL;
    const base = at[11]!;
    return [{ rooms: l.rooms, kind: l.kind, ends: l.at.map((m) => [m[3]!, m[7]!]), along, through, from: min[0], to: max[0], lo: base + min[1] * y[2], hi: base + max[1] * y[2] }];
  });
}
function flat(v: api.Vec3): api.Vec2 | null {
  const l = Math.hypot(v[0], v[1]);
  return l > 0.5 ? [v[0] / l, v[1] / l] : null;
}

/** A stretch of a wall: closed, or open from one height to another. */
export interface WallRun {
  readonly a: api.Vec2;
  readonly b: api.Vec2;
  readonly open: { readonly lo: number; readonly hi: number } | null;
}

/** The wall from `a` to `b`, cut where openings stand in it. */
export function wallRuns(a: api.Vec2, b: api.Vec2, openings: readonly Opening[]): WallRun[] {
  const long = Math.hypot(b[0] - a[0], b[1] - a[1]);
  if (long < 1e-6) return [];
  const u: api.Vec2 = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
  const cuts: { from: number; to: number; lo: number; hi: number }[] = [];
  for (const o of openings) {
    const turn = o.along[0] * u[0] + o.along[1] * u[1];
    if (Math.abs(turn) < 0.95) continue;
    const end = o.ends.find((p) => Math.abs((p[1] - a[1]) * u[0] - (p[0] - a[0]) * u[1]) <= NEAR_FT);
    if (!end) continue;
    const at = (end[0] - a[0]) * u[0] + (end[1] - a[1]) * u[1];
    const [p, q] = turn > 0 ? [at + o.from, at + o.to] : [at - o.to, at - o.from];
    const [from, to] = [Math.max(0, p), Math.min(long, q)];
    if (to - from > 1e-3) cuts.push({ from, to, lo: o.lo, hi: o.hi });
  }
  cuts.sort((x, y) => x.from - y.from);
  const place = (t: number): api.Vec2 => [a[0] + u[0] * t, a[1] + u[1] * t];
  const out: WallRun[] = [];
  let t = 0;
  for (const c of cuts) {
    if (c.from > t + 1e-3) out.push({ a: place(t), b: place(c.from), open: null });
    const from = Math.max(t, c.from);
    if (c.to > from + 1e-3) out.push({ a: place(from), b: place(c.to), open: { lo: c.lo, hi: c.hi } });
    t = Math.max(t, c.to);
  }
  if (long > t + 1e-3) out.push({ a: place(t), b: b, open: null });
  return out;
}
