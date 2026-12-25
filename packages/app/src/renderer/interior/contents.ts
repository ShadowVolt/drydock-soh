// SPDX-License-Identifier: MIT
// What stands in rooms, as the Interior tab takes it: the picked parts that are things and not a room's own walls, the room
// they stand in, and their box. Placing, arranging and the contents panel ask here.
import * as api from '@drydock-soh/core/api';
import { roomRefOf, type RoomListRow } from '../../shared/interior-protocol';
import { rowOf } from '../view/part-rows';
import type { InteriorDeps } from './deps';

/**
 * The picked parts that can be placed and arranged, first picked first: none while any of them is a hull or one of a room's
 * own parts, which are the room's shape and not things in it.
 */
export function pickedThings(d: Pick<InteriorDeps, 'ctx' | 'state' | 'host'>): readonly number[] {
  const { ids } = d.ctx.selection;
  if (!ids.length) return ids;
  const own = new Set((d.state.view?.rooms ?? []).flatMap((r) => r.own));
  const { design } = d.host();
  return ids.some((id) => own.has(id) || rowOf(design, id)?.type === api.PART_TYPES.Hull) ? [] : ids;
}

/** The room a part stands in; null for none. */
export function roomOfThing(d: InteriorDeps, id: number): RoomListRow | null {
  return d.state.view?.rooms.find((r) => r.contents.includes(id)) ?? null;
}
export const thingRoomRef = (row: RoomListRow): api.RoomRef => roomRefOf(row.id);

/** The middle of the box round `ids` as they are drawn, and its size along the ship's axes; null when nothing of them is drawn. */
export function boxAbout(d: InteriorDeps, ids: readonly number[]): { readonly mid: api.Vec3; readonly size: api.Vec3; readonly min: api.Vec3; readonly max: api.Vec3 } | null {
  const b = d.ctx.view.scene.boxOf(ids);
  if (!b) return null;
  const at = (i: 0 | 1 | 2): number => (b.min[i] + b.max[i]) / 2;
  return { mid: [at(0), at(1), at(2)], size: [b.max[0] - b.min[0], b.max[1] - b.min[1], b.max[2] - b.min[2]], min: b.min, max: b.max };
}

/** The twelve edges of a box, as strokes for a mark. */
export function boxEdges(min: api.Vec3, max: api.Vec3): api.Vec3[][] {
  const c = (i: number): api.Vec3 => [i & 1 ? max[0] : min[0], i & 2 ? max[1] : min[1], i & 4 ? max[2] : min[2]];
  return [[0, 1], [2, 3], [4, 5], [6, 7], [0, 2], [1, 3], [4, 6], [5, 7], [0, 4], [1, 5], [2, 6], [3, 7]].map(([a, b]) => [c(a!), c(b!)]);
}
