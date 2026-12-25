// SPDX-License-Identifier: MIT
// How a room lies in the ship: upright, on its side, upside down, or at a slant; and the one step that lays it another way, about the middle of its floor. The hands turn a room
// by any angle (../hands/rooms-session.ts); this is for the three that are meant most.
import * as api from '@drydock-soh/core/api';
import { roomRefOf, type RoomId } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import type { InteriorDeps } from '../deps';
import { column, cross, dot, shifted, size, times, turnedAbout } from '../draw';
import { overAnother, placeOf, recordOf } from '../hands/rooms-place';
import { commitRooms } from '../room-edits';

export type Lie = 'upright' | 'side' | 'upside';
const UP: api.Vec3 = [0, 0, 1];
/** Nearer than this it lies as the word says. */
const NEAR_DEG = 0.05;
const DEG: Readonly<Record<Lie, number>> = { upright: 0, side: 90, upside: 180 };

/** How far a room's up is from the ship's, in degrees. */
export function tiltOf(frame: api.Mat4): number {
  const up = column(frame, 2);
  return (Math.atan2(size(cross(up, UP)), dot(up, UP)) * 180) / Math.PI;
}
/** The word for it; null for a slant. */
export const lieOf = (frame: api.Mat4): Lie | null => (['upright', 'side', 'upside'] as const).find((k) => Math.abs(tiltOf(frame) - DEG[k]) < NEAR_DEG) ?? null;

/** The least turn about `at` that lays a room of this frame so; a room that stands straight or on its head goes over about its own length. */
export function layTurn(frame: api.Mat4, at: api.Vec3, lie: Lie): api.Mat4 {
  const over = cross(column(frame, 2), UP);
  const l = size(over);
  // About the level line that the room is tilted round, the way that rights it.
  const axis: api.Vec3 = l < 1e-6 ? column(frame, 1) : [over[0] / l, over[1] / l, over[2] / l];
  return turnedAbout(at, axis, tiltOf(frame) - DEG[lie]);
}

/** Lays the room so, as one step. Hung upside down into a room it stood over, it stands on that one's ceiling, as when it is turned by hand. */
export async function layRoom(d: InteriorDeps, room: RoomId, lie: Lie): Promise<boolean> {
  const [frame, place] = [recordOf(d, room)?.frame, placeOf(d, [room])];
  if (!frame || !place || lieOf(frame) === lie) return false;
  const m = layTurn(frame, place.at, lie);
  const by = d.state.snap ? overAnother(d, [room], m) : null;
  return commitRooms(d, TEXT.interior.hands.label.turn(1), [room], [api.moveRooms([roomRefOf(room)], by ? times(shifted(by), m) : m)]);
}
