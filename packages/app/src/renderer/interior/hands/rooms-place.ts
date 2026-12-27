// SPDX-License-Identifier: MIT
// Where rooms are, as their records have them: the frame and the box of those picked, their corners, and their outlines as lines in the ship. Nothing here asks the worker.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { platformOf, roomRefOf, type RoomId } from '../../../shared/interior-protocol';
import { alongSide, between } from '../../../shared/joint-math';
import { runLength, sectionAt } from '../../../shared/run-length';
import type { InteriorDeps } from '../deps';
import { boxLines, column, cross, dot, heightOf, into, isDome, minus, pieceLines, piecesIn, placed, plus, shifted, size, turnedAbout, wallTop } from '../draw';
import { spaceLines } from '../look/space-lines';
import { rowOf } from '../../view/part-rows';

/** Some rooms as one: the active one's frame, and the box round them all in it. */
export interface RoomsPlace {
  readonly frame: api.Mat4;
  readonly min: api.Vec3;
  readonly max: api.Vec3;
  /** The middle of the floor, which a turn goes about. */
  readonly at: api.Vec3;
  readonly up: api.Vec3;
}

export const recordOf = (d: Pick<InteriorDeps, 'host'>, id: RoomId): api.RoomRecord | undefined => d.host().companion.rooms?.rooms[id];

/** Whether a hallway that is closed to a ring turns its floor into its ceiling where the ends meet: its legs roll by half a turn in all, or by three. With no down of its own there is none to turn over. */
export function turnsOver(r: api.RoomRecord | undefined, space: 'seen' | 'walked' = 'seen'): boolean {
  const own = space === 'walked' && r && typeof r.walked === 'object' ? r.walked : r?.seen;
  if (!r || own?.kind !== 'run' || (r.gravity.length > 0 && r.gravity.every((g) => g.mode === 'none'))) return false;
  const halves = Math.round(own.run.legs.reduce((n, l) => n + (l.roll ?? 0), 0) / Math.PI);
  return halves % 2 !== 0;
}

/** Null when none of them is drawn or recorded. */
export function placeOf(d: InteriorDeps, rooms: readonly RoomId[]): RoomsPlace | null {
  const active = rooms.at(-1);
  if (active === undefined) return null;
  const points = rooms.flatMap((id) => cornersOf(d, id));
  if (!points.length) return null;
  const frame = recordOf(d, active)?.frame ?? shifted([0, 0, 0]);
  const { min, max } = extent(points.map((p) => into(frame, p)));
  return { frame, min, max, at: placed(frame, [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2, min[2]]), up: column(frame, 2) };
}

/** The box round some places, each in the same frame. */
export function extent(points: readonly api.Vec3[]): api.Box {
  const min: [number, number, number] = [Infinity, Infinity, Infinity];
  const max: [number, number, number] = [-Infinity, -Infinity, -Infinity];
  for (const p of points)
    for (const k of [0, 1, 2] as const) {
      min[k] = Math.min(min[k], p[k]);
      max[k] = Math.max(max[k], p[k]);
    }
  return { min, max };
}

/** What a room is drawn by: its pieces, its hallway's path, or for a model and the hull's inside the pieces people walk in. */
const drawnPieces = (r: api.RoomRecord): readonly api.Piece[] => {
  const seen = piecesIn(r.seen);
  return seen.length ? seen : piecesIn(r.walked);
};

/** A room's corners in the ship, floor and top: as recorded, or of the box round its parts. */
export function cornersOf(d: InteriorDeps, id: RoomId): readonly api.Vec3[] {
  const r = recordOf(d, id);
  if (r?.seen.kind === 'run' && !r.seen.run.down) return runLines(r.frame, r.seen.run).flat();
  if (r) {
    const pieces = drawnPieces(r);
    if (pieces.length) return pieces.flatMap((p) => p.outline.flatMap((c) => [heightOf(p.floor, c.at), wallTop(p.ceiling, c.at) + (isDome(p.ceiling) ? p.ceiling.rise : 0)].map((z) => placed(r.frame, [c.at[0], c.at[1], z]))));
  }
  return partsBox(d, id).flat();
}

/** Of a room that is a model or the hull's own inside: the edges of the space where people can be. What it keeps besides is a lamp or a barrier, which says nothing of where it is. */
function walkedLines(d: InteriorDeps, r: api.RoomRecord | undefined): readonly (readonly api.Vec3[])[] | null {
  if (r?.seen.kind !== 'hull' && r?.seen.kind !== 'parts') return null;
  const lines = spaceLines(d.host().design, r.parts.flatMap((p) => (p.job === 'walked' && p.part !== null ? [p.part] : [])));
  return lines.length ? lines : null;
}

/** A room's outline in the ship. Of a platform it is the floor's: over it there are neither walls nor a ceiling. */
export function outlineOf(d: InteriorDeps, id: RoomId): readonly (readonly api.Vec3[])[] {
  const r = recordOf(d, id);
  if (r?.seen.kind === 'run' && (!r.seen.run.down || r.seen.run.down.kind === 'line')) return runLines(r.frame, r.seen.run);
  const pieces = r ? drawnPieces(r) : [];
  if (r && platformOf(r)) return pieces.flatMap((p) => pieceLines(r.frame, p).slice(0, 1));
  return r && pieces.length ? pieces.flatMap((p) => pieceLines(r.frame, p)) : (walkedLines(d, r) ?? partsBox(d, id));
}

/** `ids` without the barriers: an unseen one reaches past its room to hold people in, and says nothing of where the room is or how large. */
export const unbarred = (design: api.Design, ids: readonly number[]): number[] => ids.filter((id) => rowOf(design, id)?.type !== api.PART_TYPES.Barrier);

function partsBox(d: InteriorDeps, id: RoomId): api.Vec3[][] {
  const row = d.state.row(id);
  const { scene } = d.ctx.view;
  const box = row && (scene.boxOf(unbarred(d.host().design, row.own)) ?? scene.boxOf(row.parts));
  return box ? boxLines(box) : [];
}

/** Where a room moves with what looks for something to catch on: its corners and the middles of its walls, on its floor. */
export function anchorsOf(d: InteriorDeps, id: RoomId): readonly api.Vec3[] {
  const r = recordOf(d, id);
  return !r ? [] : piecesIn(r.seen).flatMap((p) => p.outline.flatMap((c, i) => {
    const n = p.outline[(i + 1) % p.outline.length]!.at;
    const m: api.Vec2 = [(c.at[0] + n[0]) / 2, (c.at[1] + n[1]) / 2];
    return [c.at, m].map((at) => placed(r.frame, [at[0], at[1], heightOf(p.floor, at)]));
  }));
}

/** A bend and a twist are drawn in so many stretches a leg. */
const STRETCHES = 16;
/** How far along its roll a leg is, `t` of its way in (rust/src/interior/runs.rs `roll_at`). */
const eased = (t: number): number => t * t * (3 - 2 * t);

/** The long edges of a hallway, one for each corner of its section, and its two ends, turned as its legs roll. */
export function runLines(frame: api.Mat4, run: api.Run): api.Vec3[][] {
  const rails: api.Vec3[][] = sectionAt(run, 0).map(() => []);
  let from = run.start;
  let roll = 0;
  const middle: { readonly p: api.Vec3; readonly roll: number }[] = [{ p: from, roll }];
  const [long, far] = [runLength(run) || 1, [0]];
  for (const l of run.legs) {
    const n = l.bulge || l.roll || run.shape ? STRETCHES : 1;
    const [so, its] = [far.at(-1)!, runLength({ ...run, start: from, legs: [l] })];
    for (let k = 1; k <= n; k++) {
      const [x, y] = alongSide([from[0], from[1]], [l.to[0], l.to[1]], l.bulge ?? 0, k / n);
      far.push(so + (its * k) / n);
      middle.push({ p: [x, y, between(from, l.to, k / n)[2]], roll: roll + (l.roll ?? 0) * eased(k / n) });
    }
    from = l.to;
    roll += l.roll ?? 0;
  }
  const h = run.height / 2;
  const round = run.down?.kind === 'line' ? run.down : null;
  middle.forEach(({ p, roll: a }, i) => {
    const section = sectionAt(run, far[i]! / long);
    if (round) {
      // Bent up or down: the path is its floor's middle, up is toward the line its down goes by or away from it, and it is as wide as it goes along that line.
      const u = plus([0, 0, 0], round.along, 1 / size(round.along));
      const off = minus(p, round.at);
      const out = plus(off, u, -dot(off, u));
      const v = plus([0, 0, 0], out, (round.to === 'out' ? -1 : 1) / (size(out) || 1));
      section.forEach(([x, y], k) => rails[k]!.push(placed(frame, plus(plus(p, u, x), v, y))));
      return;
    }
    // At a corner the section stands half way between the two stretches; round a closed one the last is beside the first.
    const [b, c] = [middle[i - 1] ?? (run.closed ? middle.at(-2) : undefined), middle[i + 1] ?? (run.closed ? middle[1] : undefined)];
    const way = minus((c ?? { p }).p, (b ?? { p }).p);
    const flat = Math.hypot(way[0], way[1]) || 1;
    const side: api.Vec3 = [-way[1] / flat, way[0] / flat, 0];
    const t = size(way) || 1;
    const along: api.Vec3 = [way[0] / t, way[1] / t, way[2] / t];
    const up = cross(along, side);
    const [cos, sin] = [Math.cos(a), Math.sin(a)];
    const u = plus(plus([0, 0, 0], side, cos), up, sin);
    const v = plus(plus([0, 0, 0], up, cos), side, -sin);
    const mid = plus(p, [0, 0, 1], h);
    section.forEach(([x, y], k) => rails[k]!.push(placed(frame, plus(plus(mid, u, x), v, y - h))));
  });
  const end = (i: 0 | -1): api.Vec3[] => [...rails, rails[0]!].map((r) => r.at(i)!);
  return [...rails, ...(run.closed ? [] : [end(0), end(-1)])];
}

/** How near two ways of up are to be opposite, and how far one room may reach into another and still stand on it. */
const OPPOSITE = -0.999;
const TOUCH_FT = 0.05;

/** What is left between the two ceilings: people can be up to a third of a foot under each, and the game sees through less than a foot from one such space to the next (the check floor-thin). */
const SLAB_FT = 0.35;

/** A room whose ceiling others stand on with theirs, and how far they go for that. */
export interface OnCeiling {
  readonly by: api.Vec3;
  readonly room: RoomId;
}

/**
 * Rooms that hang upside down over another once `m` has moved them: how far they go, along that room's up, so that they stand on its ceiling with theirs. Null where
 * nothing of the kind is there. A turn takes those that stood over the other and now reach into it. A move (`nearFt` given) takes those that come over it, from
 * whatever height they were at; those that were over or under it already only within `nearFt`, or nobody could take them away from there.
 */
export function ceilingUnder(d: InteriorDeps, rooms: readonly RoomId[], m: api.Mat4, nearFt?: number): OnCeiling | null {
  const active = rooms.at(-1);
  const own = active === undefined ? undefined : recordOf(d, active);
  if (!own) return null;
  const up = turned(m, column(own.frame, 2));
  const points = rooms.flatMap((r) => cornersOf(d, r));
  let best: { readonly by: number; readonly up: api.Vec3; readonly room: RoomId } | null = null;
  for (const [id, r] of Object.entries(d.host().companion.rooms?.rooms ?? {})) {
    if (rooms.includes(id) || dot(up, column(r.frame, 2)) > OPPOSITE) continue;
    const there = cornersOf(d, id);
    if (!there.length) continue;
    const box = extent(there.map((p) => into(r.frame, p)));
    const was = extent(points.map((p) => into(r.frame, p)));
    const now = extent(points.map((p) => into(r.frame, placed(m, p))));
    const beside = (b: api.Box): boolean => ([0, 1] as const).some((k) => b.min[k] >= box.max[k] - TOUCH_FT || b.max[k] <= box.min[k] + TOUCH_FT);
    if (beside(now)) continue;
    const by = box.max[2] - now.min[2];
    if (nearFt === undefined) {
      if (was.min[2] < box.max[2] - TOUCH_FT || now.min[2] >= box.max[2] || now.max[2] <= box.min[2]) continue;
    } else if (Math.abs(by) > (beside(was) ? Math.max(nearFt, box.max[2] - box.min[2] + now.max[2] - now.min[2] + TOUCH_FT) : nearFt)) continue;
    // Out of all it reaches into, or to the nearest.
    if (!best || (nearFt === undefined ? by > best.by : Math.abs(by) < Math.abs(best.by))) best = { by, up: column(r.frame, 2), room: id };
  }
  return best && { by: plus([0, 0, 0], best.up, best.by + SLAB_FT), room: best.room };
}

/** How far rooms turned by `m` into the one they stood over go for that; the card asks it as well. */
export const overAnother = (d: InteriorDeps, rooms: readonly RoomId[], m: api.Mat4): api.Vec3 | null => ceilingUnder(d, rooms, m)?.by ?? null;

/** Half a turn of rooms about the middle of the box round them, so that they hang where they stood; null when none of them is drawn or recorded. */
export function upsideDown(d: InteriorDeps, rooms: readonly RoomId[]): api.Mat4 | null {
  const p = placeOf(d, rooms);
  return p && turnedAbout(placed(p.frame, [(p.min[0] + p.max[0]) / 2, (p.min[1] + p.max[1]) / 2, (p.min[2] + p.max[2]) / 2]), column(p.frame, 0), 180);
}

/** A way turned by `m`. */
export const turned = (m: api.Mat4, v: api.Vec3): api.Vec3 => minus(placed(m, v), placed(m, [0, 0, 0]));

/** The smallest room that all of `id` stands in, and that isn't cut out for it yet; null for none. */
export function roomAround(d: InteriorDeps, id: RoomId): RoomId | null {
  const e = d.host().companion.rooms;
  const own = cornersOf(d, id);
  if (!e || !own.length) return null;
  let best: { readonly id: RoomId; readonly size: number } | null = null;
  for (const [key, r] of Object.entries(e.rooms)) {
    if (key === id || r.inside.includes(id)) continue;
    const there = cornersOf(d, key);
    if (!there.length) continue;
    const box = extent(there.map((p) => into(r.frame, p)));
    const at = extent(own.map((p) => into(r.frame, p)));
    if (([0, 1, 2] as const).some((k) => at.min[k] < box.min[k] - TOUCH_FT || at.max[k] > box.max[k] + TOUCH_FT)) continue;
    const volume = ([0, 1, 2] as const).reduce<number>((n, k) => n * (box.max[k] - box.min[k]), 1);
    if (!best || volume < best.size) best = { id: key, size: volume };
  }
  return best?.id ?? null;
}

export const refsOf = (rooms: readonly RoomId[]): readonly api.RoomRef[] => rooms.map(roomRefOf);

/** A flat loop's triangles, three corners each; empty for one that isn't a loop. */
export function loopFaces(loop: readonly api.Vec3[]): api.Vec3[] {
  const n = loop.length;
  const closed = n > 3 && size(minus(loop[0]!, loop[n - 1]!)) < 1e-6 ? loop.slice(0, -1) : loop;
  if (closed.length < 3) return [];
  // Newell's normal: right for a loop that bends in as well.
  let normal: api.Vec3 = [0, 0, 0];
  closed.forEach((a, i) => (normal = plus(normal, cross(minus(a, closed[0]!), minus(closed[(i + 1) % closed.length]!, closed[0]!)))));
  const l = size(normal);
  if (!(l > 1e-9)) return [];
  const z = plus([0, 0, 0], normal, 1 / l);
  const x0 = cross(Math.abs(z[2]) < 0.9 ? [0, 0, 1] : [1, 0, 0], z);
  const x = plus([0, 0, 0], x0, 1 / size(x0));
  const y = cross(z, x);
  const flat = closed.map((p) => new THREE.Vector2(dot(p, x), dot(p, y)));
  return THREE.ShapeUtils.triangulateShape(flat, []).flatMap((t) => t.map((i) => closed[i!]!));
}
