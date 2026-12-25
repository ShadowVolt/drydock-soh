// SPDX-License-Identifier: MIT
// The 3D cursor's actions in the registry: Shift+right-click places it where the press lands (view/landing.ts), Shift+C
// puts it at the origin and frames all, and Shift+S opens the Snap menu (also Object › Snap and Mesh › Snap): Cursor to
// Selected, Cursor to World Origin, Cursor to Grid, and Selection to Cursor. The cursor is kept beside the design's
// companion (DocumentHost.setCursor): a cursor move adds no undo step, and undo never moves it. Selection to Cursor is a
// move of the selection, one undo step, through the same edits as G. viewCursorDeps lends the view's calls.
//
// Prior art: Blender's 3D cursor: Shift+right-click places it on the surface under the pointer, View › Align View ›
// Center Cursor and Frame All (Shift+C), and the Snap menu (Shift+S) with Selection to Cursor's Keep Offset form, where
// the selection keeps its shape and its center goes to the cursor.
import * as api from '@drydock-soh/core/api';
import type { ActionId } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import { elementEdit, ElementPreview } from '../model/element-transform';
import type { StatusFn } from '../status-message';
import { FloatingMenu } from '../view/floating-menu';
import { locationOf } from '../view/item-math';
import { movableIds } from '../view/transform';
import type { ViewPane } from '../view/view-pane';
import { commitEditsOrReport, reportRefusal } from '../workspaces';
import type { ActionHandler, ActionRegistry, Availability } from './registry';

type Mode = 'object' | 'edit';
type Px = readonly [number, number];

/** A Snap menu entry, as the floating menu shows it. */
export interface SnapEntry {
  id: ActionId;
  label: string;
  enabled: boolean;
  why?: string;
}

export interface CursorDeps {
  host(): DocumentHost;
  /** Where a press at `px` lands without Ctrl (landing.ts). */
  landAt(px: Px): api.Vec3 | null;
  /** For Place with a Click in a menu, which names no place: the next click in the view goes to `done`. */
  pickPlace(done: (px: Px) => void): void;
  /**
   * How many parts are selected in object mode, or points, edges or faces picked in edit mode: Cursor to Selected and
   * Selection to Cursor run with one or more, the same rule the Object and Mesh menus gray their entries by.
   */
  selected(mode: Mode): number;
  /** The box center of every selected part in object mode (movable or not: nothing moves), or the pick's median in edit mode; null for none. */
  selectionCenter(mode: Mode): api.Vec3 | null;
  /**
   * What Selection to Cursor moves: the box center of the selected parts that can be moved in object mode (null when
   * none can) and how many selected parts can't (`left`), or in edit mode the pick's median and 0.
   */
  movable(mode: Mode): { center: api.Vec3 | null; left: number };
  /** The edit that moves the selection by `by` feet (transformParts of the movable ids, or the pick's moveElements through elementEdit). */
  moveSelection(mode: Mode, by: api.Vec3): api.Edit[] | null;
  /** Before the step, in object mode: what gives the line about the parts out of sight that stayed (ShownParts.watchLeft). */
  watchLeft?(mode: Mode): () => string | null;
  /** Called once a Selection to Cursor ends, with a step or without (the pick lets go of the moves it expected). */
  moveEnded?(): void;
  gridFt(): number;
  frameAll(): void;
  /** Opens the Snap menu at `at` (the pointer when left out); a chosen entry runs its action. */
  openMenu(at: Px | undefined, title: string, entries: readonly SnapEntry[]): void;
  status: StatusFn;
  /** The user acted (Claude's marks go), as each view action counts. */
  acted?(): void;
}

/** The Snap menu's entries, in Blender's order, as Object › Snap and Mesh › Snap list them. */
export const SNAP_ACTIONS = ['cursor.toSelected', 'cursor.toOrigin', 'cursor.toGrid', 'selection.toCursor'] as const satisfies readonly ActionId[];

const SNAP_LABELS: Readonly<Record<(typeof SNAP_ACTIONS)[number], string>> = {
  'cursor.toSelected': TEXT.cursor.toSelected,
  'cursor.toOrigin': TEXT.cursor.toOrigin,
  'cursor.toGrid': TEXT.cursor.toGrid,
  'selection.toCursor': TEXT.cursor.selectionToCursor,
};

const ORIGIN: api.Vec3 = [0, 0, 0];
/** A move shorter than this (feet) on every axis is none: the selection is already on the cursor. */
const SAME_FT = 1e-9;

/** The nearest grid crossing on all three axes, no -0. */
export function cursorToGrid(at: api.Vec3, gridFt: number): api.Vec3 {
  const snap = (c: number): number => {
    const v = Math.round(c / gridFt) * gridFt;
    return v === 0 ? 0 : v;
  };
  return [snap(at[0]), snap(at[1]), snap(at[2])];
}

/** Registers the cursor's actions, for object mode and for edit mode. The answer takes them out again. */
export function registerCursorActions(r: ActionRegistry, d: CursorDeps): () => void {
  const offs: (() => void)[] = [];
  const put = (at: api.Vec3): Promise<void> => d.host().setCursor(at).then(() => undefined);
  // One rule with the menus (model-menus.ts `needs`): a part selected, or something picked.
  const needs = (mode: Mode): Availability => (d.selected(mode) > 0 ? true : mode === 'object' ? TEXT.menu.needsParts : TEXT.edit.nothingPicked);

  /**
   * Selection to Cursor: the parts that can be moved (or the pick) moved by the cursor minus their center, one undo
   * step; none when they are there already. With none that can move it says so; parts that can't move stay, said once.
   */
  const selectionToCursor = async (mode: Mode): Promise<void> => {
    const host = d.host();
    const { center: c, left } = d.movable(mode);
    if (!c) return d.status(TEXT.cursor.cantMoveSelected, 'problem');
    const at = host.cursor;
    const by: api.Vec3 = [at[0] - c[0], at[1] - c[1], at[2] - c[2]];
    if (by.every((x) => Math.abs(x) < SAME_FT)) return left > 0 ? d.status(TEXT.cursor.someStayed(left), 'note') : undefined;
    let edits: api.Edit[] | null = null;
    try {
      edits = d.moveSelection(mode, by);
    } catch (err) {
      reportRefusal(err, d.status); // core refused while building it (a linked copy turned to a slant)
    }
    const stayed = d.watchLeft?.(mode);
    const failed = edits ? await commitEditsOrReport(host, TEXT.cursor.selectionToCursor, edits, d.status, stayed) : { refused: null };
    d.moveEnded?.();
    if (failed === null && left > 0) d.status(TEXT.cursor.someStayed(left), 'note');
  };

  for (const mode of ['object', 'edit'] as const) {
    const on = (id: ActionId, h: ActionHandler): void => {
      const run = h.run;
      offs.push(r.register(id, { ...h, run: (at) => (d.acted?.(), run(at)) }, mode));
    };
    on('cursor.place', {
      run: (at) => {
        const place = (px: Px): void => {
          const p = d.landAt(px);
          if (!p) return d.status(TEXT.cursor.nowhere, 'problem');
          void put(p);
        };
        return at ? place(at) : d.pickPlace(place);
      },
    });
    on('view.cursorCenterFrame', {
      run: () => {
        d.frameAll();
        return put(ORIGIN);
      },
    });
    on('snap.menu', {
      run: (at) => {
        const entries = SNAP_ACTIONS.map((id): SnapEntry => {
          const can = r.available(id, mode) ?? true;
          return { id, label: SNAP_LABELS[id], enabled: can === true, ...(can !== true ? { why: can } : {}) };
        });
        d.openMenu(at, TEXT.cursor.snap, entries);
      },
    });
    on('cursor.toSelected', {
      available: () => needs(mode),
      run: () => {
        const c = d.selectionCenter(mode);
        return c ? put(c) : undefined;
      },
    });
    on('cursor.toOrigin', { run: () => put(ORIGIN) });
    on('cursor.toGrid', { run: () => put(cursorToGrid(d.host().cursor, d.gridFt())) });
    on('selection.toCursor', { available: () => needs(mode), run: () => selectionToCursor(mode), repeatable: true });
  }
  return () => {
    for (const off of offs.splice(0)) off();
  };
}

/** Edit mode's Selection to Cursor: the pick moved by `by` through elementEdit (moveElements, which relights), as a confirmed G. */
export function pickMoveEdits(
  part: number,
  elements: api.MeshElements,
  by: api.Vec3,
  live: api.Companion['symmetry'],
  uv: 'keep' | 'correct',
  links?: api.Companion['links'],
): api.Edit[] {
  return elementEdit(part, elements, api.translation(by), live, uv, links);
}

/** The view's calls the cursor's actions use: `run` runs a Snap menu entry's action. */
export function viewCursorDeps(view: ViewPane, o: { host(): DocumentHost; run(id: ActionId, mode: Mode, at?: Px): void; status: StatusFn; gridFt(): number }): CursorDeps {
  const menu = new FloatingMenu();
  /** The mark a Selection to Cursor in edit mode started from, while the pick waits to follow its points. */
  let expecting: string | null = null;
  return {
    host: o.host,
    landAt: (px) => view.landAt(px, false),
    pickPlace: (done) => view.clickOnce(TEXT.frame.placeCursorPrompt, done),
    selected: (mode) => (mode === 'edit' ? (view.edit.selection?.picked.length ?? 0) : view.selection.ids.length),
    selectionCenter: (mode) => {
      if (mode === 'edit') return view.edit.selection?.pivot() ?? null;
      const ids = view.selection.moving;
      const box = ids.length ? view.scene.pickBox(ids) : null;
      return box ? locationOf(box) : null;
    },
    movable: (mode) => {
      if (mode === 'edit') return { center: view.edit.selection?.pivot() ?? null, left: 0 };
      const { ok, refused } = movableIds(o.host().design, view.selection.moving);
      const box = ok.length ? view.scene.pickBox(ok) : null;
      return { center: box ? locationOf(box) : null, left: refused.length };
    },
    watchLeft: (mode) => (mode === 'object' ? view.shown.watchLeft(view.selection.ids) : () => null),
    moveSelection: (mode, by) => {
      if (mode === 'object') {
        const { ok } = movableIds(o.host().design, view.selection.moving);
        return ok.length ? [api.transformParts(ok, api.translation(by))] : null;
      }
      const e = view.edit;
      const sel = e.selection;
      const elements = sel?.elements();
      if (!sel || !elements) return null;
      // Where the picked points go, so the pick follows them through the step, its undo and its redo, as after G.
      expecting = o.host().mark;
      e.moves.expect(new ElementPreview(sel.topology, sel.pointIndices(), e.clip(), e.mirror()).moves(api.translation(by)), expecting);
      return e.body.commits(pickMoveEdits(sel.part, elements, by, e.live(), e.correctUvs ? 'correct' : 'keep', e.links()));
    },
    moveEnded: () => {
      // No step came (a refusal, or nothing to move): the record goes before another step from the same state could take it.
      if (expecting !== null && o.host().mark === expecting) view.edit.moves.drop();
      expecting = null;
    },
    gridFt: o.gridFt,
    frameAll: () => view.frameAll(),
    openMenu: (at, title, entries) => {
      const px = at ?? view.pointer ?? [view.viewport.cssSize[0] / 2, view.viewport.cssSize[1] / 2];
      const mode = view.mode;
      menu.show(view.element, px, title, entries, (c) => o.run(c.id, mode, px));
    },
    status: o.status,
    acted: () => view.userActed(),
  };
}
