// SPDX-License-Identifier: MIT
// A room seen from above, for standing in it and the areas in the room list: a kept one by its record, a found one, or one that is a model,
// by the floors of its walked parts. The rows are made again at every step, so what is read from a part is kept while its shape is the same.
import * as api from '@drydock-soh/core/api';
import { questions } from '@drydock-soh/core-rs';
import type { RoomPlan } from '../../shared/interior-protocol';
import type { InteriorOn } from './index';

type On = Pick<InteriorOn, 'design' | 'companion'>;
type Loop = readonly api.Vec2[];

/** Places this near are one, in feet; the file has its places as 32-bit numbers. */
const SAME_FT = 1e-3;
/** A curved wall is drawn in stretches that turn by this much at most. */
const BEND = Math.PI / 24;
/** A triangle is a floor or a ceiling when it lies this level, by the upright part of its normal. */
const LEVEL = 0.7;

/** Null for a room for looks, which has no floor for anybody, and for one of whose floor nothing can be read. */
export function planOf(on: On, row: api.RoomRow): RoomPlan | null {
  if (row.kind === 'look-only') return null;
  const r = row.key === null ? undefined : on.companion.rooms?.rooms[row.key];
  const plan = (r && (r.seen.kind === 'pieces' ? piecesPlan(r, r.seen.pieces) : r.seen.kind === 'run' ? runPlan(r, r.seen.run) : null)) ?? partsPlan(on, row.parts);
  // Only a ship with a list of twins is asked: every other room has none.
  const twin = plan && r && on.companion.rooms?.extra?.twins ? api.twinOf(on.companion, row.key!) : null;
  return plan && (twin === null ? plan : { ...plan, twin });
}

const at = (m: api.Mat4, [x, y, z]: api.Vec3): api.Vec3 => [m[0]! * x + m[1]! * y + m[2]! * z + m[3]!, m[4]! * x + m[5]! * y + m[6]! * z + m[7]!, m[8]! * x + m[9]! * y + m[10]! * z + m[11]!];

/** From `a` to `b`, without `b`: a straight side is `a` alone, and one that bends by `bulge`, tan(angle / 4) and over 0 to the left, has places along it. */
function side(a: api.Vec2, b: api.Vec2, bulge: number): api.Vec2[] {
  if (!bulge) return [a];
  const turn = 4 * Math.atan(bulge);
  const off = (1 - bulge * bulge) / (4 * bulge);
  const mid: api.Vec2 = [(a[0] + b[0]) / 2 - (b[1] - a[1]) * off, (a[1] + b[1]) / 2 + (b[0] - a[0]) * off];
  const r = Math.hypot(a[0] - mid[0], a[1] - mid[1]);
  const from = Math.atan2(a[1] - mid[1], a[0] - mid[0]);
  const n = Math.max(2, Math.ceil(Math.abs(turn) / BEND));
  return Array.from({ length: n }, (_, k): api.Vec2 => (k ? [mid[0] + r * Math.cos(from + (turn * k) / n), mid[1] + r * Math.sin(from + (turn * k) / n)] : a));
}

/** Twice the area inside, over 0 when it runs to the left. */
const twice = (l: Loop): number => l.reduce((s, [x, y], i) => s + x * l[(i + 1) % l.length]![1] - l[(i + 1) % l.length]![0] * y, 0);

/** `own`: the floor's area where it isn't what is seen of it from above, as in a room that lies on its side or is bent up into a ring. */
function seen(outlines: readonly Loop[], floorZ: number, topZ: number, own?: number): RoomPlan | null {
  // A hole in a floor runs the other way about, and takes its area off.
  const areaFt2 = own ?? outlines.reduce((s, l) => s + twice(l) / 2, 0);
  return outlines.length && areaFt2 > 0 ? { outlines, floorZ, heightFt: topZ - floorZ, areaFt2, twin: null } : null;
}

// ------------------------------------------------------------------ drawn rooms

function piecesPlan(r: api.RoomRecord, pieces: readonly api.Piece[]): RoomPlan | null {
  let [floorZ, topZ] = [Infinity, -Infinity];
  const flat = pieces.map((p) => p.outline.flatMap((c, i) => side(c.at, p.outline[(i + 1) % p.outline.length]!.at, c.bulge ?? 0)));
  const loops = pieces.map((p, i) =>
    flat[i]!.map(([x, y]): api.Vec2 => {
      const low = at(r.frame, [x, y, p.floor.z + p.floor.x * x + p.floor.y * y]);
      const high = 'rise' in p.ceiling ? p.ceiling.z + p.ceiling.rise : p.ceiling.z + p.ceiling.x * x + p.ceiling.y * y;
      floorZ = Math.min(floorZ, low[2]);
      topZ = Math.max(topZ, at(r.frame, [x, y, high])[2]);
      return [low[0], low[1]];
    }),
  );
  const tilted = Math.abs(r.frame[10]!) < 1 - 1e-6;
  return seen(loops.length === 1 ? [leftward(loops[0]!)] : boundary(loops), floorZ, topZ, tilted ? flat.reduce((s, l) => s + Math.abs(twice(l)) / 2, 0) : undefined);
}

/** A corridor drawn as a path: as wide as it is on both sides of its middle line, its corners mitered. */
function runPlan(r: api.RoomRecord, run: api.Run): RoomPlan | null {
  const line: api.Vec2[] = [];
  let [from, floorZ, topZ] = [run.start, Infinity, -Infinity];
  for (const l of run.legs) {
    line.push(...side([from[0], from[1]], [l.to[0], l.to[1]], l.bulge ?? 0));
    from = l.to;
  }
  if (!run.closed) line.push([from[0], from[1]]);
  for (const p of [run.start, ...run.legs.map((l) => l.to)]) {
    floorZ = Math.min(floorZ, at(r.frame, p)[2]);
    topZ = Math.max(topZ, at(r.frame, [p[0], p[1], p[2] + run.height])[2]);
  }
  const n = line.length;
  const way = (i: number): api.Vec2 | null => {
    if (!run.closed && (i < 0 || i >= n - 1)) return null;
    const [a, b] = [line[(i + n) % n]!, line[(i + 1 + n) % n]!];
    const l = Math.hypot(b[0] - a[0], b[1] - a[1]);
    return l > SAME_FT ? [(b[0] - a[0]) / l, (b[1] - a[1]) / l] : null;
  };
  const along = (off: number): api.Vec2[] =>
    line.map(([x, y], i) => {
      const [a, b] = [way(i - 1) ?? way(i), way(i) ?? way(i - 1)];
      if (!a || !b) return [x, y];
      const [nx, ny] = [-(a[1] + b[1]), a[0] + b[0]];
      // Where the way turns back on itself there is no miter.
      const k = off / Math.max(0.25, (nx * nx + ny * ny) / 2);
      return [x + nx * k, y + ny * k];
    });
  const [left, right] = [along(run.width / 2), along(-run.width / 2)];
  const inShip = (l: Loop): api.Vec2[] => l.map(([x, y]) => at(r.frame, [x, y, 0])).map((p) => [p[0], p[1]]);
  // Bent up or down, the path is the middle of its floor and its width goes across the path's own plane, so nothing of it is as large from above.
  const long = line.reduce((sum, p, i) => (i || run.closed ? sum + far2(p, line[(i + n - 1) % n]!) : sum), 0);
  const own = run.down?.kind === 'line' || Math.abs(r.frame[10]!) < 1 - 1e-6 ? long * run.width : undefined;
  if (!run.closed) return seen([leftward(inShip([...right, ...left.reverse()]))], floorZ, topZ, own);
  // A ring: the outer edge, and the inner one as a hole.
  const [outer, inner] = [inShip(left), inShip(right)].sort((a, b) => Math.abs(twice(b)) - Math.abs(twice(a)));
  return seen([leftward(outer!), leftward(inner!).reverse()], floorZ, topZ, own);
}

const far2 = (a: api.Vec2, b: api.Vec2): number => Math.hypot(a[0] - b[0], a[1] - b[1]);
const leftward = (l: Loop): api.Vec2[] => (twice(l) < 0 ? [...l].reverse() : [...l]);

// ------------------------------------------------------------------ rooms by their parts

interface PartFloor {
  readonly loops: readonly Loop[];
  readonly z: number;
  readonly top: number;
}
/** What was read from each part, with the corners it was read from. */
const read = new Map<number, { readonly corners: Float64Array; readonly floor: PartFloor | null }>();
const MOST_READ = 4000;

function partsPlan(on: On, parts: readonly number[]): RoomPlan | null {
  const floors = parts.map((id) => floorOf(on, id)).filter((f): f is PartFloor => f !== null);
  if (!floors.length) return null;
  const loops = floors.flatMap((f) => f.loops);
  return seen(floors.length === 1 ? loops : boundary(loops), Math.min(...floors.map((f) => f.z)), Math.max(...floors.map((f) => f.top)));
}

function floorOf(on: On, id: number): PartFloor | null {
  const corners = questions.corners(on, id);
  const had = read.get(id);
  if (had && had.corners.length === corners.length && had.corners.every((x, i) => x === corners[i])) return had.floor;
  if (read.size > MOST_READ) read.clear();
  const floor = floorIn(corners);
  read.set(id, { corners: Float64Array.from(corners), floor });
  return floor;
}

/** The floor among a closed shape's triangles, nine numbers each: those that lie level and look the way the lower ones do. */
function floorIn(c: ArrayLike<number>): PartFloor | null {
  const level = [1, -1].map((facing) => ({ facing, area: 0, z: 0, tris: [] as api.Vec2[][], low: Infinity }));
  let top = -Infinity;
  for (let i = 0; i + 8 < c.length; i += 9) {
    const [a, b, d] = [0, 3, 6].map((k): api.Vec3 => [c[i + k]!, c[i + k + 1]!, c[i + k + 2]!]) as [api.Vec3, api.Vec3, api.Vec3];
    top = Math.max(top, a[2], b[2], d[2]);
    const [u, v] = [b, d].map((p): api.Vec3 => [p[0] - a[0], p[1] - a[1], p[2] - a[2]]) as [api.Vec3, api.Vec3];
    const n: api.Vec3 = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    const long = Math.hypot(...n);
    if (long < 1e-9 || Math.abs(n[2]) < LEVEL * long) continue;
    const side = level[n[2] > 0 ? 0 : 1]!;
    side.area += long;
    side.z += (long * (a[2] + b[2] + d[2])) / 3;
    side.low = Math.min(side.low, a[2], b[2], d[2]);
    side.tris.push([a, b, d].map((p): api.Vec2 => [p[0], p[1]]));
  }
  const floor = level.filter((s) => s.area > 0).sort((a, b) => a.z / a.area - b.z / b.area)[0];
  if (!floor) return null;
  const loops = boundary(floor.tris);
  return loops.length ? { loops, z: floor.low, top } : null;
}

// ------------------------------------------------------------------ outlines

/**
 * The outlines round some shapes that lie side by side: a side that two of them share goes, also where one's corner stands in the
 * middle of the other's side. Those round a floor run to the left and those round a hole in it to the right; the largest comes first.
 */
export function boundary(shapes: readonly Loop[]): Loop[] {
  const key = (p: api.Vec2): string => `${Math.round(p[0] / SAME_FT)},${Math.round(p[1] / SAME_FT)}`;
  const places = new Map<string, api.Vec2>();
  const loops = shapes.map((l) => leftward(l).filter((p) => (places.has(key(p)) || places.set(key(p), p), true)));
  // By the start of each stretch, where it goes on to.
  const next = new Map<string, string[]>();
  const all = [...places];
  for (const l of loops) {
    l.forEach((a, i) => {
      const b = l[(i + 1) % l.length]!;
      const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
      const long = Math.hypot(dx, dy);
      if (long < SAME_FT) return;
      const between = all
        .map(([k, p]): readonly [string, number, number] => [k, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / long, Math.abs((p[0] - a[0]) * dy - (p[1] - a[1]) * dx) / long])
        .filter(([, along, off]) => off < SAME_FT && along > SAME_FT && along < long - SAME_FT)
        .sort((p, q) => p[1] - q[1])
        .map(([k]) => k);
      const stops = [key(a), ...between, key(b)];
      for (let k = 0; k + 1 < stops.length; k++) {
        const [from, to] = [stops[k]!, stops[k + 1]!];
        if (from === to) continue;
        const back = next.get(to)?.indexOf(from) ?? -1;
        if (back >= 0) next.get(to)!.splice(back, 1);
        else next.set(from, [...(next.get(from) ?? []), to]);
      }
    });
  }
  const out: Loop[] = [];
  for (const start of next.keys()) {
    while (next.get(start)?.length) {
      const loop: string[] = [];
      let k: string | undefined = start;
      while (k !== undefined) {
        loop.push(k);
        k = next.get(k)?.pop();
        if (k === start) break;
      }
      const l = straightened(loop.map((x) => places.get(x)!));
      if (l.length > 2 && Math.abs(twice(l)) > 0.02) out.push(l);
    }
  }
  return out.sort((a, b) => Math.abs(twice(b)) - Math.abs(twice(a)));
}

/** Without the corners that lie on a straight line between their neighbors. */
function straightened(l: Loop): api.Vec2[] {
  const n = l.length;
  return l.filter((p, i) => {
    const [a, b] = [l[(i + n - 1) % n]!, l[(i + 1) % n]!];
    const long = Math.hypot(b[0] - a[0], b[1] - a[1]);
    return long < SAME_FT || Math.abs((p[0] - a[0]) * (b[1] - a[1]) - (p[1] - a[1]) * (b[0] - a[0])) / long > SAME_FT;
  });
}
