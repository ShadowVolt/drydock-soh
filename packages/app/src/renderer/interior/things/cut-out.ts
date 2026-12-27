// SPDX-License-Identifier: MIT
// Cut Out of Room: what a shape takes up becomes a part of the room it stands in or reaches into, a niche or a recess in its walls, floor or ceiling. It is the hull's Cut
// (cutPart, interior/body_room.rs `cut_room`) on the room's own shape; the shape goes with the cut and can be opened again there in edit mode.
import * as api from '@drydock-soh/core/api';
import { platformOf, roomRefOf, type RoomId } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { keptRoomOf, roomPartOf } from '../../model/body/room-net';
import { rowOf } from '../../view/part-rows';
import { roomOfThing } from '../contents';
import type { InteriorDeps } from '../deps';
import { recordOf, unbarred } from '../hands/rooms-place';
import { commitRooms } from '../room-edits';

/**
 * The room that part `id` would be cut out of: the one it stands in, or else, for a Mesh part, the one whose box it reaches farthest into. A Hull part that stands in no room is
 * the ship's outside, and a platform is nothing to cut. Null for what is no plain shape, and where no room is.
 */
export function roomToCut(d: InteriorDeps, id: number): RoomId | null {
  const kind = rowOf(d.host().design, id)?.typeName;
  if (kind !== 'Mesh' && kind !== 'Hull') return null;
  const can = (room: RoomId): boolean => {
    const r = recordOf(d, room);
    const part = r && roomPartOf(r);
    return !platformOf(r) && part !== null && part !== undefined && keptRoomOf(d.host().companion, part) !== null;
  };
  const own = roomOfThing(d, id);
  if (own && can(own.id)) return own.id;
  if (kind === 'Hull') return null;
  const { scene } = d.ctx.view;
  const box = scene.boxOf([id]);
  if (!box) return null;
  let best: { readonly room: RoomId; readonly by: number } | null = null;
  for (const row of d.state.view?.rooms ?? []) {
    const b = can(row.id) ? scene.boxOf(unbarred(d.host().design, row.own)) : null;
    if (!b) continue;
    const by = ([0, 1, 2] as const).reduce<number>((v, k) => v * Math.max(0, Math.min(box.max[k]!, b.max[k]!) - Math.max(box.min[k]!, b.min[k]!)), 1);
    if (by > 1e-6 && (!best || by > best.by)) best = { room: row.id, by };
  }
  return best?.room ?? null;
}

/** One step: the room is larger by the shape, which goes with the cut. False when nothing came of it, which the status bar has said. */
export async function cutOutOfRoom(d: InteriorDeps, id: number): Promise<boolean> {
  const room = roomToCut(d, id);
  const r = room === null ? null : recordOf(d, room);
  const part = r && roomPartOf(r);
  if (room === null || !r || part === null || part === undefined) return false;
  const ref = roomRefOf(room);
  const made = await commitRooms(d, TEXT.interior.things.cutOut.label, [room], [...(r.seen.kind === 'body' ? [] : [api.roomToBody(ref)]), api.cutPart(part, { part: id }, { mode: 'pocket' })]);
  if (made) d.state.pickRooms([room]);
  return made;
}
