// SPDX-License-Identifier: MIT
// The older edits know nothing of the rooms Drydock keeps: on such a room they cut a wall or make it again behind the
// record's back, and it stops following the room with nothing said. Claude's edits are refused there, whether they come
// as a tool, in apply_edits or from a script.
import type { Edit } from '@drydock-soh/core/api';
import type { Pair } from './questions';
import { recordsOf, roomsOf } from './tools/room-tool';
import { ToolRefused } from './tool';
import { scriptName } from './names';

const OUTSIDE = "join_rooms with to 'outside', or add_entrance for a hatch with its way down";
/** Each such edit: the parts it names that may be a room's, and what to do in its place. */
const OLD: Readonly<Record<string, readonly [(args: readonly unknown[]) => readonly unknown[], string]>> = {
  addDoorBetween: [(a) => [a[0], a[1]], `join_rooms with by 'door' joins them (${OUTSIDE}, for a door out of the ship)`],
  addWindow: [(a) => [(a[0] as { room?: unknown } | undefined)?.room], "join_rooms with by 'window' cuts it and keeps it"],
  addWindscreen: [(a) => [(a[0] as { room?: unknown } | undefined)?.room], "join_rooms with by 'window' cuts it and keeps it"],
  editRoom: [(a) => [a[0]], 'set_room_shape (reshapeRoom) changes it'],
  deleteRoom: [(a) => [a[0]], 'delete_room (removeRoom) deletes it'],
};

export function refuseOnKeptRoom({ design, companion }: Pair, edit: Edit): void {
  if (edit?.op === 'setLiftStops' && Array.isArray(edit.args)) {
    const link = Object.entries(recordsOf(companion)?.links ?? {}).find(([, l]) => l.kind === 'lift' && l.part === edit.args[0]);
    if (link) throw new ToolRefused(`${scriptName('setLiftStops')}: part ${String(edit.args[0])} is ${link[0]}, a lift Drydock keeps, and this older edit would move its stops without their doors. set_lift (setLiftLink) changes them; list_rooms with one of its rooms gives the stops it has. Nothing was changed.`);
  }
  const old = edit && Object.hasOwn(OLD, edit.op) ? OLD[edit.op] : undefined;
  if (!old || !Array.isArray(edit.args)) return;
  const ids = old[0](edit.args);
  const records = recordsOf(companion)?.rooms;
  const room = records && roomsOf(design, companion).find((r) => r.key !== null && ids.some((id) => r.parts.includes(id as number) || records[r.key!]!.parts.some((p) => p.part === id)));
  if (room) throw new ToolRefused(`${scriptName(edit.op)}: ${room.name} is a room Drydock keeps, and this older edit would change it without its record, so it would stop following. ${old[1]}. Nothing was changed.`);
}
