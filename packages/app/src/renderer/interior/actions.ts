// SPDX-License-Identifier: MIT
// Interior's actions in the page's registry, put there once: each works on every tab. The list is shared/interior-menu.ts;
// what each does is `run` here. On the Interior tab an action has the list of rooms at once; on another it begins a session
// (session.ts), waits for the list, and acts on the rooms the user can tell: those the picked parts are of, or those picked in
// Interior, which the status bar names on every tab.
import * as api from '@drydock-soh/core/api';
import { INTERIOR_ENTRIES, interiorMeets, type InteriorAction, type InteriorMenuState, type InteriorPlace } from '../../shared/interior-menu';
import { roomRefOf, type RoomId } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import type { ActionRegistry, Availability } from '../actions/registry';
import { onPageStart } from '../frame/page-parts';
import type { AddedEntry } from '../frame/right-click';
import type { WorkspaceContext } from '../workspaces';
import { pageCut } from '../view/cut-view';
import { oldestFirst, roomsInList, roomsOfParts, stillThere } from './aim';
import { keepsTurn, placeInRoom, setKeepTurn } from './arrange-tool';
import { pickedThings } from './contents';
import type { MenuChoice } from '../model/edit-menus';
import { deleteRooms } from './delete-rooms';
import type { InteriorDeps } from './deps';
import { BakedLight, clearLight } from './column/baked-light';
import { joinPicked } from './column/join-rooms';
import { RoomArrayForm } from './hands/array-form';
import { setInteriorMenu } from './menu-state';
import { revertRoom, SaveRoomForm } from './saved-rooms';
import { commitRooms } from './room-edits';
import { layPaths } from './route-panel';
import { beginSession, interiorState, sessionNow, type InteriorSession } from './session';
import type { ToolId, ToolWith } from './state';

/** What the tab lends its actions while it shows. */
export interface InteriorHere {
  readonly deps: InteriorDeps;
  /** The Room light panel while it is on show: Bake Room Light bakes as it is set. Null: the light's form opens in the slot. */
  light(): { bake(): Promise<void> } | null;
}
let here: InteriorHere | null = null;
/** The workspace says where it is as it opens, and null as it closes. */
export function setInteriorHere(h: InteriorHere | null): void {
  here = h;
}
/** Whether the Interior tab shows. */
export const interiorShows = (): boolean => here !== null;

/** What Interior works with while its tab shows or a tool of it is open; null else. */
export const interiorNow = (): InteriorDeps | null => sessionNow()?.d ?? null;

/** The page's context, once it has started. */
let page: WorkspaceContext | null = null;

const pickedTold = new Set<() => void>();
/** Calls `fn` when other rooms are picked or one is renamed: the status bar names them, on every tab. */
export function onPickedRooms(fn: () => void): void {
  pickedTold.add(fn);
}
/** The picked rooms in the status bar's words; null with none picked. */
export function pickedRoomsWords(): string | null {
  if (!page) return null;
  const rooms = pickedRooms(page);
  const active = rooms.at(-1);
  return active === undefined ? null : TEXT.interior.picked(rooms.length, roomName(page, active));
}
function roomName(ctx: WorkspaceContext, id: RoomId): string {
  return ctx.session.host.companion.rooms?.rooms[id]?.name || (interiorState(ctx).row(id)?.name ?? TEXT.interior.aRoom);
}

/** The rooms picked in Interior that are still in the ship: off the tab nothing follows the design. */
function pickedRooms(ctx: WorkspaceContext): readonly RoomId[] {
  const { rooms } = interiorState(ctx);
  if (!rooms.length || sessionNow()) return rooms;
  const { design, companion } = ctx.session.host;
  return stillThere(design, companion.rooms, rooms);
}
/** The rooms an action would act on, as far as the page knows without asking. */
function aimedRooms(ctx: WorkspaceContext): readonly RoomId[] {
  const picked = pickedRooms(ctx);
  if (picked.length) return picked;
  const { design, companion } = ctx.session.host;
  return roomsOfParts(design, companion.rooms, ctx.selection.ids);
}

function menuStateNow(ctx: WorkspaceContext): InteriorMenuState {
  const state = interiorState(ctx);
  const rooms = aimedRooms(ctx).length;
  // A room's own parts are its shape, and no things in it.
  const things = !state.rooms.length && rooms > 0 ? 0 : pickedThings({ ctx, state, host: () => ctx.session.host }).length;
  return { rooms, snap: state.snap, things, keepTurn: keepsTurn() };
}

onPageStart((ctx) => {
  page = ctx;
  const state = interiorState(ctx);
  const menus = (): void => setInteriorMenu(menuStateNow(ctx));
  state.onChange((what) => {
    menus();
    if (what.has('rooms') || what.has('view')) for (const fn of pickedTold) fn();
  });
  ctx.selection.onChange(menus);
  ctx.session.onState(menus);
  menus();
});

/** A row or a ring: of the picked rooms, or of what is picked in one. */
const repeat = (kind: 'row' | 'ring') => (h: InteriorSession): void => (h.d.state.rooms.length ? h.openForm('roomArray', (shut) => new RoomArrayForm(h.d, kind, shut)) : arrange(kind)(h));
const arrange = (kind: 'row' | 'ring' | 'mirror' | 'align' | 'space') => (h: InteriorSession): void => h.d.state.openTool('arrange', { arrange: kind });
/** The Surface tab at its finish, with the same pick. */
function finishInSurface({ d }: InteriorSession): void {
  const ids = [...d.ctx.selection.ids];
  d.ctx.jobs.surface.set('materials'); // the finish stands there
  d.ctx.goTo('surface');
  d.ctx.selection.set(ids);
}

/** The room's floor square to the view, with the ship cut at it: the tab's own cut there, Floor View elsewhere, as this session's cut goes with it. */
async function viewFromFloor(h: InteriorSession): Promise<void> {
  const { state } = h.d;
  const room = state.activeRoom;
  if (room === null) return;
  const row = state.row(room);
  await h.cut.viewFromFloor(room);
  if (here || !row || row.floorFt === null) return;
  pageCut()?.floorView(true, [0, 0, row.floorFt]);
}

const tool = (id: ToolId) => (h: InteriorSession): void => h.d.state.openTool(h.d.state.tool === id ? null : id);
const platform = (kind: NonNullable<ToolWith['platform']>) => ({ d: { state } }: InteriorSession): void =>
  state.openTool(state.tool === 'platform' && state.toolWith.platform === kind ? null : 'platform', { platform: kind });
const run: Readonly<Record<InteriorAction, (h: InteriorSession) => void | Promise<unknown>>> = {
  'interior.block': tool('block'),
  'interior.outline': tool('outline'),
  'interior.useShape': tool('useShape'),
  'interior.platformBox': platform('box'),
  'interior.platformCorners': platform('corners'),
  'interior.wholeFloor': platform('floor'),
  'interior.markEntrance': tool('markEntrance'),
  'interior.door': tool('door'),
  'interior.opening': tool('opening'),
  'interior.window': tool('window'),
  'interior.corridor': tool('corridor'),
  'interior.steps': tool('steps'),
  'interior.lift': tool('lift'),
  'interior.splitRoom': tool('splitRoom'),
  'interior.tryShip': tool('tryShip'),
  'interior.route': tool('route'),
  'interior.joinRooms': (h) => joinPicked(h.d),
  // The room that was there first keeps its name, whichever was picked first.
  'interior.mergeRooms': ({ d }) => commitRooms(d, TEXT.interior.label.merge, d.state.rooms, [api.mergeRooms(oldestFirst(d.state.rooms).map(roomRefOf))]),
  'interior.deleteRoom': ({ d }) => deleteRooms(d, here ? [] : d.state.rooms.map((id) => roomName(d.ctx, id))),
  'interior.viewFromFloor': viewFromFloor,
  'interior.bakeLight': (h) => here?.light()?.bake() ?? h.openForm('light', () => new BakedLight(h.d), TEXT.interior.groups.light),
  'interior.clearLight': ({ d }) => clearLight(d, d.state.rooms.map(roomRefOf)),
  'interior.layPaths': ({ d }) => layPaths(d, []),
  'interior.snap': ({ d }) => d.state.setSnap(!d.state.snap),
  'interior.putOnFloor': ({ d }) => placeInRoom(d, 'floor'),
  'interior.putOnWall': tool('putOnWall'),
  'interior.hang': ({ d }) => placeInRoom(d, 'ceiling'),
  'interior.row': repeat('row'),
  'interior.ring': repeat('ring'),
  'interior.mirror': arrange('mirror'),
  'interior.align': arrange('align'),
  'interior.space': arrange('space'),
  'interior.finishInSurface': finishInSurface,
  'interior.saveRoom': (h) => h.openForm('saveRoom', (shut) => new SaveRoomForm(h.d, shut)),
  'interior.keepTurn': ({ d }) => {
    setKeepTurn(!keepsTurn());
    d.state.turnKept();
  },
  'interior.revertRoom': ({ d }) => revertRoom(d),
};

const needsOf = (a: InteriorAction): (typeof INTERIOR_ENTRIES)[number]['needs'] => INTERIOR_ENTRIES.find((e) => e.action === a)!.needs;

const wordsOf = (needs: NonNullable<ReturnType<typeof needsOf>>): string => (needs === 'roomOrThings' ? TEXT.interior.hands.needsRoomOrThings : TEXT.interior.needs[needs]);

/** Whether an action can run now, with what it needs picked. */
function availableNow(a: InteriorAction): Availability {
  const needs = needsOf(a);
  return needs === null || (page && interiorMeets(needs, menuStateNow(page))) ? true : wordsOf(needs);
}

/** Runs `a`: on the tab at once; elsewhere once the list of rooms is of the design as it is, with the rooms it acts on picked. */
function runNow(ctx: WorkspaceContext, a: InteriorAction): void | Promise<void> {
  const h = beginSession(ctx);
  const go = (): void | Promise<unknown> => {
    const { state } = h.d;
    const needs = needsOf(a);
    if ((needs === 'room' || needs === 'twoRooms') && !state.rooms.length) state.pickRooms(roomsInList(state.view?.rooms ?? [], ctx.selection.ids));
    if (needs !== null && !interiorMeets(needs, menuStateNow(ctx))) return ctx.status(wordsOf(needs), 'warning');
    const was = state.tool;
    // A tool's clicks land in the view, where edit mode has the pointer.
    const opened = (): void => {
      if (state.tool !== null && state.tool !== was && ctx.view.edit.on) ctx.view.edit.toggle();
    };
    const done = run[a](h);
    opened();
    return done instanceof Promise ? done.then(opened) : done;
  };
  if (!here) return h.with(go);
  const done = go();
  return done instanceof Promise ? done.then(() => undefined) : undefined;
}

/** Registers them all, once for the page. */
export function registerInteriorActions(r: ActionRegistry): () => void {
  const offs = INTERIOR_ENTRIES.map(({ action }) =>
    r.register(action, {
      available: () => availableNow(action),
      run: () => (page ? runNow(page, action) : undefined),
    }),
  );
  // It is about what is being placed, so it begins no session of its own.
  offs.push(r.register('interior.behind', { available: () => sessionNow()?.placing || TEXT.interior.hands.nothingPlaced, run: () => sessionNow()?.behind() }));
  return () => offs.forEach((off) => off());
}

/** The entries of `places` as a floating menu's choices, grayed with their reasons: the Add menu. */
export function interiorChoices(places: readonly InteriorPlace[]): (MenuChoice & { readonly id: InteriorAction })[] {
  const list = INTERIOR_ENTRIES.filter((e) => places.includes(e.place));
  return list.map((e, i) => {
    const can = availableNow(e.action);
    return { id: e.action, label: TEXT.actions[e.action], enabled: can === true, ...(typeof can === 'string' ? { why: can } : {}), separator: i > 0 && list[i - 1]!.place !== e.place, ...((e.action === 'interior.snap' && page && interiorState(page).snap) || (e.action === 'interior.keepTurn' && keepsTurn()) ? { current: true } : {}) };
  });
}

/** The same as entries of a right click's menu, each run through the registry. */
export function interiorAdds(ctx: WorkspaceContext, places: readonly InteriorPlace[]): AddedEntry[] {
  return interiorChoices(places).map((c) => ({ ...c, run: (px) => void ctx.actions.run(c.id, ctx.view.mode, px) }));
}
