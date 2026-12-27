// SPDX-License-Identifier: MIT
// What Interior's own actions are, once: its shelf, its Add menu (Shift+A), its right click
// menu, and the app menu's Interior all read this list, and the page registers each action by it
// (renderer/interior/actions.ts). Types and data alone: main imports it too.
import type { ListedActionId } from './keys';
import type { JobOf } from './layout';

export type InteriorAction = Exclude<Extract<ListedActionId, `interior.${string}`>, 'interior.behind'>;
/** What an action needs before it can run: nothing, a picked room, two or more, things picked in a room (one, or two and more), or either. */
export type InteriorNeeds = null | 'room' | 'twoRooms' | 'things' | 'twoThings' | 'roomOrThings';
/** The set of tools it belongs to, and the heading it stands under in the menu: the switch over the view has the same three. */
export type InteriorJob = JobOf<'interior'>;
/** A group within a job; a list draws a line where it changes. 'shape' and 'joint' stand in the Add menu too, 'room' and 'light' on a right click on a room, 'contents' on things. */
export type InteriorPlace = 'shape' | 'joint' | 'room' | 'contents' | 'light' | 'crew';

export interface InteriorEntry {
  readonly action: InteriorAction;
  readonly needs: InteriorNeeds;
  readonly job: InteriorJob;
  readonly place: InteriorPlace;
}

const of = (job: InteriorJob, place: InteriorPlace, list: Readonly<Partial<Record<InteriorAction, InteriorNeeds>>>): InteriorEntry[] =>
  (Object.entries(list) as [InteriorAction, InteriorNeeds][]).map(([action, needs]) => ({ action, needs, job, place }));

/** In the order every list shows them; a list draws a line where the place changes, and a heading where the job does. */
export const INTERIOR_ENTRIES: readonly InteriorEntry[] = Object.freeze([
  ...of('layout', 'shape', { 'interior.block': null, 'interior.outline': null, 'interior.useShape': null, 'interior.platformBox': null, 'interior.platformCorners': null, 'interior.wholeFloor': null, 'interior.markEntrance': null }),
  ...of('layout', 'joint', { 'interior.door': null, 'interior.opening': null, 'interior.window': null, 'interior.corridor': null, 'interior.steps': null, 'interior.lift': null, 'interior.snap': null }),
  ...of('layout', 'room', {
    'interior.joinRooms': 'twoRooms', 'interior.mergeRooms': 'twoRooms', 'interior.splitRoom': 'room', 'interior.tryShip': 'room',
    'interior.viewFromFloor': 'room', 'interior.deleteRoom': 'room', 'interior.saveRoom': 'room', 'interior.revertRoom': 'room',
  }),
  ...of('furnish', 'contents', {
    'interior.putOnFloor': 'things', 'interior.putOnWall': 'things', 'interior.hang': 'things', 'interior.keepTurn': null, 'interior.row': 'roomOrThings', 'interior.ring': 'roomOrThings',
    'interior.mirror': 'things', 'interior.align': 'twoThings', 'interior.space': 'twoThings', 'interior.finishInSurface': 'things',
  }),
  ...of('furnish', 'light', { 'interior.bakeLight': 'room', 'interior.clearLight': 'room' }),
  ...of('crew', 'crew', { 'interior.layPaths': null, 'interior.route': null }),
]);

/** What the menus need to know of Interior, on every tab. */
export interface InteriorMenuState {
  /** How many rooms an action would act on: those picked, or those the picked parts are of. */
  readonly rooms: number;
  /** Whether Snap is on: the menu's tick. */
  readonly snap: boolean;
  /** How many parts are picked. */
  readonly things: number;
  /** Whether Keep turn is on: the menu's tick. */
  readonly keepTurn: boolean;
}

/** Whether `needs` is met in `s`. */
export function interiorMeets(needs: InteriorNeeds, s: InteriorMenuState): boolean {
  if (needs === 'room') return s.rooms > 0;
  if (needs === 'twoRooms') return s.rooms > 1;
  if (needs === 'roomOrThings') return s.rooms > 0 || s.things > 0;
  if (needs === 'things') return s.things > 0;
  if (needs === 'twoThings') return s.things > 1;
  return true;
}

/** The state as main reads it from a page, every field checked; null for anything malformed. */
export function interiorMenuStateOf(v: unknown): InteriorMenuState | null {
  if (v === null || typeof v !== 'object') return null;
  const { rooms, snap, things, keepTurn } = v as Record<string, unknown>;
  if (typeof keepTurn !== 'boolean') return null;
  if (!Number.isSafeInteger(things) || (things as number) < 0) return null;
  if (!Number.isSafeInteger(rooms) || (rooms as number) < 0 || typeof snap !== 'boolean') return null;
  return { rooms: rooms as number, snap, things: things as number, keepTurn };
}
