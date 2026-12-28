// SPDX-License-Identifier: MIT
// Where a room is, for tools that take a name in place of numbers: its walls from its record, the wall two rooms share, a
// place on its floor, and the frame a door, a lift stop or a station stands in. Feet; a frame is 16 numbers, row by row.
// Whether anything fits there is the core's to say (wallsAt and the edits themselves).
import { roomEdges, type Corner, type Mat4, type Piece, type RoomRecord, type RoomRow, type RoomsEntry, type Run, type Vec2, type Vec3 } from '@drydock-soh/core/api';
import { questions, type Pair } from '../questions';

// ------------------------------------------------------------------ vectors and frames

export const add = (a: Vec3, b: Vec3, k = 1): Vec3 => [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k];
export const sub = (a: Vec3, b: Vec3): Vec3 => add(a, b, -1);
export const dot = (a: Vec3, b: Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
export const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
export const long = (a: Vec3): number => Math.hypot(a[0], a[1], a[2]);
/** `a` at length 1, or null when it has none. */
export const unit = (a: Vec3): Vec3 | null => (long(a) > 1e-9 ? [a[0] / long(a), a[1] / long(a), a[2] / long(a)] : null);
/** `v` with its share along the unit `n` taken out, at length 1. */
export const level = (v: Vec3, n: Vec3): Vec3 | null => unit(add(v, n, -dot(v, n)));

/** A frame from its three axes and its place. */
export const frameOf = (x: Vec3, y: Vec3, z: Vec3, at: Vec3): Mat4 => [x[0], y[0], z[0], at[0], x[1], y[1], z[1], at[1], x[2], y[2], z[2], at[2], 0, 0, 0, 1];
export const axis = (m: Mat4, k: 0 | 1 | 2): Vec3 => [m[k]!, m[4 + k]!, m[8 + k]!];
export const placeOf = (m: Mat4): Vec3 => [m[3]!, m[7]!, m[11]!];
export const turned = (m: Mat4, v: Vec3): Vec3 => [0, 1, 2].map((r) => m[4 * r]! * v[0] + m[4 * r + 1]! * v[1] + m[4 * r + 2]! * v[2]) as unknown as Vec3;
export const applied = (m: Mat4, p: Vec3): Vec3 => add(turned(m, p), placeOf(m));
/** `m` in the frame `f` stands in. */
export const within = (f: Mat4, m: Mat4): Mat4 => frameOf(turned(f, axis(m, 0)), turned(f, axis(m, 1)), turned(f, axis(m, 2)), applied(f, placeOf(m)));
/** The way back of a turn and a move. */
export function inverse(m: Mat4): Mat4 {
  const back: Mat4 = [m[0]!, m[4]!, m[8]!, 0, m[1]!, m[5]!, m[9]!, 0, m[2]!, m[6]!, m[10]!, 0, 0, 0, 0, 1];
  const at = turned(back, placeOf(m));
  return frameOf(axis(back, 0), axis(back, 1), axis(back, 2), [-at[0], -at[1], -at[2]]);
}
/** A turn by `deg` about the unit `n` through `at`, then a move by `by`. */
export function turnAbout(n: Vec3, deg: number, at: Vec3, by: Vec3): Mat4 {
  // Quarter turns are whole numbers, so a room turned four times is where it was.
  const quarter = Number.isInteger(deg / 90);
  const [c, s] = [Math.cos((deg * Math.PI) / 180), Math.sin((deg * Math.PI) / 180)].map((x) => (quarter ? Math.round(x) : x)) as [number, number];
  const spin = (v: Vec3): Vec3 => add(add([v[0] * c, v[1] * c, v[2] * c], cross(n, v), s), n, dot(n, v) * (1 - c));
  const m = frameOf(spin([1, 0, 0]), spin([0, 1, 0]), spin([0, 0, 1]), [0, 0, 0]);
  const to = add(sub(at, turned(m, at)), by);
  return frameOf(axis(m, 0), axis(m, 1), axis(m, 2), to);
}
/** A frame with +z along `up` at `at`, its x the ship's x laid level there and turned by `deg`. */
export function standing(at: Vec3, up: Vec3, deg = 0): Mat4 {
  const z = unit(up) ?? [0, 0, 1];
  const x0 = level([1, 0, 0], z) ?? level([0, 1, 0], z)!;
  const m = turnAbout(z, deg, [0, 0, 0], [0, 0, 0]);
  const x = turned(m, x0);
  return frameOf(x, cross(z, x), z, at);
}
/** The frame of a door or an opening: on the floor at `at`, +y `up`, +z toward `into`. */
export function upright(at: Vec3, into: Vec3, up: Vec3): Mat4 {
  const z = level(into, up)!;
  return frameOf(cross(up, z), up, z, at);
}
/** The way `deg` faces, round `up`: 0 is the ship's right (+x), 90 its front (+y). */
export const facing = (deg: number, up: Vec3): Vec3 => axis(standing([0, 0, 0], up, deg), 0);

/** The other way round: how many degrees `way` faces round `up`, as `facing` takes them. */
export function facingDeg(way: Vec3, up: Vec3): number {
  const m = standing([0, 0, 0], up);
  return (Math.atan2(dot(way, axis(m, 1)), dot(way, axis(m, 0))) * 180) / Math.PI;
}

/** A box standing on the floor: the outline of a plain door. */
export const doorway = (width: number, height: number, sill = 0): Corner[] =>
  [[-width / 2, sill], [width / 2, sill], [width / 2, sill + height], [-width / 2, sill + height]].map((at) => ({ at: at as unknown as Vec2 }));

/** [x, y] or [x, y, bulge], as the tools take corners, in the record's form. */
export const cornersOf = (list: readonly unknown[]): Corner[] =>
  (list as readonly (readonly number[])[]).map(([x, y, bulge]) => (bulge ? { at: [x!, y!], bulge } : { at: [x!, y!] }));

// ------------------------------------------------------------------ outlines

/** A side bent by `bulge` as points from a up to b, b left out: a turn of `step` degrees each at most. */
function bent(a: Vec2, b: Vec2, bulge: number | undefined, step = 15): Vec2[] {
  const turn = 4 * Math.atan(bulge ?? 0);
  if (Math.abs(turn) < 1e-6) return [a];
  const off = (1 - bulge! * bulge!) / (4 * bulge!);
  const c: Vec2 = [(a[0] + b[0]) / 2 - (b[1] - a[1]) * off, (a[1] + b[1]) / 2 + (b[0] - a[0]) * off];
  const n = Math.max(2, Math.ceil(Math.abs(turn) / ((step * Math.PI) / 180)));
  return Array.from({ length: n }, (_, i) => {
    const [t, x, y] = [(turn * i) / n, a[0] - c[0], a[1] - c[1]];
    return [c[0] + x * Math.cos(t) - y * Math.sin(t), c[1] + x * Math.sin(t) + y * Math.cos(t)] as Vec2;
  });
}
/** Every side of an outline as flats, each with the side it is of. */
const flats = (o: readonly Corner[]): { side: number; a: Vec2; b: Vec2 }[] => {
  const pts = o.flatMap((c, side) => bent(c.at as Vec2, o[(side + 1) % o.length]!.at as Vec2, c.bulge).map((a) => ({ side, a })));
  return pts.map((p, i) => ({ ...p, b: pts[(i + 1) % pts.length]!.a }));
};
const areaTwice = (l: readonly { a: Vec2; b: Vec2 }[]): number => l.reduce((n, { a, b }) => n + a[0] * b[1] - b[0] * a[1], 0);
const inside = (p: Vec2, l: readonly { a: Vec2; b: Vec2 }[]): boolean =>
  l.reduce((is, { a, b }) => (a[1] > p[1] !== b[1] > p[1] && p[0] < ((b[0] - a[0]) * (p[1] - a[1])) / (b[1] - a[1]) + a[0] ? !is : is), false);
const heightAt = (s: { z: number; x?: number; y?: number; rise?: number }, p: Vec2): number => s.z + (s.x ?? 0) * p[0] + (s.y ?? 0) * p[1];

/** A corridor's path as points on its floor, each leg's bends cut into flats. */
export function runPoints(run: Run): { at: Vec3; leg: string }[] {
  const out: { at: Vec3; leg: string }[] = [];
  let from = run.start as Vec3;
  for (const l of run.legs) {
    const pts = bent([from[0], from[1]], [l.to[0], l.to[1]], l.bulge);
    pts.forEach((p, i) => out.push({ at: [p[0], p[1], from[2] + ((l.to[2] - from[2]) * i) / pts.length], leg: l.id }));
    from = l.to as Vec3;
  }
  return [...out, { at: from, leg: run.legs.at(-1)?.id ?? '' }];
}

/** A corridor with a leg steeper than this is walked on a wall, and the core finds its up from leg to leg (rust/src/interior/runs.rs STEEP). */
const STEEP = 0.87;

/**
 * How far the middle of a corridor's floor lies off its path, at the start and at each leg's end. The path runs under the middle of the section, and a roll
 * turns the section about that middle, on top of the legs before: where a corridor is turned over, its floor is its whole height over the path. In one that
 * climbs a wall or has a down of its own, and where a closed one closes, the two are taken as one.
 */
function floorOff(run: Run, level = isLevel(run)): Vec3[] {
  const { start, legs, closed, height } = run;
  let roll = 0;
  const from = (i: number): Vec3 => (i ? legs[i - 1]!.to : start) as Vec3;
  return [
    [0, 0, 0],
    ...legs.map((l, i): Vec3 => {
      roll += l.roll ?? 0;
      if (!roll || !level || (closed && i === legs.length - 1)) return [0, 0, 0];
      // A leg that leans ends the way its doors face.
      const lean = !l.roll && !l.bulge ? l.facing : undefined;
      const way = lean ? Math.atan2(lean[1], lean[0]) : Math.atan2(l.to[1] - from(i)[1], l.to[0] - from(i)[0]) + 2 * Math.atan(l.bulge ?? 0);
      const aside = (Math.sin(roll) * height) / 2;
      return [-Math.sin(way) * aside, Math.cos(way) * aside, ((1 - Math.cos(roll)) * height) / 2];
    }),
  ];
}

/** Whether people walk a corridor on its floor: no leg of its path climbs a wall, and it has no down of its own. */
function isLevel({ start, legs, down }: Run): boolean {
  const long = (l: Run['legs'][number], from: Vec3): number => {
    const [flat, turn] = [Math.hypot(l.to[0] - from[0], l.to[1] - from[1]), 4 * Math.atan(Math.abs(l.bulge ?? 0))];
    return Math.hypot(turn ? (flat / 2 / Math.sin(turn / 2)) * turn : flat, l.to[2] - from[2]);
  };
  const from = (i: number): Vec3 => (i ? legs[i - 1]!.to : start) as Vec3;
  return !down && legs.every((l, i) => Math.abs(l.to[2] - from(i)[2]) <= STEEP * long(l, from(i)));
}

/** The middle of a corridor's floor at its start and at each leg's end. */
export const floorPoints = (run: Run): Vec3[] => {
  const off = floorOff(run);
  return [run.start as Vec3, ...run.legs.map((l) => l.to as Vec3)].map((p, i) => add(p, off[i]!));
};

/**
 * The corridor whose floor has its middle where this one's path has its points. A short leg that turns over lifts its floor as much as a wall would, so the
 * path is worked out as if the corridor were level, and only the result is asked whether it is; if not, the run stays as given.
 */
export function onFloor(run: Run): Run {
  let now = run;
  if (!run.legs.some((l) => l.roll)) return now;
  // The way a leg goes changes a little as its ends move, and with it where they go.
  for (let k = 0; k < 40; k++) {
    const off = floorOff(now, !run.down);
    now = { ...run, legs: run.legs.map((l, i) => ({ ...l, to: sub(l.to as Vec3, off[i + 1]!) })) };
  }
  return isLevel(now) ? now : run;
}

/** The pieces a room is drawn as, or where people walk in one that is a model; none for a corridor or a model alone. */
export function piecesOf(r: RoomRecord): readonly Piece[] {
  const of = (s: RoomRecord['walked']): readonly Piece[] => (s !== null && s !== 'seen' && (s.kind === 'pieces' || s.kind === 'fit') ? s.pieces : []);
  const seen = of(r.seen);
  return seen.length ? seen : of(r.walked);
}

/** The corners of the box round a room: in its own frame, or for a found or modeled one (`own` false) round its parts in the ship. */
function roomBox(pair: Pair, row: RoomRow): { readonly lo: Vec3; readonly hi: Vec3; readonly own: Mat4 | null } | null {
  const r = row.key === null ? undefined : pair.companion.rooms?.rooms[row.key];
  const pts: Vec3[] = [];
  let own: Mat4 | null = null;
  if (r?.seen.kind === 'run') {
    own = r.frame;
    const w = r.seen.run.width / 2;
    for (const { at } of runPoints(r.seen.run)) pts.push([at[0] - w, at[1] - w, at[2]], [at[0] + w, at[1] + w, at[2] + r.seen.run.height]);
  } else if (r && piecesOf(r).length) {
    own = r.frame;
    for (const p of piecesOf(r)) for (const { a } of flats(p.outline)) pts.push([a[0], a[1], heightAt(p.floor, a)], [a[0], a[1], heightAt(p.ceiling, a) + ('rise' in p.ceiling ? p.ceiling.rise : 0)]);
  } else {
    for (const id of r?.seen.kind === 'parts' ? r.seen.ids : row.parts) {
      const b = questions.part(pair.design, id) ? questions.shape(pair.design, id).box : null;
      if (b) pts.push(b.min, b.max);
    }
  }
  if (!pts.length) return null;
  const end = (k: 0 | 1 | 2, of: (a: number, b: number) => number): number => pts.reduce((m, p) => of(m, p[k]), pts[0]![k]);
  return { lo: [end(0, Math.min), end(1, Math.min), end(2, Math.min)], hi: [end(0, Math.max), end(1, Math.max), end(2, Math.max)], own };
}
/** A room's size in its own frame, [width, length, height]; a found or modeled one's is that of the box round its parts in the ship. */
export function sizeOf(pair: Pair, row: RoomRow): Vec3 | null {
  const b = roomBox(pair, row);
  return b ? sub(b.hi, b.lo) : null;
}
/** The middle of a room's floor in the ship, by the box round it as it is now: its frame's place stays behind when a side moves. */
export function middleOf(pair: Pair, row: RoomRow): Vec3 | null {
  const b = roomBox(pair, row);
  if (!b) return null;
  const at: Vec3 = [(b.lo[0] + b.hi[0]) / 2, (b.lo[1] + b.hi[1]) / 2, b.lo[2]];
  return b.own ? applied(b.own, at) : at;
}

/** The floor and the ceiling of a drawn room over a place in it: where each is, and the way into the room there. Null beside its pieces, and for a corridor or a model. */
export function floorAndCeilingAt(r: RoomRecord, at: Vec3): Readonly<Record<'floor' | 'ceiling', { readonly at: Vec3; readonly into: Vec3 }>> | null {
  if (r.seen.kind !== 'pieces') return null;
  const p = applied(inverse(r.frame), at);
  const q: Vec2 = [p[0], p[1]];
  // Of pieces over each other the one the place is nearest to.
  const off = (x: Piece): number => Math.min(Math.abs(heightAt(x.floor, q) - p[2]), Math.abs(heightAt(x.ceiling, q) - p[2]));
  const piece = r.seen.pieces.filter((x) => inside(q, flats(x.outline))).sort((a, b) => off(a) - off(b))[0];
  if (!piece || 'rise' in piece.ceiling) return null;
  const one = (s: { z: number; x?: number; y?: number }, k: 1 | -1): { at: Vec3; into: Vec3 } => ({ at: applied(r.frame, [q[0], q[1], heightAt(s, q)]), into: turned(r.frame, unit([-k * (s.x ?? 0), -k * (s.y ?? 0), k])!) });
  return { floor: one(piece.floor, 1), ceiling: one(piece.ceiling, -1) };
}

/** A corridor's length along its path. */
export const runLength = (run: Run): number => runPoints(run).reduce((n, p, i, all) => (i ? n + long(sub(p.at, all[i - 1]!.at)) : 0), 0);

/** A place on a room's floor, in the ship: the middle of its first piece, or of its path. Null for a model nobody walks in. */
export function floorPlace(pair: Pair, row: RoomRow): Vec3 | null {
  const r = row.key === null ? undefined : pair.companion.rooms?.rooms[row.key];
  if (r?.seen.kind === 'run') {
    const pts = runPoints(r.seen.run);
    const [a, b] = [pts[Math.floor((pts.length - 1) / 2)]!.at, pts[Math.floor((pts.length - 1) / 2) + 1]!.at];
    return applied(r.frame, [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2]);
  }
  const p = r && piecesOf(r)[0];
  if (r && p) {
    const l = flats(p.outline);
    const mid = (q: readonly Vec2[]): Vec2 => [q.reduce((n, x) => n + x[0], 0) / q.length, q.reduce((n, x) => n + x[1], 0) / q.length];
    const pts = l.map((x) => x.a);
    // An L's middle can be outside it: then a place between three of its corners that is in it.
    const at = [mid(pts), ...pts.map((_, i) => mid([pts[i]!, pts[(i + 1) % pts.length]!, pts[(i + 2) % pts.length]!]))].find((q) => inside(q, l)) ?? pts[0]!;
    return applied(r.frame, [at[0], at[1], heightAt(p.floor, at)]);
  }
  if (row.kind === 'look-only') return null;
  const b = row.parts.map((id) => questions.shape(pair.design, id).box).find((x) => x !== null);
  return b ? [(b.min[0] + b.max[0]) / 2, (b.min[1] + b.max[1]) / 2, b.min[2]] : null;
}

// ------------------------------------------------------------------ walls

/** One flat of a room's wall in the ship: its foot from a to b, the way out of the room and up, and its height. */
export interface Wall {
  /** As resize_room takes it, 'p1.2'; a corridor's has its leg and side. */
  readonly key: string;
  readonly a: Vec3;
  readonly b: Vec3;
  readonly out: Vec3;
  readonly up: Vec3;
  readonly height: number;
}

/** The sides of one piece in the room's own frame, with the way out and the length of each. */
export function sidesOf(p: Piece): { key: string; out: Vec2; length: number; middle: Vec2 }[] {
  const l = flats(p.outline);
  const ccw = areaTwice(l) > 0 ? 1 : -1;
  return p.outline.map((_, side) => {
    const own = l.filter((x) => x.side === side);
    const [a, b] = [own[0]!.a, own.at(-1)!.b];
    const d = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1;
    return { key: `${p.id}.${side}`, out: [(ccw * (b[1] - a[1])) / d, (-ccw * (b[0] - a[0])) / d] as Vec2, length: own.reduce((n, x) => n + Math.hypot(x.b[0] - x.a[0], x.b[1] - x.a[1]), 0), middle: [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2] as Vec2 };
  });
}

/** The walls of the room of record `key`. */
export function wallsOf(pair: Pair, key: string): readonly Wall[] {
  const r = pair.companion.rooms!.rooms[key]!;
  const up = axis(r.frame, 2);
  const put = (key: string, a: Vec3, b: Vec3, out: Vec3, height: number): Wall => ({ key, a: applied(r.frame, a), b: applied(r.frame, b), out: turned(r.frame, out), up, height });
  if (r.seen.kind === 'run') {
    const { width, height, closed } = r.seen.run;
    const pts = runPoints(r.seen.run);
    const out: Wall[] = [];
    for (let i = 0; i + 1 < pts.length; i++) {
      const [p, q, leg] = [pts[i]!.at, pts[i + 1]!.at, pts[i]!.leg];
      const f = unit([q[0] - p[0], q[1] - p[1], 0]);
      if (!f) continue;
      const right: Vec3 = [f[1], -f[0], 0];
      const [h, back] = [width / 2, [-f[0], -f[1], 0] as Vec3];
      out.push(put(`${leg} right`, add(p, right, h), add(q, right, h), right, height), put(`${leg} left`, add(q, right, -h), add(p, right, -h), [-right[0], -right[1], 0], height));
      if (!closed && i === 0) out.push(put('start', add(p, right, -h), add(p, right, h), back, height));
      if (!closed && i + 2 === pts.length) out.push(put('end', add(q, right, h), add(q, right, -h), f, height));
    }
    return out;
  }
  const seen = r.seen.kind === 'pieces' ? r.seen.pieces : [];
  if (seen.length) {
    return seen.flatMap((p) => {
      const l = flats(p.outline);
      const ccw = areaTwice(l) > 0 ? 1 : -1;
      return l.flatMap(({ side, a, b }) => {
        const along = unit([b[0] - a[0], b[1] - a[1], 0]);
        const at = (q: Vec2): Vec3 => [q[0], q[1], heightAt(p.floor, q)];
        const tall = Math.min(...[a, b].map((q) => heightAt(p.ceiling, q) - heightAt(p.floor, q)));
        return along ? [put(`${p.id}.${side}`, at(a), at(b), [ccw * along[1], -ccw * along[0], 0], tall)] : [];
      });
    });
  }
  // A model has no walls drawn: the edges of where people walk in it stand for them.
  const edges = roomEdges(pair.design, pair.companion, key);
  const n = edges.length || 1;
  const middle = edges.reduce<Vec3>((m, e) => add(m, add(e.a, e.b), 0.5 / n), [0, 0, 0]);
  return edges.flatMap((e) => {
    const along = level(sub(e.b, e.a), up);
    if (!along) return [];
    const way = cross(along, up);
    const outward = dot(way, sub(e.a, middle)) >= 0 ? way : ([-way[0], -way[1], -way[2]] as Vec3);
    return [{ key: e.key, a: e.a, b: e.b, out: outward, up, height: 8 }];
  });
}

/** The nearest wall to `p`, with the place on its foot under `p`. */
export function nearestWall(walls: readonly Wall[], p: Vec3): { wall: Wall; at: Vec3; far: number } | null {
  let best: { wall: Wall; at: Vec3; far: number } | null = null;
  for (const wall of walls) {
    const d = sub(wall.b, wall.a);
    const t = Math.min(1, Math.max(0, dot(sub(p, wall.a), d) / (dot(d, d) || 1)));
    const at = add(wall.a, d, t);
    const off = sub(p, at);
    // How high the place is over the floor counts only past the wall's top.
    const high = dot(off, wall.up);
    const far = Math.hypot(long(add(off, wall.up, -high)), Math.max(0, -high, high - wall.height));
    if (!best || far < best.far) best = { wall, at, far };
  }
  return best;
}

/** How far apart two rooms' walls may stand and still have one door through both, and how far into each other. */
const APART_FT = 6, INTO_FT = 2.5;

/** Where two rooms' walls face each other. */
export interface Shared {
  /** The middle of what they share, on the higher floor, halfway between the walls. */
  readonly at: Vec3;
  /** From the first room to the second. */
  readonly out: Vec3;
  readonly up: Vec3;
  readonly width: number;
  readonly height: number;
}
/** The wall two rooms share: the pair nearest `near`, or the widest. */
export function sharedWall(a: readonly Wall[], b: readonly Wall[], near?: Vec3): Shared | null {
  let best: { s: Shared; score: number } | null = null;
  for (const p of a) {
    const d = sub(p.b, p.a);
    const wide = long(d);
    if (wide < 0.1) continue;
    const x: Vec3 = [d[0] / wide, d[1] / wide, d[2] / wide];
    for (const q of b) {
      if (dot(p.out, q.out) > -0.98 || dot(p.up, q.up) < 0.98) continue;
      const apart = dot(sub(q.a, p.a), p.out);
      if (apart > APART_FT || apart < -INTO_FT) continue;
      const [s, t] = [dot(sub(q.a, p.a), x), dot(sub(q.b, p.a), x)];
      const [lo, hi] = [Math.max(0, Math.min(s, t)), Math.min(wide, Math.max(s, t))];
      const over = dot(sub(q.a, p.a), p.up);
      const [foot, top] = [Math.max(0, over), Math.min(p.height, over + q.height)];
      if (hi - lo < 1 || top - foot < 2) continue;
      const at = add(add(add(p.a, x, (lo + hi) / 2), p.out, apart / 2), p.up, foot);
      const score = near ? -long(sub(near, add(at, x, Math.min((hi - lo) / 2, Math.max((lo - hi) / 2, dot(sub(near, at), x)))))) : hi - lo - Math.abs(apart) / 2;
      if (!best || score > best.score) best = { s: { at, out: p.out, up: p.up, width: hi - lo, height: top - foot }, score };
    }
  }
  return best?.s ?? null;
}
/** Two walls a corridor can run between: those that face each other best, for the least way to go. */
export function facingWalls(a: readonly Wall[], b: readonly Wall[], from?: Vec3): readonly [{ at: Vec3; wall: Wall }, { at: Vec3; wall: Wall }] | null {
  const mid = (w: Wall): Vec3 => add(w.a, sub(w.b, w.a), 0.5);
  const start = from ? nearestWall(a, from) : null;
  const firsts = start ? [{ at: start.at, wall: start.wall }] : a.filter((w) => long(sub(w.b, w.a)) >= 4).map((wall) => ({ at: mid(wall), wall }));
  let best: { two: readonly [{ at: Vec3; wall: Wall }, { at: Vec3; wall: Wall }]; score: number } | null = null;
  for (const p of firsts) {
    for (const wall of b) {
      if (long(sub(wall.b, wall.a)) < 4) continue;
      const q = { at: mid(wall), wall };
      const way = unit(sub(q.at, p.at));
      if (!way) continue;
      // Each door should look at the other: one that looks away costs a bend each.
      const bends = 2 - dot(p.wall.out, way) + dot(wall.out, way);
      const score = long(sub(q.at, p.at)) * (1 + bends);
      if (!best || score < best.score) best = { two: [p, q], score };
    }
  }
  return best?.two ?? null;
}
