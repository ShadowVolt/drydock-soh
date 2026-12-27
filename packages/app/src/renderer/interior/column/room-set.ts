// SPDX-License-Identifier: MIT
// What the card's switches share: how the picked rooms are now, what they have in common, and one step that sets something for all of them.
import * as api from '@drydock-soh/core/api';
import { isFound, nowOf, roomRefOf, type RoomId, type RoomView } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { commitEditsOrReport, reportRefusal } from '../../workspaces';
import type { InteriorDeps } from '../deps';
import { shared } from '../fields';
import { adoptions, commitRooms, inTurn, mayChange, untracked } from '../room-edits';
import type { RoomLook } from '../room-look';

export type Surface = keyof api.RoomSurfaces;
export const SURFACES: readonly Surface[] = ['floor', 'walls', 'ceiling'];
/** What a room's switches set; each is told apart from the others by its name in the patch. */
export type Now = RoomView['now'];
type Patch = api.RoomPatch | ((r: Now) => api.RoomPatch);

/** The record of a room Drydock keeps, under whichever name it is picked by: a step before this one may have taken a found room over. */
export function recordOf(d: InteriorDeps, id: RoomId): api.RoomRecord | null {
  const all = d.host().companion.rooms?.rooms ?? {};
  if (Object.hasOwn(all, id)) return all[id]!;
  return isFound(id) ? (Object.values(all).find((r) => r.parts.some((p) => p.part === Number(id.slice(5)))) ?? null) : null;
}
/** A room's switches as they are, or null for a found one whose figures aren't here. */
export function nowOfRoom(d: InteriorDeps, look: RoomLook, id: RoomId): Now | null {
  const kept = recordOf(d, id);
  return kept ? nowOf(kept) : look.room?.id === id ? look.room.now : null;
}
/** What the picked rooms share of something, 'mixed' where they differ or one isn't known yet. */
export function ofAll<V>(d: InteriorDeps, look: RoomLook, readIt: (r: Now) => V): V | 'mixed' {
  const known = d.state.rooms.map((id) => nowOfRoom(d, look, id));
  return known.length && known.every((r) => r !== null) ? shared(known as Now[], readIt) : 'mixed';
}
/** Why the switches wait: the one found room that is picked is still being read. */
export const waiting = (d: InteriorDeps, look: RoomLook): string | null => (d.state.rooms.length === 1 && nowOfRoom(d, look, d.state.rooms[0]!) === null ? TEXT.interior.room.reading : null);

export function same<V>(v: V | 'mixed', to: V): boolean | 'mixed' {
  return v === 'mixed' ? 'mixed' : v === to;
}

/**
 * Sends `patch` for every picked room as one step, `walked` for those people can be in alone. Walls set to none, and inner walls taken away, ask first when paint would be lost ('paintLost'). It never
 * rejects.
 */
export function setRooms(d: InteriorDeps, look: RoomLook, patch: Patch, label: string, walked = false): Promise<boolean> {
  // The rooms picked now, at the press; how they are is read when its turn comes.
  const rooms = d.state.rooms.filter((id) => !walked || d.state.row(id)?.kind !== 'look-only');
  return inTurn(d, () => setNow(d, look, rooms, patch, label)).catch((e: unknown) => {
    reportRefusal(e, d.ctx.status);
    return false;
  });
}

async function setNow(d: InteriorDeps, look: RoomLook, rooms: readonly RoomId[], patch: Patch, label: string): Promise<boolean> {
  if (!rooms.length) return false;
  const t = TEXT.interior.room.paintLost;
  const host = d.host();
  const mark = host.mark;
  const each: { id: RoomId; was: api.RoomSurfaces | null; patch: api.RoomPatch }[] = [];
  for (const id of rooms) {
    let now = nowOfRoom(d, look, id);
    if (now === null && typeof patch === 'function') {
      // A found room among several: how it is now is read before a part of it is changed.
      const a = await host.interior<'room'>({ kind: 'room', room: roomRefOf(id) });
      if (a.ok) now = a.found.now;
      else {
        d.ctx.status('refused' in a ? a.refused : TEXT.interior.movedOn, 'warning');
        return false;
      }
    }
    each.push({ id, was: now?.surfaces ?? null, patch: typeof patch === 'function' ? patch(now!) : patch });
  }
  const goes = ({ was, patch: p }: Pick<(typeof each)[number], 'was' | 'patch'>): boolean => !!p.surfaces && !!was && SURFACES.some((s) => was[s] === 'plain' && p.surfaces![s] === 'none');
  const lost: string[] = [];
  for (const { id, was, patch: p } of each) {
    const bare = p.innerWalls === false;
    const surfaces = goes({ was, patch: p }) ? p.surfaces! : bare ? was : null;
    if (!surfaces) continue;
    const a = await host.interior<'paintLost'>({ kind: 'paintLost', room: roomRefOf(id), surfaces, ...(bare ? { innerWalls: false } : {}) });
    if (!a.ok) continue; // core says what is lost in the step's own notes, and Undo brings it back
    lost.push(...a.found.map((what) => (each.length > 1 ? t.of(what, d.state.row(id)?.name ?? '') : what)));
  }
  if (lost.length && (await window.drydock.ask({ message: t.ask(listOf(lost)), buttons: [t.yes, t.no], cancelId: 1 })) !== 0) return false;
  if (d.host() !== host || host.mark !== mark) {
    d.ctx.status(TEXT.interior.movedOn, 'warning');
    return false;
  }
  return commitRooms(d, label, each.map((x) => x.id), each.map((x) => api.setRoom(roomRefOf(x.id), x.patch)));
}

/** Has Drydock keep track of the picked found rooms: a press of the button is the yes. As a hallway it is asked, since the press was for something else. */
export async function keepTrack(d: InteriorDeps, as?: 'split' | 'corridor'): Promise<void> {
  const host = d.host();
  const mark = host.mark;
  const rooms = untracked(d, d.state.rooms);
  if (as === 'corridor' && !(await mayChange(d, rooms))) return;
  if (d.host() !== host || host.mark !== mark) return d.ctx.status(TEXT.interior.movedOn, 'warning');
  const parts = rooms.flatMap((id) => d.state.row(id)?.parts ?? []);
  const edits = as === undefined ? adoptions(d, rooms) : [api.adoptRoom(parts, as === 'split' ? { split: true } : { corridor: true })];
  try {
    if (edits.length) await commitEditsOrReport(host, TEXT.interior.room.label.keep, () => api.handEdits(edits, host.companion), d.ctx.status);
  } catch (e) {
    reportRefusal(e, d.ctx.status);
  }
}

/** "the floor", "the floor and two walls", "a, b and c". */
export function listOf(words: readonly string[]): string {
  return words.length < 2 ? (words[0] ?? '') : TEXT.interior.listed(words.slice(0, -1), words.at(-1)!);
}
