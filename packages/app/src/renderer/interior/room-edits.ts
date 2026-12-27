// SPDX-License-Identifier: MIT
// The one way a change to a room is made by hand. A room found in the ship is asked about at its first change: "Let
// Drydock keep track of it?" With yes, adoptRoom goes in front of the change in the same undo step, and the change names
// the room by its part, which is right before and after. With no, nothing changes. A step that changes how people get
// about lays the crew paths Drydock keeps there again, in the same step (keep-paths.ts).
import * as api from '@drydock-soh/core/api';
import { isFound, type RoomId } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import type { StatusFn } from '../status-message';
import { commitEditsOrReport } from '../workspaces';
import type { Settings } from '../../shared/ipc';
import type { DocumentHost } from '../document';
import { appSettings, hallwayEnds, settingsSoFar } from './app-settings';
import type { InteriorDeps } from './deps';
import { pathsAfter } from './keep-paths';

/** What a change to rooms needs: Interior's own deps have it, and so has a tab that only knows the list of rooms. */
export interface RoomsDeps {
  readonly ctx: Pick<InteriorDeps['ctx'], 'status'>;
  readonly state: Pick<InteriorDeps['state'], 'row'>;
  host(): DocumentHost;
}

/** Whether where people can be in a room is all of a hull part's inside, worked out from the part (From Model). */
export function isFilled(walked: api.RoomRecord['walked']): walked is api.Space & { readonly kind: 'filled' } {
  return typeof walked === 'object' && walked?.kind === 'filled';
}
/** Nearer to the hull than this people can get out through some walls: the game stops a step by a coarse picture of the hull (auscsilhouette.cpp:114-148). The core's own distance is the same (interior/costs.rs HULL_INSET_FT). */
export const NEAR_HULL_FT = 2.35;
/** Whether a room is where its hull part is, and can't be moved, turned or sized by itself: the hull is its walls, or with Inner Walls its space goes by the hull. */
export const staysWithHull = ({ seen, walked }: Pick<api.RoomRecord, 'seen' | 'walked'>): boolean => seen.kind === 'hull' || isFilled(walked);

/** Why this ship's rooms can't be changed: its record is kept as it was read, as this Drydock can't use it. Null when they can. */
export function roomsLocked(c: api.Companion): string | null {
  const v = c.unused?.roomsValue;
  if (v === undefined) return null;
  const made = v !== null && typeof v === 'object' ? (v as { readonly v?: unknown }).v : undefined;
  return typeof made === 'number' && made > 1 ? TEXT.interior.rooms.newer : TEXT.interior.rooms.unread;
}

/**
 * Those of `rooms` Drydock doesn't keep track of yet. One taken over by a step whose list isn't here still has the name it was
 * found by, and isn't asked about or taken over again.
 */
export function untracked(d: RoomsDeps, rooms: readonly RoomId[]): readonly RoomId[] {
  const found = [...new Set(rooms)].filter(isFound);
  if (!found.length) return found;
  const kept = new Set(Object.values(d.host().companion.rooms?.rooms ?? {}).flatMap((r) => r.parts.map((p) => p.part)));
  return found.filter((id) => !kept.has(Number(id.slice(5))));
}

/** The edits that give a room another shape, and the place of their options among their arguments. */
const NEW_SHAPE: Readonly<Record<string, number>> = { resizeRoom: 3, reshapeRoom: 2, editCorridor: 2, moveWalls: 1 };

/**
 * `edits` as the user's settings have them: with Preferences › Rooms on 'remake', one that gives a room another shape also makes a walked
 * space made outside Drydock again, and so does a platform, which is cut out of the walked space of its room. Previews show the same list a release sends.
 */
export function asSet(edits: readonly api.Edit[], s: Pick<Settings, 'resizeWalked'> | null): readonly api.Edit[] {
  if (s?.resizeWalked !== 'remake') return edits;
  return edits.map((e) => {
    if (NEW_SHAPE[e.op] === e.args.length) return { ...e, args: [...e.args, { walkedToo: true }] } as api.Edit;
    const made = e.op === 'makeRoom' ? (e.args[1] as api.MakeRoomOptions | undefined) : undefined;
    return made?.platform ? ({ ...e, args: [e.args[0], { ...made, platform: { ...made.platform, walkedToo: true } }] } as api.Edit) : e;
  });
}

/** What every pull takes along of the user's settings, for its preview, for what it is said to be, and for the edit: whether a hallway's ends stay closed, and whether a platform may be cut out of a walked space made outside Drydock. */
export const pullSettings = (): Pick<api.PullTo, 'walled' | 'walkedToo'> => ({ ...hallwayEnds(), ...(settingsSoFar()?.resizeWalked === 'remake' ? { walkedToo: true } : {}) });

/** Core's note that a walked space of the user's was replaced, to fit its room or round a platform (interior/make.rs `walked_back`, `make_platform`): always shown, whatever else a step says. */
const replaced = (notes: readonly string[]): string => notes.filter((n) => n.includes('was a part of your own. Drydock made it again')).join(' ');

/** What goes in front of a change to `rooms`: each found one taken over, its parts as they are. Previews show the same list. */
export function adoptions(d: RoomsDeps, rooms: readonly RoomId[]): api.Edit[] {
  return untracked(d, rooms).flatMap((id) => {
    const row = d.state.row(id);
    return row ? [api.adoptRoom(row.parts)] : [];
  });
}

/** Asks once for all of `rooms` that were found; true when none was, or the answer is Keep track. */
export async function mayChange(d: RoomsDeps, rooms: readonly RoomId[]): Promise<boolean> {
  const n = untracked(d, rooms).length;
  if (n === 0) return true;
  // Core refuses every change to these rooms: that is said in place of a question whose yes would come to nothing.
  const locked = roomsLocked(d.host().companion);
  if (locked !== null) {
    d.ctx.status(locked, 'problem');
    return false;
  }
  const t = TEXT.interior.found;
  return (await window.drydock.ask({ message: t.ask(n), buttons: [t.keep, t.cancel], cancelId: 1 })) === 0;
}

/** The last change sent in turn, by design. */
const turns = new WeakMap<DocumentHost, Promise<unknown>>();

/**
 * The one way a control sends what can be pressed again before the step is back (a panel's ticks, sizes and light, a
 * tool's Apply). `work` runs once the change sent before it is done and reads the design only then, so it builds on that
 * step in place of undoing or repeating it. For another design than the one it was asked on, nothing is run.
 */
export function inTurn(d: RoomsDeps, work: () => Promise<boolean>): Promise<boolean> {
  const host = d.host();
  const run = async (): Promise<boolean> => {
    if (d.host() === host) return work();
    d.ctx.status(TEXT.interior.movedOn, 'warning');
    return false;
  };
  const before = turns.get(host);
  const next = before ? before.then(run, run) : run();
  turns.set(host, next);
  return next;
}

/**
 * Makes `edits`, which change `rooms`, one undo step named `label`; true when it was made. A refusal is said in the
 * status bar and changes nothing. Edits worked out from a design that has moved on while the question was up aren't made.
 * `say` picks a line out of core's notes to show (commitEditsOrReport). `asked`: the caller asked a question of its own.
 */
export async function commitRooms(d: RoomsDeps, label: string, rooms: readonly RoomId[], edits: readonly api.Edit[], say?: (notes: readonly string[]) => string | null, asked = false): Promise<boolean> {
  const host = d.host();
  const mark = host.mark;
  // A setting that can't be read leaves the user's parts alone.
  const all = [...adoptions(d, rooms), ...asSet(edits, await appSettings().catch(() => null))];
  if (!asked && !(await mayChange(d, rooms))) return false;
  const paths = pathsAfter(d, rooms, edits);
  if (d.host() !== host || host.mark !== mark) {
    d.ctx.status(TEXT.interior.movedOn, 'warning');
    return false;
  }
  const make = (list: readonly api.Edit[], status: StatusFn): Promise<boolean> => commitEditsOrReport(host, label, () => api.handEdits(list, host.companion), status, (notes) => [say?.(notes), replaced(notes)].filter(Boolean).join(' ') || null).then((r) => r === null);
  if (!paths) return make(all, d.ctx.status);
  // What the user asked for never waits on the paths: when they can't be laid it is made without them, and that is said.
  const said: Parameters<StatusFn>[] = [];
  if (await make([...all, paths], (...a) => void said.push(a))) {
    for (const a of said) d.ctx.status(...a);
    return true;
  }
  if (!(await make(all, d.ctx.status))) return false;
  d.ctx.status(TEXT.interior.crew.leftAlone, 'warning');
  return true;
}
