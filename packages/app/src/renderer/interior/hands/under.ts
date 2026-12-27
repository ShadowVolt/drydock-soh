// SPDX-License-Identifier: MIT
// What of a room lies under the pointer: the place the view's ray meets first, and the thing the core says is there. The wall of a room counts, drawn or not; what stands in a
// room is no part of it and is left to whoever has things. It is asked in the page, by the record alone, so it can be asked at each move of the pointer.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { roomRefOf, type RoomId } from '../../../shared/interior-protocol';
import { surfaceHit } from '../../view/landing';
import { drawnInView, hitsAt } from '../../view/picking';
import { bareHit } from '../../view/room-surfaces';
import { castInAndOut, castOnce, type Cast } from '../../view/ship-ray';
import type { InteriorDeps, Px } from '../deps';
import { minus, plus, pxBetween, size } from '../draw';
import { SNAP_PX } from '../snaps';
import { roomOfGrab } from './held';

/** The least size on the screen at which a thing is offered by itself; below it only its room is. */
export const LEAST_PX = 14;

export interface Under {
  readonly room: RoomId;
  /** Null: nothing there is large enough, and only the room as a whole is offered. */
  readonly grab: api.Grab | null;
  /** The place met. */
  readonly at: api.Vec3;
}

/** The lines a thing is taken by even a little beside them, where the pointer meets what lies far behind. */
const LINES: ReadonlySet<api.Held> = new Set<api.Held>(['edge', 'rim', 'sill', 'break', 'post']);

/** The answer of a question that may find the core with nothing to say of a record: null, and the pointer goes on. */
function asked<T>(fn: () => T | null): T | null {
  try {
    return fn();
  } catch (e) {
    console.warn('what is there could not be told', e);
    return null;
  }
}

type SpaceOf = InteriorDeps['state']['space'];
/** The question for a thing of one of a room's spaces: of both it is asked as of the one that is seen. */
const inSpace = (space: SpaceOf): Pick<api.GrabAsk, 'space'> => (space === 'both' ? {} : { space });
/** A thing of what one sees, meant alone, says so: the core marks only the other space. */
export const alone = (g: api.Grab | null, space: SpaceOf): api.Grab | null => (g && space === 'seen' ? { ...g, space } : g);

/** `g` as the ship has it now, by its name; null when it is gone. `whole`, `stretch`, `space`: with these instead of its own. */
export function again(d: InteriorDeps, g: api.Grab, o: { readonly whole?: boolean; readonly stretch?: api.Vec2; readonly space?: SpaceOf } = {}): api.Grab | null {
  const { design, companion } = d.host();
  const whole = o.whole ?? g.whole;
  const space = o.space ?? g.space ?? 'both';
  return alone(asked(() => api.roomGrab(design, companion, {
    at: g.at, toward: [-g.out[0], -g.out[1], -g.out[2]], nearFt: 0, room: g.room, of: g.of,
    ...(whole ? { whole: true } : { stretch: o.stretch ?? g.stretch }), ...inSpace(space),
  })), space);
}

/** The thing of a room by its name alone, as the dots of a hallway ask for its legs. */
export function named(d: InteriorDeps, room: RoomId, of: string, near: api.Vec3): api.Grab | null {
  const { design, companion } = d.host();
  const { space } = d.state;
  return alone(asked(() => api.roomGrab(design, companion, { at: near, toward: [0, 0, 1], nearFt: 0, room: roomRefOf(room), of, ...inSpace(space) })), space);
}

/** How long a thing is on the screen: the longest of its lines, corner to corner. */
export function sizeOnScreen(d: InteriorDeps, g: Pick<api.Grab, 'lines'>): number {
  const v = d.ctx.view.viewport;
  return Math.max(0, ...g.lines.map((l) => {
    const px = l.filter((p) => v.inFront(p)).map((p) => v.project(p));
    const across = (i: 0 | 1): number => Math.max(...px.map((p) => p[i])) - Math.min(...px.map((p) => p[i]));
    return px.length > 1 ? Math.hypot(across(0), across(1)) : 0;
  }));
}

/** How far on the screen the edges of a surface reach over it: SNAP_PX, but of one that is small there no more than a quarter of its width, or nothing were left to take it by itself. */
export function edgeReach(d: InteriorDeps, g: Pick<api.Grab, 'lines'>): number {
  const v = d.ctx.view.viewport;
  const lines = g.lines.map((l) => l.filter((p) => v.inFront(p)).map((p) => v.project(p)));
  const all = lines.flat();
  // Its width is the least there is square to one of its sides, so that one that lies aslant counts as narrow as it is.
  let least = Infinity;
  for (const l of lines) {
    for (let i = 1; i < l.length; i++) {
      const [x, y] = [l[i]![0] - l[i - 1]![0], l[i]![1] - l[i - 1]![1]];
      const n = Math.hypot(x, y);
      if (n < 1e-6) continue;
      const off = all.map((p) => (p[0] * y - p[1] * x) / n);
      least = Math.min(least, Math.max(...off) - Math.min(...off));
    }
  }
  return Math.min(SNAP_PX, least / 4);
}

/** How far `px` is from the lines of a thing, in pixels. */
export function pxFrom(d: InteriorDeps, g: Pick<api.Grab, 'lines'>, px: Px): number {
  const v = d.ctx.view.viewport;
  let far = Infinity;
  for (const l of g.lines) {
    for (let i = 1; i < l.length; i++) {
      if (!v.inFront(l[i - 1]!) || !v.inFront(l[i]!)) continue;
      const [a, b] = [v.project(l[i - 1]!), v.project(l[i]!)];
      const way: Px = [b[0] - a[0], b[1] - a[1]];
      const s = way[0] * way[0] + way[1] * way[1];
      const t = s > 0 ? Math.max(0, Math.min(1, ((px[0] - a[0]) * way[0] + (px[1] - a[1]) * way[1]) / s)) : 0;
      far = Math.min(far, pxBetween(px, [a[0] + way[0] * t, a[1] + way[1] * t]));
    }
  }
  return far;
}

/** What the view's ray at `px` meets that can be taken: a part, or a wall of a room that nothing is drawn on. What is only seen through, as the hull is while it is glass, isn't met. */
export function metAt(d: InteriorDeps, px: Px): ReturnType<typeof surfaceHit> {
  const { view } = d.ctx;
  const ray = view.viewport.ray(px);
  const skip = view.shown.unpickable();
  const cast = castOnce(view.scene, ray);
  const hit = surfaceHit(view.scene, ray, skip, d.host().companion.rooms ?? null, cast);
  return hit && 'part' in hit && !hitsAt(view.scene, ray, skip, cast).includes(hit.part) ? null : hit;
}

/** A place where the view's ray meets a room, so far from the eye. */
interface RoomMet {
  readonly room: RoomId;
  readonly point: api.Vec3;
  readonly at: number;
}

/**
 * The walls of the rooms made of a hull part that the ray meets, nearer than `within`: of each room the first place where it goes out through a face of the room's parts, so where it
 * meets one from inside. No room has such a part as its own, and one that is glass isn't met, so metAt knows nothing of it. A part's box is tried before its faces.
 */
function hullWalls(d: InteriorDeps, ray: THREE.Ray, within = Infinity): readonly RoomMet[] {
  const { scene } = d.ctx.view;
  const planes = scene.clipPlanes();
  const at = new THREE.Vector3();
  const box = new THREE.Box3();
  const met: RoomMet[] = [];
  for (const [room, r] of Object.entries(d.host().companion.rooms?.rooms ?? {})) {
    const walked = r.walked !== null && r.walked !== 'seen' ? r.walked : null;
    const of = walked?.kind === 'filled' ? walked.of : r.seen.kind === 'hull' ? r.seen.ids : [];
    let best: RoomMet | null = null;
    for (const id of of) {
      const part = scene.object(id);
      if (!part || !ray.intersectsBox(box.setFromObject(part))) continue;
      const out = castInAndOut(part, ray).find((h) => !h.into && planes.every((p) => p.distanceToPoint(ray.at(h.at, at)) >= 0));
      if (out && out.at < (best?.at ?? within)) best = { room, point: ray.at(out.at, at).toArray() as unknown as api.Vec3, at: out.at };
    }
    if (best) met.push(best);
  }
  return met.sort((a, b) => a.at - b.at);
}

/** The rooms that the view's ray at `px` goes through, by the walls, floors and ceilings that it meets from inside, drawn, as glass or not at all: nearest first, each once. */
export function roomsAlong(d: InteriorDeps, px: Px, cast?: Cast): readonly Pick<RoomMet, 'room' | 'at'>[] {
  const { scene, viewport, shown } = d.ctx.view;
  const ray = viewport.ray(px);
  const planes = scene.clipPlanes();
  const skip = shown.unpickable();
  const own = new Map((d.state.view?.rooms ?? []).flatMap((r) => r.own.map((id) => [id, r.id] as const)));
  const bare = bareHit(d.host().companion.rooms, ray, (p) => planes.some((x) => x.distanceToPoint(new THREE.Vector3(...p)) < 0));
  const met = [
    ...(cast ?? castOnce(scene, ray))().flatMap((h) => {
      const id = h.object.userData.partId as unknown;
      const room = typeof id === 'number' && !skip.has(id) && scene.gameSide(id) === null ? own.get(id) : undefined;
      return room === undefined || !drawnInView(h.object) || planes.some((p) => p.distanceToPoint(h.point) < 0) ? [] : [{ room, at: h.distance }];
    }),
    ...hullWalls(d, ray),
    ...(bare ? [{ room: bare.room, at: bare.distance }] : []),
  ].sort((a, b) => a.at - b.at);
  return met.filter((m, i) => met.findIndex((x) => x.room === m.room) === i);
}

/** Where else an edge is looked for, and how much nearer to the eye it is than what is met, at least. */
const ROUND: readonly Px[] = [[0, 0.7], [0, -0.7], [0.7, 0], [-0.7, 0]];
const NEARER_FT = 0.5;

/** What is under `px`; null for nothing of a room. `last`: what the pointer was on, which is kept while the pointer is beside its line. */
export function under(d: InteriorDeps, px: Px, last: api.Grab | null): Under | null {
  const ray = d.ctx.view.viewport.ray(px);
  const own = there(d, px);
  // Over a surface that is small on the screen the edges of its own room reach less far; those of another, before or behind it, as far as ever.
  const surface = own === null || 'part' in own || (own.grab && LINES.has(own.grab.held)) ? null : { room: own.room, reach: own.grab ? edgeReach(d, own.grab) : 0 };
  const reach = (g: api.Grab): number => (surface?.room === roomOfGrab(g) ? surface.reach : SNAP_PX);
  const kept = last && LINES.has(last.held) && pxFrom(d, last, px) <= reach(last) ? last : null;
  const beside = (): Under | null => kept && { room: roomOfGrab(kept), grab: kept, at: kept.at };
  const other = own !== null && 'part' in own;
  if (kept && !other && (!own?.grab || !LINES.has(own.grab.held))) return beside();
  if (!other && own?.grab && LINES.has(own.grab.held)) return own;
  // An edge with nothing behind it, or with what lies far behind: it is reached from the other side as well, as far off as from its wall.
  // Only what is nearer to the eye than what is met can end beside the pointer, so on the middle of a wall nothing more is asked.
  const eye = (p: api.Vec3): number => size(minus(p, [ray.origin.x, ray.origin.y, ray.origin.z]));
  // A part that is no room's may begin at the edge itself, as the sides of a shaft do.
  const within = own ? eye(own.at) + (other ? NEARER_FT : -NEARER_FT) : Infinity;
  let best: Under | null = null;
  let far = SNAP_PX;
  for (const [x, y] of ROUND) {
    const u = there(d, [px[0] + x * SNAP_PX, px[1] + y * SNAP_PX], within);
    if (!u || 'part' in u || !u.grab || !LINES.has(u.grab.held)) continue;
    const off = pxFrom(d, u.grab, px);
    if (off < far && off <= reach(u.grab)) [best, far] = [u, off];
  }
  return best ?? (other ? null : own);
}

/** What the view's ray at `px` itself meets: a thing of a room, or a part that is no room's; null for nothing, and for what is `within` or more feet from the eye. */
function there(d: InteriorDeps, px: Px, within = Infinity): Under | { readonly part: number; readonly at: api.Vec3; readonly grab?: undefined } | null {
  const { view, selection } = d.ctx;
  const ray = view.viewport.ray(px);
  const host = d.host();
  const far = (p: api.Vec3): number => size(minus(p, [ray.origin.x, ray.origin.y, ray.origin.z]));
  const met = metAt(d, px);
  const hit = hullWalls(d, ray, met ? far(met.point) : Infinity)[0] ?? met;
  if (!hit || far(hit.point) > within) return null;
  let room: RoomId;
  if ('part' in hit) {
    // A wall that was picked by itself is a part, as anything else that isn't a room.
    const row = selection.ids.includes(hit.part) ? undefined : d.state.view?.rooms.find((r) => r.own.includes(hit.part));
    if (!row) return { part: hit.part, at: hit.point };
    room = row.id;
  } else room = hit.room;
  const space = d.state.activeRoom === room ? d.state.space : 'both';
  const back = minus([ray.origin.x, ray.origin.y, ray.origin.z], hit.point);
  const grab = (nearFt: number): api.Grab | null => alone(asked(() => api.roomGrab(host.design, host.companion, {
    at: hit.point, toward: plus([0, 0, 0], back, 1 / (size(back) || 1)), nearFt, room: roomRefOf(room), ...inSpace(space),
  })), space);
  let g = grab(view.viewport.feetPerPixelAt(hit.point) * SNAP_PX);
  if (g && LINES.has(g.held)) {
    const surface = grab(0);
    if (surface && !LINES.has(surface.held) && pxFrom(d, g, px) > edgeReach(d, surface)) g = surface;
  }
  if (g?.held === 'wall') g = longer(d, g);
  if (g && sizeOnScreen(d, g) < LEAST_PX) return { room, grab: null, at: hit.point };
  return { room, grab: g, at: hit.point };
}

/** A stretch of a wall that is too small on the screen to be taken is taken longer, so a wall is offered from as far off as it can be hit. */
function longer(d: InteriorDeps, g: api.Grab): api.Grab {
  const size = sizeOnScreen(d, g);
  if (size >= LEAST_PX || size <= 0) return g;
  const [a, b] = g.stretch;
  const half = ((b - a) / 2) * ((2 * LEAST_PX) / size);
  return again(d, g, { stretch: [(a + b) / 2 - half, (a + b) / 2 + half] }) ?? g;
}
