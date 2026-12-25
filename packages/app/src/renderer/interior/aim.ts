// SPDX-License-Identifier: MIT
// What Interior's commands act on, whatever tab shows: the picked rooms, else the rooms the picked parts are of. Off the tab the
// newest list may be of an earlier design, so there the design and its record are read; the list says it for certain once a command has it.
import * as api from '@drydock-soh/core/api';
import { isFound, type RoomId, type RoomListRow } from '../../shared/interior-protocol';
import { rowOf } from '../view/part-rows';

/** `rooms` with the one that was there first in front: kept rooms by the number of their key, then those only found. */
export const oldestFirst = (rooms: readonly RoomId[]): RoomId[] => {
  const at = (id: RoomId): number => (isFound(id) ? Infinity : Number(/\d+$/.exec(id)?.[0] ?? Infinity));
  return [...rooms].sort((a, b) => (at(a) === at(b) ? 0 : at(a) - at(b)));
};

/** The rooms `ids` are the walls, the floor or the walked space of: kept ones by the record, and each walked space of no kept room as the room it was found by. */
export function roomsOfParts(design: api.Design, record: api.RoomsEntry | null | undefined, ids: readonly number[]): readonly RoomId[] {
  if (!ids.length) return [];
  const of = new Map(Object.entries(record?.rooms ?? {}).flatMap(([key, r]) => r.parts.map((p) => [p.part, key] as const)));
  return [...new Set(ids.flatMap((id) => {
    const kept = of.get(id);
    if (kept !== undefined) return [kept];
    return rowOf(design, id)?.type === api.PART_TYPES.RoomVoid ? [`read:${id}`] : [];
  }))];
}

/** The same by the list, which knows a found room's walls too. */
export function roomsInList(rooms: readonly RoomListRow[], ids: readonly number[]): readonly RoomId[] {
  const picked = new Set(ids);
  return rooms.filter((r) => r.own.some((p) => picked.has(p)) || r.parts.some((p) => picked.has(p))).map((r) => r.id);
}

/** Those of `rooms` that are still in the ship. */
export function stillThere(design: api.Design, record: api.RoomsEntry | null | undefined, rooms: readonly RoomId[]): readonly RoomId[] {
  return rooms.filter((id) => (isFound(id) ? rowOf(design, Number(id.slice(5))) !== null : Object.hasOwn(record?.rooms ?? {}, id)));
}
