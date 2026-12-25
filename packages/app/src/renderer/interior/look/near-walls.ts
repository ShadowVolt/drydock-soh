// SPDX-License-Identifier: MIT
// One always looks in: walls between the eye and a room are neither drawn nor picked, from outside and from inside, in a box, a cylinder and a ball alike. A
// face of a room looks into it, so one that turns its back to the viewer is between them.
//
// The ship's own drawing leaves the backs of faces out, as the game does, and a ray goes through them (view/picking.ts hitsAt, view/room-surfaces.ts bareHit), so
// the near half of a shell is open whichever way one looks. This file has what is left:
// - A room whose down turns isn't cut open from above (floor-cut.ts), so the rooms that stand between it and the eye are left out while it is picked.
// - With a floor shown, the walked spaces, paths and barriers of the rooms on other floors go with their rooms.
// - A room with no walls to see is drawn by its walked space (bare-rooms.ts).
import type * as api from '@drydock-soh/core/api';
import type { RoomListRow } from '../../../shared/interior-protocol';
import { eyeOf } from '../../view/camera-math';
import { gameKinds, onKindsLearned } from '../../view/game-parts';
import { ownBox } from '../../view/part-rows';
import { downOf } from '../../view/room-down';
import type { InteriorDeps, InteriorDrawing } from '../deps';
import type { InteriorChange } from '../state';
import { BareRooms } from './bare-rooms';

/** Whether a face turns its back to the viewer; `toward`: from the face to the viewer. */
export function facesAway(normal: api.Vec3, toward: api.Vec3): boolean {
  return normal[0] * toward[0] + normal[1] * toward[1] + normal[2] * toward[2] < 0;
}

type Bounds = { readonly min: api.Vec3; readonly max: api.Vec3 };
/** Boxes that overlap by less than this only touch, in feet. */
const TOUCH_FT = 0.5;

const holds = (o: Bounds, p: api.Vec3): boolean => p.every((x, k) => x >= o.min[k]! && x <= o.max[k]!);
const around = (o: Bounds, i: Bounds): boolean => [0, 1, 2].every((k) => i.min[k]! >= o.min[k]! - TOUCH_FT && i.max[k]! <= o.max[k]! + TOUCH_FT);
/** Whether the line from `a` to `b` goes through a box. */
function crosses(o: Bounds, a: api.Vec3, b: api.Vec3): boolean {
  let [from, to] = [0, 1];
  for (const k of [0, 1, 2] as const) {
    const [lo, hi] = [o.min[k] + TOUCH_FT, o.max[k] - TOUCH_FT];
    const by = b[k] - a[k];
    if (Math.abs(by) < 1e-9) {
      if (a[k] < lo || a[k] > hi) return false;
      continue;
    }
    const [s, t] = [(lo - a[k]) / by, (hi - a[k]) / by];
    from = Math.max(from, Math.min(s, t));
    to = Math.min(to, Math.max(s, t));
    if (from > to) return false;
  }
  return true;
}

/** The middle of a box, and a place well inside each corner. */
function placesIn(o: Bounds): readonly api.Vec3[] {
  const middle = [0, 1, 2].map((k) => (o.min[k]! + o.max[k]!) / 2) as unknown as api.Vec3;
  return [middle, ...Array.from({ length: 8 }, (_, i) => [0, 1, 2].map((k) => middle[k]! + (i & (1 << k) ? 0.35 : -0.35) * (o.max[k]! - o.min[k]!)) as unknown as api.Vec3)];
}

/**
 * Whether room `other` stands between the eye and `room`. `eyeAt`: where the eye is for a place, as it is another for each in a view without
 * perspective. One that is inside the room, or has the room inside it, never does: it is part of what one looks at.
 */
export function standsBefore(eyeAt: (p: api.Vec3) => api.Vec3, room: Bounds, other: Bounds): boolean {
  if (around(room, other) || around(other, room)) return false;
  const [middle, ...corners] = placesIn(room);
  if (holds(room, eyeAt(middle!))) return false;
  if ([middle!, ...corners].some((p) => crosses(other, eyeAt(p), p))) return true;
  // A small one before a large one can lie between all of those lines: whether one sees the room behind it is asked too.
  const reach = Math.hypot(...room.max.map((x, k) => x - room.min[k]!));
  return placesIn(other).some((p) => {
    const way = eyeAt(p).map((x, k) => p[k]! - x);
    const far = (Math.hypot(...p.map((x, k) => x - middle![k]!)) + reach) / Math.max(Math.hypot(...way), 1e-9);
    return crosses(room, p, p.map((x, k) => x + way[k]! * far) as unknown as api.Vec3);
  });
}

export class NearWalls implements InteriorDrawing {
  private readonly bare: BareRooms;
  private readonly offs: (() => void)[];
  /** The box round each room of a list. */
  private boxes: { readonly of: readonly RoomListRow[]; readonly by: ReadonlyMap<string, Bounds> } | null = null;
  /** The picked room when its down turns, and those between it and the eye by the camera they were found for. */
  private closed: RoomListRow | null = null;
  private seenFrom: unknown = null;

  constructor(private readonly d: InteriorDeps) {
    const { view, moves } = d.ctx;
    this.bare = new BareRooms(d);
    this.offs = [
      // A hull is known to be see-through only once its picture is read.
      onKindsLearned(() => this.leaveOut()),
      moves.onStanding(() => this.leaveOut()),
      // Not while something is held: what one pulls toward must not go.
      view.onDraw(() => {
        if (this.closed && view.viewport.orbit !== this.seenFrom && !d.held.holding) this.leaveOut();
      }),
    ];
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('rooms') || what.has('floor') || what.has('view') || what.has('game') || what.has('design')) this.leaveOut();
    this.bare.update(what);
  }
  dispose(): void {
    for (const off of this.offs.splice(0)) off();
    this.bare.dispose();
    this.d.ctx.view.scene.leaveOtherFloors(new Set());
  }

  private leaveOut(): void {
    const { state, ctx } = this.d;
    const { design, companion } = this.d.host();
    const { view, moves } = ctx;
    const ids = new Set<number>();
    const rows = state.view?.rooms ?? [];
    const active = state.activeRoom === null ? null : state.row(state.activeRoom);
    const surface = this.d.surface();
    this.closed = active && !surface && downOf(design, active.parts).kind === 'turns' ? active : null;
    this.seenFrom = view.viewport.orbit;
    // Whoever stands in the ship sees all of it.
    if (moves.standingEye === null) {
      if (surface && surface.up[2] > 1 - 1e-9 && state.floor !== null) {
        const kinds = gameKinds(design, companion);
        for (const r of rows) {
          // A picked room keeps its own. Those over the floor are cut away, and those under it would show their lines through it.
          if (state.rooms.includes(r.id) || state.atFloor(r.id)) continue;
          for (const id of [...r.parts, ...r.contents]) if (kinds.has(id)) ids.add(id);
        }
      }
      for (const r of this.between(rows)) for (const id of [...r.parts, ...r.own, ...r.contents]) ids.add(id);
      if (this.closed) for (const id of [...this.closed.parts, ...this.closed.own, ...this.closed.contents]) ids.delete(id);
    }
    view.scene.leaveOtherFloors(ids);
  }

  /** The rooms between the eye and the picked one. */
  private between(rows: readonly RoomListRow[]): readonly RoomListRow[] {
    const { closed } = this;
    if (!closed) return [];
    const { state, host, ctx } = this.d;
    if (this.boxes?.of !== rows) this.boxes = { of: rows, by: new Map(rows.flatMap((r) => (([b]) => (b ? [[r.id, b] as const] : []))(roomBox(host().design, r)))) };
    const { by } = this.boxes;
    const room = by.get(closed.id);
    if (!room) return [];
    const { orbit } = ctx.view.viewport;
    const eye = eyeOf(orbit);
    // Without perspective one looks along the same way everywhere, from as far off as need be.
    const far = Math.hypot(...room.max.map((x, k) => x - room.min[k]!)) + orbit.distance * 1000;
    const way = eye.map((x, k) => ((x - orbit.target[k]!) / orbit.distance) * far);
    const eyeAt = (p: api.Vec3): api.Vec3 => (orbit.ortho ? [p[0] + way[0]!, p[1] + way[1]!, p[2] + way[2]!] : eye);
    return rows.filter((r) => {
      const b = state.rooms.includes(r.id) ? undefined : by.get(r.id);
      return b !== undefined && standsBefore(eyeAt, room, b);
    });
  }
}

/** The box round a room's walked parts and walls; none for one with nothing in it. */
function roomBox(d: api.Design, r: RoomListRow): readonly Bounds[] {
  const all = [...new Set([...r.parts, ...r.own])].flatMap((id) => ownBox(d, id) ?? []);
  if (!all.length) return [];
  const by = (f: (...x: number[]) => number, end: 'min' | 'max'): api.Vec3 => [0, 1, 2].map((k) => f(...all.map((b) => b[end][k]!))) as unknown as api.Vec3;
  return [{ min: by(Math.min, 'min'), max: by(Math.max, 'max') }];
}
