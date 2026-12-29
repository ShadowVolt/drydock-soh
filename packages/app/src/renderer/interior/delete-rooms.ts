// SPDX-License-Identifier: MIT
// Delete Room. A room Drydock made goes at once, as Undo brings it back. One made elsewhere is asked about first, as its
// parts are the user's: whether they go too. One Drydock never kept track of can only be deleted or left; one it keeps
// track of can also be let go of, its parts as they are. One undo step for all that are picked.
// Asked for where the rooms aren't in sight, it names them first.
import * as api from '@drydock-soh/core/api';
import { isFound, roomRefOf, type RoomId } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import { rowOf } from '../view/part-rows';
import type { InteriorDeps } from './deps';
import { bareMessage } from '../workspaces';
import { adoptions, commitRooms, roomsLocked } from './room-edits';
import { listOf } from './column/room-set';

const P = api.PART_TYPES;

/**
 * The picked rooms by what deleting them asks. One just taken over is still picked by the name it was found by until the
 * new list is here: it goes by its key.
 */
export function madeBy(picked: readonly RoomId[], record: api.RoomsEntry | null | undefined): { readonly here: readonly RoomId[]; readonly kept: readonly RoomId[]; readonly untracked: readonly RoomId[] } {
  const all = Object.entries(record?.rooms ?? {});
  const rooms = [...new Set(picked.map((id) => (isFound(id) ? (all.find(([, r]) => r.parts.some((p) => p.part === roomRefOf(id)))?.[0] ?? id) : id)))];
  const untracked = rooms.filter(isFound);
  const theirs = (id: RoomId): boolean => record?.rooms[id]?.parts.some((p) => p.job === 'walked' && p.whose === 'user') ?? false;
  const kept = rooms.filter((id) => !isFound(id) && theirs(id));
  return { here: rooms.filter((id) => !isFound(id) && !theirs(id)), kept, untracked };
}

/** What of the picked rooms would go and how much of them stays, counted from the parts a trial of the edit took out: core's own notes name parts by number. */
export function whatGoes(d: InteriorDeps, within: readonly number[], removed: readonly number[]): { readonly before: string; readonly after: string } {
  const t = TEXT.interior.deleteRooms;
  const { design } = d.host();
  const gone = new Set(removed);
  const count = { walked: 0, room: 0, mesh: 0, other: 0 };
  for (const id of gone) {
    const type = rowOf(design, id)?.type;
    if (type !== undefined) count[type === P.RoomVoid ? 'walked' : type === P.Room ? 'room' : type === P.Mesh ? 'mesh' : 'other']++;
  }
  const stay = new Set(within.filter((id) => !gone.has(id))).size;
  const words = (['walked', 'room', 'mesh', 'other'] as const).filter((k) => count[k]).map((k) => t.parts[k](count[k]));
  const say = (goes: (parts: string) => string, stays: (n: number) => string): string => [...(words.length ? [goes(listOf(words))] : []), ...(stay ? [stays(stay)] : [])].join(' ');
  return { before: say(t.goes, t.stay), after: say(t.went, t.stayed) };
}

/** `named`: the rooms' names, when the user can't see which they are. */
export async function deleteRooms(d: InteriorDeps, named: readonly string[] = []): Promise<boolean> {
  const t = TEXT.interior.deleteRooms;
  const host = d.host();
  const { mark } = host;
  const picked = madeBy(d.state.rooms, host.companion.rooms);
  // The core takes a room's platforms along when the room goes: one picked with its room has no edit of its own.
  const records = host.companion.rooms?.rooms ?? {};
  const all = [...picked.here, ...picked.kept];
  const alone = (id: RoomId): boolean => records[id]?.extra?.platform === undefined || !all.some((o) => o !== id && records[o]?.inside.includes(id));
  const [here, kept, untracked] = [picked.here.filter(alone), picked.kept.filter(alone), picked.untracked];
  const theirs = [...kept, ...untracked];
  const rooms = [...here, ...theirs];
  const edits = (parts: boolean, of: readonly RoomId[]): api.Edit[] => of.map((r) => api.removeRoom(roomRefOf(r), parts && theirs.includes(r) ? { parts: true } : undefined));
  let parts = true;
  let explicitParts: boolean | undefined;
  let goes = { before: '', after: '' };
  const locked = roomsLocked(host.companion);
  if (locked !== null) {
    d.ctx.status(locked, 'problem');
    return false;
  }
  const hasInnerOrCustom = rooms.some((id) => {
    const row = d.state.row(id);
    return Boolean(row && (row.hasInnerWalls || row.hasCustomParts));
  });
  if (hasInnerOrCustom) {
    const buttons = [t.deleteRoomAndParts, t.deleteRoomOnlyKeepMeshes, t.cancel];
    const message = [...(named.length ? [t.askNamed(listOf(named))] : []), t.askKeepMeshes(rooms.length)].join(' ');
    const a = await window.drydock.ask({ message, buttons, cancelId: 2 });
    if (a === 2) return false;
    parts = a === 0;
    explicitParts = parts;
    if (d.host() !== host || host.mark !== mark) {
      d.ctx.status(TEXT.interior.movedOn, 'warning');
      return false;
    }
  } else if (theirs.length) {
    // What goes and what stays is what the edit itself does, tried on a copy.
    const tried = await host.preview(api.handEdits([...adoptions(d, rooms), ...edits(true, rooms)], host.companion));
    if (!tried.ok) {
      d.ctx.status('refused' in tried ? bareMessage(tried.refused) : TEXT.interior.movedOn, 'refused' in tried ? 'problem' : 'warning');
      return false;
    }
    const held = await Promise.all(rooms.map((r) => host.interior<'contents'>({ kind: 'contents', room: roomRefOf(r) })));
    if (held.some((a) => !a.ok)) {
      d.ctx.status(TEXT.interior.movedOn, 'warning');
      return false;
    }
    goes = whatGoes(d, held.flatMap((a) => (a.ok ? a.found : [])), tried.removed);
    const n = theirs.length;
    const buttons = kept.length ? [t.withParts(n), t.letGo, t.cancel] : [t.delete, t.cancel];
    const message = [...(named.length ? [t.askNamed(listOf(named))] : []), t.ask(n), goes.before, ...(kept.length ? [t.letGoStays(n)] : [])].join(' ');
    const a = await window.drydock.ask({ message, buttons, cancelId: buttons.length - 1 });
    if (a === buttons.length - 1) return false;
    parts = a === 0;
    if (d.host() !== host || host.mark !== mark) {
      d.ctx.status(TEXT.interior.movedOn, 'warning');
      return false;
    }
  } else if (named.length && (await window.drydock.ask({ message: t.askNamed(listOf(named)), buttons: [t.delete, t.cancel], cancelId: 1 })) !== 0) return false;
  // Let go of, a room nobody kept track of stays as it is.
  const going = parts || explicitParts === false ? rooms : [...here, ...kept];
  const finalEdits = explicitParts !== undefined
    ? going.map((r) => api.removeRoom(roomRefOf(r), { parts: explicitParts }))
    : edits(parts, going);
  const afterMsg = explicitParts === false
    ? () => t.keptMeshes(going.length)
    : theirs.length
      ? () => (parts ? goes.after : t.stillThere(kept.length))
      : undefined;
  return commitRooms(d, parts ? TEXT.interior.label.delete(going.length) : t.letGoLabel, going, finalEdits, afterMsg, true);
}
