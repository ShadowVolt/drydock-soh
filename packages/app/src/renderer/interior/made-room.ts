// SPDX-License-Identifier: MIT
// The end every tool that makes a room shares: the user's settings for a new room, one undo step, and the new room picked.
import type * as api from '@drydock-soh/core/api';
import type { RoomId } from '../../shared/interior-protocol';
import type { StatusFn } from '../status-message';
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
 * Makes the room, or the two of both sides, that `edit` gives from the options a new room has, and picks it; of two twins made at once, the first. Null when none was made: the question about walls was
 * closed, the design moved on meanwhile, or core refused, which the status bar has said.
 * `tells`: who hears what is said in place of the status bar, and the line that core's notes give.
 */
export async function makeOne(d: InteriorDeps, label: string, edit: (o: api.MakeRoomOptions) => api.Edit | readonly api.Edit[], how?: NewRoomHow, tells?: { readonly status: StatusFn; say?(notes: readonly string[]): string | null }): Promise<RoomId | null> {
  const host = d.host();
  const options = await newRoomOptions(d, how);
  if (!options || d.host() !== host) return null;
  const on = tells ? { ctx: { status: tells.status }, state: d.state, host: () => d.host() } : d;
  return (await roomsMade(d, () => commitRooms(on, label, [], [edit(options)].flat(), tells?.say)))[0] ?? null;
}
