// SPDX-License-Identifier: MIT
// The surfaces of rooms that nothing is drawn on. A room can be made without plain floor, walls or ceiling, to be dressed with pieces; until it
// is, a pointer goes right through to the hull behind. The record still says where they are, so what is put down, hung up or stood
// on meets them there (landing.ts). Only a surface that the record has as 'none' is here: a plain one is drawn, and is met as it is drawn.
//
// A room made of a model, and the hull's own inside, have no surfaces of their own: what they show is the model. In the ship's feet.
//
// Rooms of pieces and hallways that lie flat are reckoned here. The sides of a room that is a body, and of a hallway that rolls or whose down is its own (a ring, a cylinder, a
// twist), are the core's (api.roomSides): asked once for each record.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { alongSide, dot, into, outlineBox, placed, toward } from '../../shared/joint-math';

/** A place on such a surface. */
export interface BareHit {
  /** The room's key, and its side as `placeOn` names it: "floor", "ceiling" or a wall's key. */
  readonly room: string;
  readonly side: string;
  readonly point: api.Vec3;
  /** Into the room. */
  readonly normal: api.Vec3;
  readonly distance: number;
}

type Tri = readonly [api.Vec3, api.Vec3, api.Vec3];
/** One side of a piece: its triangles in the ship, their fronts to the room. */
interface Side {
  readonly side: string;
  readonly piece: number;
  readonly tris: readonly Tri[];
}
/** A piece in the room's own frame: its outline from above, each stretch with the name of its wall, or null where another piece goes on. */
interface Block {
  readonly outline: readonly api.Vec2[];
  readonly walls: readonly (string | null)[];
  floor(at: api.Vec2): number;
  top(at: api.Vec2): number;
  /** How much higher a dome is over its middle. */
  readonly rise: number;
}

/** An arc is drawn in stretches of this much of a turn. */
const ARC_RAD = Math.PI / 12;
const DOME_RINGS = 4;
/** What is drawn this near behind a surface covers it: a floor of plates laid a little low. */
const COVER_FT = 0.5;
/** How far a doorway reaches to either side of its wall. */
const DOOR_FT = 1;
/** A place counts as in a room this far outside it, so that what is drawn on its walls does. */
const EDGE_FT = 0.1;

interface Made {
  readonly blocks: readonly Block[];
  /** Those that nothing is drawn on. */
  readonly sides: readonly Side[];
  /** Of a room the core has the sides of: all of them, which close round it. */
  readonly shell: readonly Tri[];
  /** Round `sides` and round `shell`: a ray or a place that misses the box is asked of no triangle. */
  readonly sidesIn: THREE.Box3;
  readonly shellIn: THREE.Box3;
}
/** What was worked out of a record: records are never changed in place. */
const known = new WeakMap<api.RoomRecord, Made>();

/** Where a room's sides come from that aren't reckoned here, by its key; none before the page has started (landing.ts). */
let sidesOfRoom: (room: string) => readonly api.RoomSide[] = () => [];
export function sidesFrom(ask: typeof sidesOfRoom): void {
  sidesOfRoom = ask;
}

/**
 * The nearest of those surfaces that `ray` meets from inside its room. `cut`: whether a place is taken away by what the view is cut by.
 */
export function bareHit(rooms: api.RoomsEntry | null | undefined, ray: THREE.Ray, cut: (p: api.Vec3) => boolean = () => false): BareHit | null {
  let best: BareHit | null = null;
  const at = new THREE.Vector3();
  const [a, b, c] = [new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3()];
  for (const [room, r] of Object.entries(rooms?.rooms ?? {})) {
    if (Object.values(r.surfaces).every((s) => s === 'plain')) continue;
    const { blocks, sides, shell, sidesIn } = made(room, r);
    if (!sides.length || !ray.intersectsBox(sidesIn)) continue;
    for (const s of sides) {
      for (const t of s.tris) {
        // Seen from behind it isn't there, as the game draws a room.
        if (!ray.intersectTriangle(a.set(...t[0]), b.set(...t[1]), c.set(...t[2]), true, at)) continue;
        const distance = at.distanceTo(ray.origin);
        if (best && distance >= best.distance) continue;
        const point: api.Vec3 = [at.x, at.y, at.z];
        const n = b.clone().sub(a).cross(c.clone().sub(a)).normalize();
        if (cut(point) || (isWall(s.side) && ((!shell.length && within(blocks, into(r.frame, [at.x - n.x * EDGE_FT, at.y - n.y * EDGE_FT, at.z - n.z * EDGE_FT]), 0, s.piece)) || inDoorway(rooms!, point)))) continue;
        best = { room, side: s.side, point, normal: [n.x, n.y, n.z], distance };
      }
    }
  }
  return best;
}

const isWall = (side: string): boolean => side !== 'floor' && side !== 'ceiling';

/**
 * Whether what is drawn at `drawn` (null: nothing) is met before the bare surface: it stands before it, covers it, or shows through a wall that isn't
 * there from another room, which is what one points at then. A floor or a ceiling always stops the pointer: what shows through it is another floor's.
 */
export function drawnFirst(rooms: api.RoomsEntry | null | undefined, bare: BareHit, drawn: { readonly point: api.Vec3; readonly distance: number } | null): boolean {
  if (!drawn) return false;
  if (drawn.distance <= bare.distance) return true;
  const behind = dot(bare.normal, bare.point) - dot(bare.normal, drawn.point);
  return behind <= COVER_FT || (isWall(bare.side) && inSomeRoom(rooms, drawn.point));
}

function inSomeRoom(rooms: api.RoomsEntry | null | undefined, p: api.Vec3): boolean {
  return Object.entries(rooms?.rooms ?? {}).some(([key, r]) => {
    const m = made(key, r);
    return within(m.blocks, into(r.frame, p), EDGE_FT) || inShell(m, p);
  });
}

/** A way that runs along no wall anybody draws. */
const ASIDE = new THREE.Vector3(0.5377, 0.3129, 0.7829).normalize();
/** Whether a place in the ship is inside what these triangles close round, or on them. */
function inShell({ shell, shellIn }: Made, p: api.Vec3): boolean {
  if (!shell.length || shellIn.distanceToPoint(new THREE.Vector3(...p)) > EDGE_FT) return false;
  const [a, b, c, at, near] = [new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3()];
  const from = new THREE.Vector3(...p);
  const ray = new THREE.Ray(from, ASIDE);
  const tri = new THREE.Triangle();
  let is = false;
  for (const t of shell) {
    tri.set(a.set(...t[0]), b.set(...t[1]), c.set(...t[2]));
    if (tri.closestPointToPoint(from, near).distanceTo(from) <= EDGE_FT) return true;
    if (ray.intersectTriangle(a, b, c, false, at)) is = !is;
  }
  return is;
}

/** Whether a place in the room's own frame is in one of its pieces, but for number `leave`; as far outside as `edge` counts too. */
function within(blocks: readonly Block[], p: api.Vec3, edge: number, leave = -1): boolean {
  const at: api.Vec2 = [p[0], p[1]];
  return blocks.some((b, i) => i !== leave && p[2] >= b.floor(at) - edge && p[2] <= b.top(at) + b.rise + edge && (insideOf(b.outline, at) || (edge > 0 && farFrom(b.outline, at) <= edge)));
}

/** Whether a door, an opening or a way in stands open there. */
function inDoorway(rooms: api.RoomsEntry, p: api.Vec3): boolean {
  return Object.values(rooms.links).some((l) => {
    if (l.gap || !['door', 'opening', 'window', 'entrance'].includes(l.kind) || l.outline.length < 2) return false;
    const { min, max } = outlineBox(l.outline);
    return l.ends.some((e) => {
      const frame = 'room' in e ? rooms.rooms[e.room]?.frame : null;
      if (frame === undefined) return false;
      const q = into(e.at, frame ? into(frame, p) : p);
      return Math.abs(q[2]) <= DOOR_FT && q[0] >= min[0] && q[0] <= max[0] && q[1] >= min[1] && q[1] <= max[1];
    });
  });
}

/** Whether a place seen from above is inside an outline. */
export function insideOf(l: readonly api.Vec2[], [x, y]: api.Vec2): boolean {
  let is = false;
  for (let i = 0, j = l.length - 1; i < l.length; j = i++) {
    const [a, b] = [l[i]!, l[j]!];
    if (a[1] > y !== b[1] > y && x < ((b[0] - a[0]) * (y - a[1])) / (b[1] - a[1]) + a[0]) is = !is;
  }
  return is;
}
/** How far a place is from the nearest side of an outline. */
function farFrom(l: readonly api.Vec2[], p: api.Vec2): number {
  return Math.min(...l.map((a, i) => {
    const q = nearestOn(a, l[(i + 1) % l.length]!, p);
    return Math.hypot(p[0] - q[0], p[1] - q[1]);
  }));
}
/** The place nearest `p` on the line from `a` to `b`. */
export function nearestOn(a: api.Vec2, b: api.Vec2, p: api.Vec2): api.Vec2 {
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  const l = dx * dx + dy * dy;
  const t = l > 0 ? Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l)) : 0;
  return [a[0] + dx * t, a[1] + dy * t];
}
/** Twice the area of an outline, over 0 when it goes round to the left. */
export const turnOf = (l: readonly api.Vec2[]): number => l.reduce((n, a, i) => n + a[0] * l[(i + 1) % l.length]![1] - l[(i + 1) % l.length]![0] * a[1], 0);

// ------------------------------------------------------------------ a record's surfaces

function made(room: string, r: api.RoomRecord): Made {
  let had = known.get(r);
  if (!had && byCore(r.seen)) {
    const all = sidesOfRoom(room).map((s, piece): Side => ({ side: s.side, piece, tris: threes(s.tris) }));
    const bare = (side: string): boolean => r.surfaces[isWall(side) ? 'walls' : (side as 'floor' | 'ceiling')] === 'none';
    had = boxed([], all.filter((s) => bare(s.side)), all.flatMap((s) => s.tris));
    known.set(r, had);
  }
  if (!had) {
    const blocks = r.seen.kind === 'run' ? runBlocks(r.seen.run) : r.seen.kind === 'pieces' || r.seen.kind === 'fit' ? r.seen.pieces.map(pieceBlock) : [];
    had = boxed(blocks, blocks.flatMap((b, i) => sidesOf(r, b, i)), []);
    known.set(r, had);
  }
  return had;
}

function boxed(blocks: readonly Block[], sides: readonly Side[], shell: readonly Tri[]): Made {
  const round = (l: readonly Tri[]): THREE.Box3 => {
    const b = new THREE.Box3();
    const at = new THREE.Vector3();
    for (const t of l) for (const p of t) b.expandByPoint(at.set(...p));
    // A single flat side has a box with no depth, which rounding could make a ray miss.
    return b.isEmpty() ? b : b.expandByScalar(EDGE_FT);
  };
  return { blocks, sides, shell, sidesIn: round(sides.flatMap((s) => s.tris)), shellIn: round(shell) };
}

/** Whether the core has to say where the sides of a space are. */
function byCore(s: api.Space): boolean {
  return s.kind === 'body' || (s.kind === 'run' && (s.run.down !== undefined || s.run.legs.some((l) => l.roll)));
}
/** Nine numbers a triangle, as triangles. */
const threes = (l: readonly number[]): Tri[] =>
  Array.from({ length: Math.floor(l.length / 9) }, (_, i) => [0, 3, 6].map((k) => [l[9 * i + k]!, l[9 * i + k + 1]!, l[9 * i + k + 2]!]) as unknown as Tri);

/** A stretch between two corners in short straight ones, without its end. */
function stretch(a: api.Vec2, b: api.Vec2, bulge: number): api.Vec2[] {
  const n = bulge ? Math.max(1, Math.ceil(Math.abs(4 * Math.atan(bulge)) / ARC_RAD)) : 1;
  return Array.from({ length: n }, (_, i) => (i ? alongSide(a, b, bulge, i / n) : a));
}

function pieceBlock(p: api.Piece): Block {
  const outline: api.Vec2[] = [];
  const walls: string[] = [];
  p.outline.forEach((c, i) => {
    for (const q of stretch(c.at, p.outline[(i + 1) % p.outline.length]!.at, c.bulge ?? 0)) {
      outline.push(q);
      walls.push(`${p.id}.${i}`);
    }
  });
  const { floor, ceiling } = p;
  const on = (s: api.Piece['floor']) => ([x, y]: api.Vec2): number => s.z + s.x * x + s.y * y;
  return 'rise' in ceiling ? { outline, walls, floor: on(floor), top: () => ceiling.z, rise: ceiling.rise } : { outline, walls, floor: on(floor), top: on(ceiling), rise: 0 };
}

/** A corridor's legs, each a piece as wide as it is: what leans, rolls or is stepped aside is taken as if it ran straight. */
function runBlocks(run: api.Run): Block[] {
  const at: { readonly p: api.Vec3; readonly leg: string }[] = [];
  let from = run.start;
  for (const leg of run.legs) {
    const flat = stretch([from[0], from[1]], [leg.to[0], leg.to[1]], leg.bulge ?? 0);
    flat.forEach((q, i) => at.push({ p: [q[0], q[1], from[2] + ((leg.to[2] - from[2]) * i) / flat.length], leg: leg.id }));
    from = leg.to;
  }
  if (!at.length) return [];
  at.push({ p: from, leg: at.at(-1)!.leg });
  const n = at.length - 1;
  const way = (i: number): api.Vec2 => {
    const [a, b] = [at[i]!.p, at[i + 1]!.p];
    const l = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1;
    return [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
  };
  /** Half its width to the left of place `i`, square to the way through it: legs meet on one line. */
  const left = (i: number): api.Vec2 => {
    const u = way(Math.max(0, i - 1));
    const v = way(Math.min(n - 1, i));
    const m: api.Vec2 = [-(u[1] + v[1]), u[0] + v[0]];
    const l = Math.hypot(...m);
    const k = l > 0.2 ? run.width / (l * l) : 0;
    return [m[0] * k, m[1] * k];
  };
  return Array.from({ length: n }, (_, i): Block => {
    const [a, b] = [at[i]!, at[i + 1]!];
    const [l, m] = [left(i), left(i + 1)];
    const outline: api.Vec2[] = [[a.p[0] - l[0], a.p[1] - l[1]], [b.p[0] - m[0], b.p[1] - m[1]], [b.p[0] + m[0], b.p[1] + m[1]], [a.p[0] + l[0], a.p[1] + l[1]]];
    const w = way(i);
    const long = Math.hypot(b.p[0] - a.p[0], b.p[1] - a.p[1]) || 1;
    const floor = ([x, y]: api.Vec2): number => a.p[2] + ((b.p[2] - a.p[2]) * Math.max(0, Math.min(long, (x - a.p[0]) * w[0] + (y - a.p[1]) * w[1]))) / long;
    const end = (is: boolean, name: string): string | null => (is && !run.closed ? name : null);
    return { outline, walls: [`${a.leg}.right`, end(i === n - 1, `${a.leg}.end`), `${a.leg}.left`, end(i === 0, `${a.leg}.start`)], floor, top: (q) => floor(q) + run.height, rise: 0 };
  });
}

function sidesOf(r: api.RoomRecord, b: Block, piece: number): Side[] {
  const { outline } = b;
  if (outline.length < 3) return [];
  const ship = (q: api.Vec2, z: number): api.Vec3 => placed(r.frame, [q[0], q[1], z]);
  const round = turnOf(outline) > 0;
  const quad = (p: readonly [api.Vec3, api.Vec3, api.Vec3, api.Vec3], turned: boolean): Tri[] => (turned ? [[p[0], p[2], p[1]], [p[0], p[3], p[2]]] : [[p[0], p[1], p[2]], [p[0], p[2], p[3]]]);
  const flat = (z: (q: api.Vec2) => number, up: boolean): Tri[] =>
    filled(outline).map(([i, j, k]) => {
      const [p, q, s] = [outline[i]!, outline[up ? j : k]!, outline[up ? k : j]!];
      return [ship(p, z(p)), ship(q, z(q)), ship(s, z(s))];
    });
  const out: Side[] = [];
  if (r.surfaces.floor === 'none') out.push({ side: 'floor', piece, tris: flat(b.floor, true) });
  if (r.surfaces.walls === 'none') {
    outline.forEach((p, i) => {
      const side = b.walls[i];
      const q = outline[(i + 1) % outline.length]!;
      // Its front is to the left of an outline that goes round to the left.
      if (side != null) out.push({ side, piece, tris: quad([ship(p, b.floor(p)), ship(p, b.top(p)), ship(q, b.top(q)), ship(q, b.floor(q))], !round) });
    });
  }
  if (r.surfaces.ceiling === 'none') {
    if (b.rise === 0) out.push({ side: 'ceiling', piece, tris: flat(b.top, false) });
    else {
      const xs = outline.map((q) => q[0]);
      const ys = outline.map((q) => q[1]);
      const m: api.Vec2 = [(Math.min(...xs) + Math.max(...xs)) / 2, (Math.min(...ys) + Math.max(...ys)) / 2];
      const ring = (k: number) => (q: api.Vec2): api.Vec3 => {
        const a = (k / DOME_RINGS) * (Math.PI / 2);
        return ship([m[0] + (q[0] - m[0]) * Math.cos(a), m[1] + (q[1] - m[1]) * Math.cos(a)], b.top(q) + b.rise * Math.sin(a));
      };
      const tris = Array.from({ length: DOME_RINGS }, (_, k) => outline.flatMap((p, i) => {
        const q = outline[(i + 1) % outline.length]!;
        return quad([ring(k)(p), ring(k + 1)(p), ring(k + 1)(q), ring(k)(q)], !round);
      })).flat();
      out.push({ side: 'ceiling', piece, tris });
    }
  }
  return out;
}

/** An outline filled: its corners by three, each three going round to the left. `holes` are outlines inside it, whose corners are counted on after its own. */
export function filled(outline: readonly api.Vec2[], holes: readonly (readonly api.Vec2[])[] = []): [number, number, number][] {
  const flat = (l: readonly api.Vec2[]): THREE.Vector2[] => l.map((q) => new THREE.Vector2(q[0], q[1]));
  const all = [...outline, ...holes.flat()];
  return THREE.ShapeUtils.triangulateShape(flat(outline), holes.map(flat)).map((t) => {
    const [i, j, k] = t as [number, number, number];
    return turnOf([all[i]!, all[j]!, all[k]!]) < 0 ? [i, k, j] : [i, j, k];
  });
}

/** A hair off a surface into its room: where `placeOn` looks from for that very place. */
export const offSurface = (h: Pick<BareHit, 'point' | 'normal'>): api.Vec3 => toward(h.point, h.normal, EDGE_FT);
