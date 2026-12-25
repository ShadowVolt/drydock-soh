// SPDX-License-Identifier: MIT
// Keep crew paths up to date. Core lays Drydock's paths again by itself in every step that remakes a room or a joint
// (core-rs interior/make.rs, `remake`). It doesn't for a change of who uses a room or of what stands in it, so such a step
// gets the laying as its last edit here, and one undo takes both back. Only where Drydock laid paths already: a ship whose
// paths were never laid isn't given any, nor one whose user turned Keep crew paths up to date off (keepCrewPaths, an edit;
// core reads the same mark).
import * as api from '@drydock-soh/core/api';
import { roomRefOf, type RoomId } from '../../shared/interior-protocol';
import type { InteriorDeps } from './deps';

/** The edits after which a way may be another, that remake no room. */
const ROUTES = new Set(['addUse', 'attachUse', 'berthHere', 'setSolid', 'setOperatorPlace']);

/** Whether the ship's crew paths are kept up to date: they are, unless its record says otherwise. */
export const keepsPaths = (c: api.Companion): boolean => c.rooms?.extra?.keepCrewPaths !== false;

/** The laying that goes at the end of `edits`, which change `rooms`; null when none is due. */
export function pathsAfter(d: Pick<InteriorDeps, 'host'>, rooms: readonly RoomId[], edits: readonly api.Edit[]): api.Edit | null {
  const record = d.host().companion.rooms;
  if (!record || !keepsPaths(d.host().companion) || edits.some((e) => e.op === 'layCrewPaths')) return null;
  const owners = [...Object.values(record.rooms), ...Object.values(record.links)];
  if (!owners.some((o) => o.parts.some((p) => p.job === 'path' && p.whose === 'drydock' && p.part !== null))) return null;
  const due = edits.filter((e) => ROUTES.has(e.op) || (e.op === 'setRoom' && 'crew' in ((e.args[1] ?? {}) as object)));
  if (!due.length) return null;
  // Crew use may be turned on or off by this very step.
  const crew = (id: RoomId): boolean => {
    const set = due.find((e) => e.op === 'setRoom' && e.args[0] === roomRefOf(id))?.args[1] as api.RoomPatch | undefined;
    return set?.crew ?? record.rooms[id]?.crew ?? true;
  };
  const near = new Set(rooms);
  for (const l of Object.values(record.links)) {
    const ends = l.ends.flatMap((e) => ('room' in e ? [e.room] : []));
    if (ends.some((r) => rooms.includes(r))) for (const r of ends) near.add(r);
  }
  const lay = [...near].filter((id) => {
    const r = record.rooms[id];
    return crew(id) && r?.walked !== null && (!r || r.gravity.length === 0 || r.gravity.some((g) => g.mode === 'on'));
  });
  return lay.length ? api.layCrewPaths({ rooms: lay.map(roomRefOf) }) : null;
}
