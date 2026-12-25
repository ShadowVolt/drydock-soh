// SPDX-License-Identifier: MIT
// The end every tool that makes a room shares: the user's settings for a new room, one undo step, and the new room picked.
import type * as api from '@drydock-soh/core/api';
import type { RoomId } from '../../shared/interior-protocol';
import type { InteriorDeps } from './deps';
import { newRoomOptions, type NewRoomHow } from './new-room';
import { commitRooms } from './room-edits';

/** Runs `step`, picks the room it made and answers every room it made, by key; of two twins the picked one is the first. None when it made none, or another design is open since. */
async function roomsMade(d: InteriorDeps, step: () => Promise<boolean>): Promise<readonly RoomId[]> {
  const host = d.host();
  const before = new Set(Object.keys(host.companion.rooms?.rooms ?? {}));
  if (!(await step()) || d.host() !== host) return [];
  const made = Object.keys(host.companion.rooms?.rooms ?? {}).filter((k) => !before.has(k));
  if (made.length) d.state.pickRooms([made[0]!]);
  return made;
}

/**
 * Makes the room `edit` gives from the options a new room has, and picks it; of two twins made at once, the first. Null when none was made: the question about walls was
 * closed, the design moved on meanwhile, or core refused, which the status bar has said.
 */
export async function makeOne(d: InteriorDeps, label: string, edit: (o: api.MakeRoomOptions) => api.Edit, how?: NewRoomHow): Promise<RoomId | null> {
  const host = d.host();
  const options = await newRoomOptions(d, how);
  if (!options || d.host() !== host) return null;
  return (await roomsMade(d, () => commitRooms(d, label, [], [edit(options)])))[0] ?? null;
}
