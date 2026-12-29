// SPDX-License-Identifier: MIT
// The workspaces of the tab row (frame/tab-row.ts) and what each works with. A workspace mounts into the page's main area and
// gets the open document, the selection, the units and the parts of the shared frame through its context. Each is registered
// (registerWorkspace) by app.ts in the order the row shows them. Here too: how hand edits are made and refused.
import { actionFor, KEYMAP, MODAL_EXTRAS, MODAL_LOCKS, shownOf, typedOf, withKeys, type ActionId, type Binding, type ModalExtra } from '../shared/keys';
import type { GridSnap } from '../shared/grid-snap';
import type { Units } from '../shared/ipc';
import { TEXT } from '../shared/text';
import * as api from '@drydock-soh/core/api';
import type { DocumentHost, DocumentSession } from './document';
import type { StatusFn } from './status-message';
import type { namedView } from './view/camera-math';
import type { CameraMoves } from './view/camera-moves';
import { withLengths } from './units';
import type { Selection } from './view/picking';
import type { ReferenceSelection } from './model/reference-selection';
import { transformEdits, TransformSession } from './view/transform';
import type { ViewPane } from './view/view-pane';
import type { ActionRegistry } from './actions/registry';
import type { ToolSlot } from './frame/tool-slot';
import type { JobSwitches } from './frame/job-switch';
import type { LayoutStore } from './frame/layout-store';
import type { LeftColumn } from './frame/left-column';
import type { ToolShelf } from './frame/tool-shelf';
import type { ViewRow } from './frame/view-row';
import type { TransformChoices } from './view/transform-choices';
import type { LibraryMenuSource } from './props/libraries';
import type { ModFeatureRegistry } from './mods/feature-registry';

/** The tabs, in the order a ship is built. */
export type TabId = 'model' | 'surface' | 'interior' | 'systems' | 'launch';

export interface WorkspaceContext extends ViewContext {
  /** The one 3D view of the window. A workspace places it with the shared frame (viewFrame); it never disposes the view. */
  view: ViewPane;
  /** The row over the view: a tab puts its switch and its own things in it while it shows (frame/view-row.ts). */
  row: ViewRow;
  /** The left column: a tab with a list of its own shows it there (frame/left-column.ts). */
  left: LeftColumn;
  /** The tool shelf's box, which viewFrame fills: its width is the user's (frame/tool-shelf.ts). */
  shelf: ToolShelf;
  /** The switches of the tabs that show one set of tools at a time (frame/job-switch.ts). */
  jobs: JobSwitches;
  /** The widths and switches kept for the next design (shared/layout.ts). */
  layout: LayoutStore;
  /** Standing in the ship and walking there (view/camera-moves.ts): what a tab stands a person in a room with. */
  moves: CameraMoves;
  /** Shared live ModFeatureRegistry for enabled mods and asset packs. Left out in standalone tests. */
  readonly modRegistry?: ModFeatureRegistry;
  /** Goes to a tab, as a click on it does. What is picked stays. */
  goTo(tab: TabId): void;
}

/** What the 3D view itself works with: all of the context that is there before the view is. */
export interface ViewContext {
  session: DocumentSession;
  selection: Selection;
  /** The selected reference picture, kept apart from the parts: picking one clears the other. */
  references: ReferenceSelection;
  units(): Units;
  /** The grid size and the snap step now, in feet (shared/grid-snap.ts): the user's setting, else the unit's default. */
  gridSnap(): GridSnap;
  /** Shows `text` in the status bar's message place, drawn as its kind says (plain when left out); '' clears it. */
  status: StatusFn;
  /** The window's actions by id: what keys, menus and the shelf run (actions/registry.ts). A workspace registers its own while mounted. */
  actions: ActionRegistry;
  /** Where a running tool shows its options, whatever tab shows: one tool at a time (frame/tool-slot.ts). */
  slot: ToolSlot;
  /** The effective keymap now (the user's overrides on KEYMAP): keys, mouse buttons, F1 and tooltips read it at each use. */
  keymap(): readonly Binding[];
  /** Whether Emulate 3 Button Mouse is on: Alt with the left button is the middle button (mouse-map.ts). */
  emulate(): boolean;
  /** Whether the wheel zooms toward the surface under the pointer (Settings.zoomToMouse); left out, it does. */
  zoomToMouse?(): boolean;
  /**
   * Sets a tooltip that names keys on an element built once: from `text()` now, and again each time the keymap changes
   * (settings-live.ts keyTips), so a rebinding shows in it at once. The answer forgets `el`.
   */
  keyTip(el: { title: string }, text: () => string): () => void;
  /** The window's Pivot and Orientation choices for G, R, S, the handles and the hull tools: one per window, never saved. */
  choices: TransformChoices;
  /** The page's prop libraries (props/libraries.ts): what the prop menu state reads of the window. Left out, none. */
  libraries?: LibraryMenuSource;
  /** The view's surface effects: Play (the effectsPlay setting) and the state, Live, Off, Low or High. Left out, none. */
  effects?: EffectsControl;
  /** The app's one switch for the parts only the game reads (View › Show Game Parts). Left out, they are off. */
  gameParts?: GamePartsControl;
}

/** Whether the parts only the game reads show, inside and out: the gameParts setting, the same in every window and tab. */
export interface GamePartsControl {
  shown(): boolean;
  /** Shows or hides them: the setting, saved by main and sent to every window. `shown` follows when it comes back. */
  set(on: boolean): void;
  /** Calls `fn` when `shown` changed; answers what stops it. */
  onChange(fn: () => void): () => void;
}

/** The view's surface effects as the Surface tab works them (app.ts makes it over view/effect-clock.ts's ticker). */
export interface EffectsControl {
  /** Whether effects play (Settings.effectsPlay). */
  playing(): boolean;
  /** Plays or pauses: the setting, saved by main and sent to every window (View › Animate Effects does the same). */
  setPlaying(on: boolean): void;
  /** The view's effect state: Live, Off, Low or High; never saved. */
  state(): api.EffectState;
  setState(s: api.EffectState): void;
  /** Calls `fn` when playing or the state change; answers what stops it. */
  onChange(fn: () => void): () => void;
  /**
   * Effect `effect`'s frame as the view draws it now (its state and clock, EffectFrames.texture), or null while it is on
   * its way or for none: the UV editor's Effects layer draws it (pre-flight ruling R10). Left out, none.
   */
  frame?(effect: number): import('three').Texture | null;
}

export interface Workspace {
  id: string;
  title: string;
  mount(el: HTMLElement, ctx: WorkspaceContext): void;
  unmount(): void;
  /**
   * Offered every key press first. True when the workspace took it (the page then does nothing more with it); a
   * workspace in the middle of something (a move, say) takes every key.
   */
  key?(e: KeyboardEvent): boolean;
  /** Offered every key release, for keys that matter while held. */
  keyUp?(e: KeyboardEvent): void;
  /** Whether the workspace is in the middle of something that menu commands must not cut into. */
  busy?(): boolean;
  /** Resolves once the edits the workspace has asked for but not made yet are made: an undo waits for it, so it takes back the newest. */
  beforeUndo?(): Promise<void>;
}

const registry: Workspace[] = [];

/** Adds a workspace after those already there. An id used twice is refused. */
export function registerWorkspace(w: Workspace): void {
  if (registry.some((x) => x.id === w.id)) throw new Error(`A workspace with the id "${w.id}" is already registered.`);
  registry.push(w);
}

export function workspaces(): readonly Workspace[] {
  return registry;
}

/** An edit by its name in a refusal, which helps Claude and nobody else: "(letDrydockKeep)", "(setRoom's belongs)", or "resizeRoom: " in front. */
const EDIT_NAME = '(?:add|adopt|attach|edit|fit|keep|lay|let|make|merge|move|refit|remove|reshape|resize|scale|set|split)[A-Z][A-Za-z]*';
const NAMES_EDIT = new RegExp(`^[a-z]+(?:[A-Z][A-Za-z]*)+: |\\s\\(${EDIT_NAME}\\b[^()]*\\)`, 'g');
/** Core names the failing edit ("edit 1 (transformParts): ..."); the status bar gets the sentence after it, without the edits it goes on to name. */
export function bareMessage(text: string): string {
  return text.replace(/^edit [0-9]+( \([A-Za-z]+\))?: /, '').replace(NAMES_EDIT, '');
}

/**
 * Shows a failed hand edit in the status bar as a problem: core's refusal (SohError) as its bare sentence, anything
 * else as its message, logged too. The one report for hand edits, whether core refused while building the edit
 * (api.handEdits on a linked copy turned to a slant) or while applying it.
 */
export function reportRefusal(err: unknown, status: StatusFn): void {
  if (!(err instanceof Error) || err.name !== 'SohError') console.error('an edit failed', err);
  status(err instanceof Error ? bareMessage(err.message) : String(err), 'problem');
}

/**
 * Makes `edits` one undo step named `label`. `edits` may be a function that builds them (elementEdit and the other
 * helpers through api.handEdits, which can refuse): it is called here, so a refusal while building is reported the same
 * way. A refusal from core (a point move that leaves a triangle with no area, say) is shown in the status bar as a
 * problem and changes nothing; so is any other failure, so that the caller's end of the session always runs. Core's routine notes ("moved 3 points of part 1") aren't shown, so the pick count the
 * step put in the bar stays. Its warnings are, in their short forms ("4 quads split into triangles"), with all of
 * core's notes as the tooltip; also when the edit changed nothing (a merge by distance that found nothing close
 * enough). `companion`, when given, is written in the same step. `say`, when given, picks one line out of core's notes to show even with no warning (a merge's "Removed 2
 * points."); it comes first, before any warnings. Never rejects: answers the refusal, or null when the edit was made.
 */
export async function commitEditsOrReport(
  host: DocumentHost,
  label: string,
  edits: readonly api.Edit[] | (() => readonly api.Edit[]),
  status: StatusFn,
  say?: (notes: readonly string[]) => string | null,
  companion?: api.CompanionEdit,
): Promise<{ refused: unknown } | null> {
  try {
    const change = await host.edit(label, typeof edits === 'function' ? edits() : edits, companion ? { companion } : undefined);
    const notes = change?.notes ?? [];
    const warnings = (change?.warnings ?? []).map((w) => w.short);
    const line = say?.(notes) ?? null;
    if (warnings.length) status([line, warnings.join(', ')].filter(Boolean).join(' '), 'warning', notes.join('; '));
    else if (line) status(line, 'note', notes.join('; '));
    return null;
  } catch (err) {
    reportRefusal(err, status);
    return { refused: err };
  }
}

/**
 * Commits the session's change (commitTransform's edits, through commitEditsOrReport): with `each` (Individual Origins,
 * the session's own when left out) one transformParts per part about its own pivot, in one step. A change that moves
 * nothing makes no edit; a refusal (a scale of 0, say) is shown in the status bar as a problem and changes nothing.
 * `say` as for commitEditsOrReport. Never rejects.
 */
export async function commitOrReport(host: DocumentHost, s: TransformSession, status: StatusFn, each?: ReadonlyMap<number, api.Vec3>, say?: () => string | null): Promise<void> {
  if (s.isIdentity()) return;
  await commitEditsOrReport(host, s.label(), transformEdits(s, each ?? s.each), status, say);
}

/**
 * Posts a confirmed session's edit, and only then tells the worker the user is no longer busy: the port keeps order, so
 * the user's move runs before a Claude call that was waiting for it. Busy goes off however posting ends, so a throw
 * from it can't leave Claude's calls waiting. `posted` runs once the edit is on its way. `post` is the posting
 * (commitOrReport; tests pass their own).
 */
export function postConfirmed(
  host: Pick<DocumentHost, 'tell'>,
  s: TransformSession,
  status: StatusFn,
  posted: () => void,
  post: (h: never, s: TransformSession, status: StatusFn) => Promise<void> = commitOrReport as never,
): Promise<void> {
  try {
    const done = post(host as never, s, status);
    posted();
    return done;
  } finally {
    host.tell({ type: 'busy', on: false });
  }
}

/**
 * The F1 list from `keymap` (the effective keymap): every binding, under its group, groups in the keymap's order. Each
 * row's keys are shownOf's, and its words have the bound keys put in (withKeys), and with `units` the lengths they name
 * in the window's unit (withLengths).
 */
export function keyGroups(keymap: readonly Binding[], units?: Units): { group: Binding['group']; rows: { shown: string; what: string }[] }[] {
  const out: { group: Binding['group']; rows: { shown: string; what: string }[] }[] = [];
  for (const b of keymap) {
    let g = out.find((x) => x.group === b.group);
    if (!g) out.push((g = { group: b.group, rows: [] }));
    const what = withKeys(b.what, keymap);
    g.rows.push({ shown: shownOf(b, undefined, keymap), what: units ? withLengths(what, units) : what });
  }
  return out;
}

export const SNAP_CODES = KEYMAP.find((b) => b.action === 'transform.snap')?.chords.map((c) => c.code) ?? [];

export type ModalRoute = 'session' | 'confirm' | 'cancel' | 'snap' | 'ignore';

/**
 * What a key press does while a move, turn or resize runs, from `keymap`'s transform rows (Blender's Transform Modal
 * Map). Ctrl itself snaps. Confirm and cancel (Enter and Esc by default) act with any modifier held, as in Blender
 * (Ctrl snaps and Shift is the plane lock, so they are often down). Then the axis and plane locks, matched with
 * Ctrl, Shift and Alt exactly, so a lock rebound to Ctrl+K fires (never with Meta held). Any other key held with Ctrl,
 * Alt or Meta is ignored, so Ctrl+Z neither locks Z nor undoes. Then the typed keys (digits, minus, the point,
 * Backspace: a fixed row), with or without Shift. A lock bound to a typed key wins over typing it. Anything else is
 * ignored until the session ends. With `extras` (the view's own sessions; the UV editor's have none) the slide's keys and the
 * reach's are answered by name.
 */
export function transformKeyRoute(
  e: { code: string; ctrl: boolean; shift: boolean; alt: boolean; meta: boolean },
  s: TransformSession,
  keymap: readonly Binding[],
  extras?: false,
): ModalRoute;
export function transformKeyRoute(e: Parameters<typeof actionFor>[0] & { meta: boolean }, s: TransformSession, keymap: readonly Binding[], extras: true): ModalRoute | { extra: ModalExtra };
export function transformKeyRoute(e: Parameters<typeof actionFor>[0] & { meta: boolean }, s: TransformSession, keymap: readonly Binding[], extras = false): ModalRoute | { extra: ModalExtra } {
  if (SNAP_CODES.includes(e.code)) return 'snap';
  const a = actionFor(e, ['transform'], keymap);
  if (a === 'transform.confirm') return 'confirm';
  if (a === 'transform.cancel') return 'cancel';
  const extra = extras && !e.meta ? MODAL_EXTRAS.find((x) => x === a) : undefined;
  if (extra) return { extra };
  const lock = a === null || e.meta ? undefined : MODAL_LOCKS[a];
  if (lock) {
    s.modal(lock);
    return 'session';
  }
  if (e.ctrl || e.alt || e.meta) return 'ignore';
  const typed = typedOf(e.code);
  if (typed === null) return 'ignore';
  s.modal({ typed });
  return 'session';
}

export const NAMED_VIEWS: Partial<Record<ActionId, Parameters<typeof namedView>[1]>> = {
  'view.front': 'front',
  'view.back': 'back',
  'view.right': 'right',
  'view.left': 'left',
  'view.top': 'top',
  'view.bottom': 'bottom',
};

/** Whether the camera counts as on a named view after command `a`: a numpad view puts it there, everything else (a flip, ortho) leaves it as it was. */
export function namedAfter(a: ActionId, was: boolean): boolean {
  return NAMED_VIEWS[a] ? true : was;
}
