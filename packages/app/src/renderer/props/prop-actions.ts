// SPDX-License-Identifier: MIT
// The prop library's actions (prop library plan, Tasks 9-13). Here, Task 9's: Object › Prop in a library design (Make
// Prop from Selection, Update Prop from Selection, Dissolve Prop) and File › Prop Library › Open Prop Library; Task
// 12's: Object › Prop's Make Local and Revert Overrides on placed props; and Task 13's: File › Prop Library › Reload
// Library and Relocate Library…, run by the page's PropLibraries (props/libraries.ts). One function per action says whether it can
// run now and why not, read by the action's own `available`, F3 and the right-click menu; main's app menu grays the
// Prop entries by the prop menu state the page sends (shared/prop-menu.ts, ModelMenuState.props), worked out by the same
// functions, so each entry is on exactly where its action runs. The callers leave hidden and locked parts
// and those outside local view out of the ids first (view/part-flags.ts), as every selection-based action does.
//
// Prior art: Blender's operator poll (one function the menu entry, F3 and the key all ask); Blender's Make Collection
// and Unity's Create Prefab for making a prop of a selection; Blender's Make Local and Reset Library Override, and
// Unity's Unpack Prefab and Revert, for a placed prop's link cut or its local changes dropped.
import * as api from '@drydock-soh/core/api';
import type { DrydockBridge } from '../../shared/ipc';
import { libraryWhy, placedPropWhy, placedTouched, propLibraryWhy, propMenuState, propTarget, revertTargets } from '../../shared/prop-menu';
import { TEXT } from '../../shared/text';
import type { ActionRegistry, Availability } from '../actions/registry';
import type { StatusFn } from '../status-message';
import { rowLabel } from '../view/picking';
import { reportRefusal } from '../workspaces';
import { rowOf } from '../view/part-rows';

/** Part `id`'s label in the words of the reasons ("Hull #4", or its name). */
function labelOf(d: api.Design, c: api.Companion, id: number): string {
  const p = rowOf(d, id);
  return p ? rowLabel(p, c) : String(id);
}

/** The name of prop `key` in `c`'s library. */
const nameOf = (c: api.Companion, key: string): string => api.libraryOf(c)?.props[key]?.name ?? key;

/**
 * Whether Make Prop from Selection, Update Prop from Selection or Dissolve Prop can run on parts `ids` of `d`: as
 * propLibraryWhy says (shared/prop-menu.ts), with the parts named as the reasons name them. The prop menu state asks the
 * same function, so the menus gray what these refuse.
 */
const libraryAvailable =
  (needs: 'make' | 'update' | 'dissolve') =>
  (d: api.Design, c: api.Companion, ids: readonly number[]): Availability =>
    propLibraryWhy(d, c, ids, needs, (id) => labelOf(d, c, id));
export const propMakeAvailable = libraryAvailable('make');
export const propUpdateAvailable = libraryAvailable('update');
export const propDissolveAvailable = libraryAvailable('dissolve');

/**
 * Dissolve Prop on the prop the selection is inside: one undo step, its parts left as they are; the status bar says
 * which prop went, or core's refusal.
 */
export async function dissolveSelected(host: { readonly companion: api.Companion; companionEdit(e: api.CompanionEdit): Promise<unknown> }, ids: readonly number[], status: StatusFn): Promise<void> {
  const key = propTarget(host.companion, ids);
  if (key === 'none' || key === 'two') return;
  const name = nameOf(host.companion, key);
  try {
    await host.companionEdit(api.dissolveProp(key));
    status(TEXT.props.dissolved(name), 'note');
  } catch (err) {
    reportRefusal(err, status);
  }
}

/**
 * Whether Make Local ('placed') or Revert Overrides ('overridden') can run on parts `ids` of `d`: as the prop menu
 * state says (shared/prop-menu.ts), the same answer main's menu grays by.
 */
export function placedPropAvailable(d: api.Design, c: api.Companion, ids: readonly number[], needs: 'placed' | 'overridden', off: ReadonlySet<number> = new Set()): Availability {
  // The window's fields aren't read for these two.
  return placedPropWhy(propMenuState(d, c, ids, { project: false, relocatable: false }, off), needs);
}

/** What Make Local and Revert Overrides run on: the page's host. */
interface PropHost {
  readonly design: api.Design;
  readonly companion: api.Companion;
  edit(label: string, edits: readonly api.Edit[]): Promise<api.ChangeEvent | null>;
  companionEdit(e: api.CompanionEdit): Promise<api.ChangeEvent | null>;
}

/**
 * Make Local on parts `ids`: every placed prop they touch goes local as one undo step ("Make Local", one makePropLocal
 * over the list), a prop selected whole by its key and one selected in part by its first selected part, so core's note
 * says the whole prop went. Parts outside placed props are left as they are. The parts of those props are selected
 * after, and core's notes said in the status bar; a refusal says core's words.
 */
export async function makeLocalSelected(host: PropHost, ids: readonly number[], status: StatusFn, select: (ids: readonly number[]) => void, off: ReadonlySet<number> = new Set()): Promise<void> {
  const touched = placedTouched(host.companion, ids, off);
  if (!touched.props.size) return status(TEXT.props.needsPlaced, 'problem');
  const placed = api.placedPropsOf(host.companion).placed;
  const targets = [...touched.props].map(([key, hit]): api.PropTarget => (hit.whole ? { placed: key } : { part: hit.ids[0]! }));
  const parts = [...touched.props.keys()].flatMap((key) => placed[key]!.parts.map((p) => p.id));
  try {
    const change = await host.companionEdit(api.makePropLocal(targets));
    select(parts);
    if (change?.notes?.length) status(change.notes.join(' '), 'note');
  } catch (err) {
    reportRefusal(err, status);
  }
}

/**
 * Revert Overrides on parts `ids`: a placed prop selected whole reverts the prop (its deleted parts come back), else
 * each selected part with an override goes back to the library's, all as one undo step ("Revert Overrides"). What it
 * reverted is selected after (a whole prop's parts as they are then), and core's notes said in the status bar; a
 * refusal says core's words, and nothing to revert says so.
 */
export async function revertSelected(host: PropHost, ids: readonly number[], status: StatusFn, select: (ids: readonly number[]) => void, off: ReadonlySet<number> = new Set()): Promise<void> {
  const targets = revertTargets(host.design, host.companion, ids, off);
  if (!targets.length) return status(placedPropWhy(propMenuState(host.design, host.companion, ids, { project: false, relocatable: false }, off), 'overridden') as string, 'problem');
  try {
    const change = await host.edit(TEXT.actions['prop.revert'], targets.map((t) => api.revertPropOverrides(t)));
    const placed = api.placedPropsOf(host.companion).placed;
    select(targets.flatMap((t) => ('placed' in t ? (placed[t.placed]?.parts.map((p) => p.id) ?? []) : [t.part])));
    if (change?.notes?.length) status(change.notes.join(' '), 'note');
  } catch (err) {
    reportRefusal(err, status);
  }
}

/** What the Prop actions read and run, for the page. */
export interface PropActionDeps {
  design(): api.Design;
  companion(): api.Companion;
  /** The selection, hidden and locked parts and those outside local view left out. */
  ids(): readonly number[];
  /** Those parts (view/part-flags.ts unpickable): a placed prop counts as selected whole without them. Left out, none. */
  unpickable?(): ReadonlySet<number>;
  make(): void;
  update(): void;
  dissolve(): void;
  makeLocal(): void;
  revert(): void;
}

/**
 * Registers Object › Prop's actions in object mode, for the page: each can run as its function above says. The answer takes them out again.
 */
export function registerPropActions(r: ActionRegistry, o: PropActionDeps): () => void {
  const when = (can: (d: api.Design, c: api.Companion, ids: readonly number[]) => Availability) => (): Availability =>
    can(o.design(), o.companion(), o.ids());
  const offs = [
    r.register('prop.make', { available: when(propMakeAvailable), run: () => o.make() }, 'object'),
    r.register('prop.update', { available: when(propUpdateAvailable), run: () => o.update() }, 'object'),
    r.register('prop.dissolve', { available: when(propDissolveAvailable), run: () => o.dissolve() }, 'object'),
    ...(['makeLocal', 'revert'] as const).map((k) => {
      const a = `prop.${k}` as const;
      const needs = k === 'makeLocal' ? 'placed' : 'overridden';
      const available = (): Availability => placedPropAvailable(o.design(), o.companion(), o.ids(), needs, o.unpickable?.());
      return r.register(a, { available, run: () => o[k]() }, 'object');
    }),
  ];
  return () => offs.forEach((off) => off());
}

/**
 * File › Prop Library › Open Prop Library: the project's Props.SoH in a tab of its own (main brings forward the tab
 * that has it). With none there yet, main asks to make one; Cancel leaves everything as it was. Any other refusal is
 * said in the status bar.
 */
export async function openPropLibrary(bridge: Pick<DrydockBridge, 'openLibrary' | 'createLibrary'>, status: StatusFn): Promise<void> {
  const opened = await bridge.openLibrary();
  if (opened.ok) return;
  if (opened.reason === 'noProject') return status(TEXT.props.openNoProject, 'problem');
  if (opened.reason !== 'none') return status(opened.reason, 'problem');
  const made = await bridge.createLibrary();
  if (made.ok || made.reason === 'cancelled') return;
  status(made.reason === 'noProject' ? TEXT.props.openNoProject : made.reason, 'problem');
}

/** What File › Prop Library's actions read and run, for the page. */
export interface LibraryActionDeps {
  /** Whether the window has a project folder (Open Prop Library). */
  project(): boolean;
  open(): void;
  /** Whether the open design has placed props (Reload Library). */
  anyPlaced(): boolean;
  /** Whether a library the design names is missing, outside or another library (Relocate Library…). */
  relocatable(): boolean;
  reload(): void;
  relocate(): void;
}

/**
 * Registers File › Prop Library's actions for the window, in either mode on any tab: Open Prop Library needs a project
 * folder, else it says how to open one; Reload Library and Relocate Library… run as libraryWhy says (the fields main
 * grays their entries by).
 */
export function registerLibraryActions(r: ActionRegistry, o: LibraryActionDeps): () => void {
  const offs = [
    r.register('library.open', { available: () => (o.project() ? true : TEXT.props.openNoProject), run: () => o.open() }),
    r.register('library.reload', { available: () => libraryWhy({ anyPlaced: o.anyPlaced() }, 'anyPlaced'), run: () => o.reload() }),
    r.register('library.relocate', { available: () => libraryWhy({ relocatable: o.relocatable() }, 'relocatable'), run: () => o.relocate() }),
  ];
  return () => offs.forEach((off) => off());
}
