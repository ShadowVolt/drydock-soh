// SPDX-License-Identifier: MIT
// Where a person can go who stands in a room: up to its walls, and through doors and openings into the next one on the same floor. Furniture and
// shut doors don't stop them, and stairs, ladders and lifts don't carry them: walking by the game's own rules is Preview's. Feet.
import type * as api from '@drydock-soh/core/api';
import type { LinkView, RoomId, RoomPlan, RoomsView } from '../../shared/interior-protocol';
import { FEET_PER_METER } from '../../shared/grid-snap';
import type { WalkBounds } from '../view/walk';
import { insideOf, nearestOn } from '../view/room-surfaces';
import { openingsOf, wallRuns, type Opening, type OpeningSize } from './openings';

/** A room seen from above. */
export interface PlanRoom extends RoomPlan {
  readonly id: RoomId;
  readonly name: string;
}
/** The rooms whose floors can be seen. */
export const planRooms = (view: Pick<RoomsView, 'rooms'> | null): readonly PlanRoom[] => (view?.rooms ?? []).flatMap((r) => (r.plan ? [{ ...r.plan, id: r.id, name: r.name }] : []));

/** How wide a person is: walls stop them 28 cm away. */
export const BODY_FT = 0.56 * FEET_PER_METER;
/** Floors this near in height are one walk. */
const LEVEL_FT = 1;
/** Through a door narrower than a person one still gets, by its middle. */
const LEAST_FT = 0.15;
const HAIR = 1e-6;

/** The room whose floor, near the height `z`, is under a place; null for none. */
export function roomUnder(rooms: readonly PlanRoom[], at: api.Vec2, z: number): PlanRoom | null {
  return rooms.find((r) => Math.abs(r.floorZ - z) <= LEVEL_FT && holds(r, at)) ?? null;
}
/** An outline inside another is a hole in it. */
const holds = (r: PlanRoom, at: api.Vec2): boolean => r.outlines.filter((l) => insideOf(l, at)).length % 2 === 1;

/** What stands at one height. */
interface Level {
  readonly rooms: readonly PlanRoom[];
  readonly walls: readonly (readonly [api.Vec2, api.Vec2])[];
  readonly doors: readonly Opening[];
}

/** Where a person in one of `rooms` can go: walls stop them at half of `bodyFt`, doors and openings let them through. `sizeOf`: how large a joint is, for those that aren't as doors usually are. */
export function roomBounds(rooms: readonly PlanRoom[], links: readonly LinkView[], bodyFt: number, sizeOf?: (l: LinkView) => OpeningSize | null): WalkBounds {
  const half = bodyFt / 2;
  const open = openingsOf(links, sizeOf).filter((o) => (o.kind === 'door' || o.kind === 'opening') && o.rooms.length > 1 && o.rooms.every((r) => rooms.some((x) => x.id === r)));
  const levels = new Map<number, Level>();
  const levelAt = (z: number): Level => {
    const key = Math.round(z * 4);
    let had = levels.get(key);
    if (!had) {
      const here = rooms.filter((r) => Math.abs(r.floorZ - z) <= LEVEL_FT);
      const ids = new Set<RoomId | null>(here.map((r) => r.id));
      const doors = open.filter((o) => o.rooms.every((r) => ids.has(r)));
      const walls = here.flatMap((r) => r.outlines.flatMap((l) => l.flatMap((a, i) => wallRuns(a, l[(i + 1) % l.length]!, doors).flatMap((w) => (w.open ? [] : [[w.a, w.b] as const])))));
      levels.set(key, (had = { rooms: here, walls, doors }));
    }
    return had;
  };

  /** Whether one stands in a door: between the walls it joins, and a step to either side for one too narrow to pass otherwise. */
  const inDoor = (l: Level, p: api.Vec2): 'free' | 'between' | null => {
    for (const o of l.doors) {
      const [a, b] = [o.ends[0]!, o.ends[1] ?? o.ends[0]!];
      const x = (p[0] - a[0]) * o.along[0] + (p[1] - a[1]) * o.along[1] - (o.from + o.to) / 2;
      const z = (p[0] - a[0]) * o.through[0] + (p[1] - a[1]) * o.through[1];
      const far = (b[0] - a[0]) * o.through[0] + (b[1] - a[1]) * o.through[1];
      const [z0, z1] = [Math.min(0, far), Math.max(0, far)];
      const wide = (o.to - o.from) / 2;
      if (Math.abs(x) <= Math.max(LEAST_FT, wide - half) && z >= z0 - half - 0.05 && z <= z1 + half + 0.05) return 'free';
      if (Math.abs(x) <= wide && z >= z0 - HAIR && z <= z1 + HAIR) return 'between';
    }
    return null;
  };
  /** The place on a wall that is nearest, if one is nearer than half a person. */
  const wallAt = (l: Level, p: api.Vec2): { readonly on: api.Vec2; readonly far: number } | null => {
    let best: { on: api.Vec2; far: number } | null = null;
    for (const [a, b] of l.walls) {
      const on = nearestOn(a, b, p);
      const far = Math.hypot(p[0] - on[0], p[1] - on[1]);
      if (far < half - HAIR && (!best || far < best.far)) best = { on, far };
    }
    return best;
  };
  const free = (l: Level, p: api.Vec2): boolean => {
    const door = inDoor(l, p);
    if (door === 'free') return true;
    return (door !== null || l.rooms.some((r) => holds(r, p))) && wallAt(l, p) === null;
  };
  /** Off the walls that `to` is too near, on the side of `from`; null where that leads nowhere. */
  const slide = (l: Level, from: api.Vec2, to: api.Vec2): api.Vec2 | null => {
    let p = to;
    for (let k = 0; k < 6; k++) {
      const w = wallAt(l, p);
      if (!w) break;
      const [dx, dy] = w.far > HAIR ? [p[0] - w.on[0], p[1] - w.on[1]] : [from[0] - w.on[0], from[1] - w.on[1]];
      const long = Math.hypot(dx, dy) || 1;
      p = [w.on[0] + (dx / long) * half, w.on[1] + (dy / long) * half];
    }
    return free(l, p) ? p : null;
  };
  /** The nearest place to `p` where one can stand in the room there; null in a room too small for it. */
  const settle = (l: Level, p: api.Vec2): api.Vec2 | null => {
    const room = l.rooms.find((r) => holds(r, p));
    for (let far = 0.25; far <= 40; far += 0.25) {
      for (let k = 0; k < 24; k++) {
        const q: api.Vec2 = [p[0] + far * Math.cos((k / 24) * 2 * Math.PI), p[1] + far * Math.sin((k / 24) * 2 * Math.PI)];
        if ((!room || holds(room, q)) && free(l, q)) return q;
      }
    }
    return null;
  };

  return {
    step(from, to) {
      const l = levelAt(from[2]);
      let p: api.Vec2 = [from[0], from[1]];
      if (!free(l, p)) {
        const q = settle(l, p);
        if (!q) return from;
        p = q;
      }
      const [dx, dy] = [to[0] - from[0], to[1] - from[1]];
      // Never so far at once that a wall is stepped over.
      const n = Math.max(1, Math.ceil(Math.hypot(dx, dy) / (half * 0.9)));
      for (let i = 0; i < n; i++) {
        const q: api.Vec2 = [p[0] + dx / n, p[1] + dy / n];
        const next = free(l, q) ? q : slide(l, p, q);
        if (!next) break;
        p = next;
      }
      return [p[0], p[1], roomUnder(l.rooms, p, from[2])?.floorZ ?? from[2]];
    },
  };
}

/** The way a room is longer, toward the bow where that says nothing else, else to starboard. */
export function longWay(r: PlanRoom): api.Vec2 {
  let best: api.Vec2 = [0, 1];
  let long = 0;
  for (const l of r.outlines) {
    l.forEach((a, i) => {
      const b = l[(i + 1) % l.length]!;
      const d: api.Vec2 = [b[0] - a[0], b[1] - a[1]];
      const far = Math.hypot(...d);
      if (far > long + 0.01 || (far > long - 0.01 && Math.abs(d[1]) / far > Math.abs(best[1]) + 0.01)) [best, long] = [[d[0] / far, d[1] / far], far];
    });
  }
  return best[1] < -0.01 || (Math.abs(best[1]) <= 0.01 && best[0] < 0) ? [-best[0], -best[1]] : best;
}

/** The smallest rectangle round a room. */
function boundsOf(r: PlanRoom): { x0: number; y0: number; x1: number; y1: number } {
  const all = r.outlines.flat();
  if (!all.length) return { x0: 0, y0: 0, x1: 0, y1: 0 };
  const b = { x0: Infinity, y0: Infinity, x1: -Infinity, y1: -Infinity };
  for (const [x, y] of all) Object.assign(b, { x0: Math.min(b.x0, x), y0: Math.min(b.y0, y), x1: Math.max(b.x1, x), y1: Math.max(b.y1, y) });
  return b;
}

/** A place well inside a room, for its name and for a person: a rectangle's middle, else the middle of the widest stretch across it. */
export function middleOf(r: PlanRoom): api.Vec2 {
  const b = boundsOf(r);
  const mid = (b.y0 + b.y1) / 2;
  let best = { at: [(b.x0 + b.x1) / 2, mid] as api.Vec2, wide: 0 };
  const ROWS = 12;
  for (const y of [mid, ...Array.from({ length: ROWS }, (_, i) => b.y0 + ((i + 0.5) / ROWS) * (b.y1 - b.y0))]) {
    for (const [x0, x1] of chords(r.outlines, y)) {
      // Of two alike the one nearer the middle.
      const wide = x1 - x0 - 0.2 * Math.abs(y - mid);
      if (wide > best.wide) best = { at: [(x0 + x1) / 2, y], wide };
    }
  }
  return best.at;
}
function chords(outlines: readonly (readonly api.Vec2[])[], y: number): (readonly [number, number])[] {
  const xs: number[] = [];
  for (const l of outlines) for (let i = 0, j = l.length - 1; i < l.length; j = i++) if (l[i]![1] > y !== l[j]![1] > y) xs.push(((l[j]![0] - l[i]![0]) * (y - l[i]![1])) / (l[j]![1] - l[i]![1]) + l[i]![0]);
  xs.sort((a, b) => a - b);
  return Array.from({ length: xs.length >> 1 }, (_, i) => [xs[2 * i]!, xs[2 * i + 1]!] as const);
}
