// SPDX-License-Identifier: MIT
// Changing a room's name, from the list or the panel: one step, and a name another room has is refused before it is sent.
// Twins have one name, each with its side.
import * as api from '@drydock-soh/core/api';
import { roomRefOf, type RoomId } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import type { InteriorDeps } from './deps';
import { roomNames, SIDES, withoutSide } from './new-room';
import { commitRooms } from './room-edits';

/** The names a room and its twin get by `typed`: the same, each with its side. */
function namesFor(d: InteriorDeps, room: RoomId, typed: string): ReadonlyMap<RoomId, string> {
  const plan = d.state.row(room)?.plan;
  if (!plan?.twin) return new Map([[room, typed]]);
  const xs = plan.outlines.flat().map((p) => p[0]);
  const [own, other] = Math.min(...xs) + Math.max(...xs) < 0 ? [SIDES.port, SIDES.starboard] : [SIDES.starboard, SIDES.port];
  const name = withoutSide(typed);
  return new Map([[room, name + own], [plan.twin, name + other]]);
}

/** Why room `id` can't be called `text`, or null when it can: no name, or another room's, ignoring case. */
export function nameRefused(d: InteriorDeps, id: RoomId, text: string): string | null {
  const t = TEXT.interior.room;
  if (withoutSide(text.trim()).trim() === '') return t.noName;
  const names = namesFor(d, id, text.trim());
  const own = new Set([...names.keys()].map((k) => (d.state.row(k)?.name ?? '').toLowerCase()));
  const want = new Set([...names.values()].map((n) => n.toLowerCase()));
  const same = roomNames(d).find((n) => !own.has(n.trim().toLowerCase()) && want.has(n.trim().toLowerCase()));
  return same ? t.nameTaken(same) : null;
}

/** Names room `id` `text`, and its twin with it (the core sees to that), one step; answers why not, or null when it was sent. `after` runs once it is made or called off. */
export function renameRoom(d: InteriorDeps, id: RoomId, text: string, after: () => void): string | null {
  const why = nameRefused(d, id, text);
  if (why !== null) return why;
  const name = namesFor(d, id, text.trim()).get(id)!;
  if (d.state.row(id)?.name === name) after();
  else void commitRooms(d, TEXT.interior.rooms.label.name, [id], [api.setRoom(roomRefOf(id), { name })]).then(after);
  return null;
}
