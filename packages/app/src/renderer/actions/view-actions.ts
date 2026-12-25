// SPDX-License-Identifier: MIT
// The view's actions in the registry: the named views, framing, ortho and flip, the selection in object mode, the
// tools, G, R and S, Tab, the box, the tool menu, the loft, the zoom rows when a key is bound to them, hide, show and
// lock in object mode, local view, and the display modes (wireframe, X-Ray, face orientation), which run mid-drag. Select All takes the whole ship but what the user hid or locked, parts out of sight too (part-flags.ts). Each body is what the view's own switch did before
// (view/view-pane.ts); the view lends the calls they need (ActionView). Each run counts as the user acting, so
// Claude's marks go (ClaudeMarks.userActed). The cuts (the floor view, Page Up and Page Down, the height cut and the
// clipping box) are the page's own: one CutView per page, so each tab keeps its own (view/cut-view.ts); so are Stand
// here and walk navigation (view/camera-moves.ts).
import { withKeys, type ActionId, type Binding } from '../../shared/keys';
import type { Units } from '../../shared/ipc';
import type * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { toggled, type DisplayState } from '../../shared/display-state';
import { TEXT } from '../../shared/text';
import { NAMED_VIEWS, namedAfter } from '../workspaces';
import { clipOf, flipView, namedView, zoomAt } from '../view/camera-math';
import type { ShownParts } from '../view/part-flags';
import type { Selection } from '../view/picking';
import type { TransformMode } from '../view/transform';
import type { ViewTool } from '../view/view-pane';
import type { Viewport } from '../view/viewport';
import type { ClipWait } from '../view/press';
import { boxPlanes, CutView, cutLabel, floorStrip, heightStrip, pageCut, setPageCut } from '../view/cut-view';
import type { DocumentSession } from '../document';
import type { CameraMoves } from '../view/camera-moves';
import type { StatusFn } from '../status-message';
import type { ActionHandler, ActionRegistry } from './registry';

/** What the view lends its actions (view/view-pane.ts's ViewPane). */
export interface ActionView {
  readonly viewport: Pick<Viewport, 'orbit' | 'frameSelected' | 'cssSize' | 'invalidate' | 'placedCamera'> & Partial<Pick<Viewport, 'level'>>;
  /** Which parts are in sight, how they are drawn (ShipScene.display, setDisplay), and the planes they are cut by. */
  readonly scene: { inSight(id: number): boolean; readonly display: DisplayState; setDisplay(s: DisplayState): void; setClipPlanes(p: THREE.Plane[]): void };
  readonly selection: Selection;
  /** Hide, show, lock and local view (part-flags.ts), and what is taken when much is taken at once. */
  readonly shown: Pick<ShownParts, 'whole' | 'withAlong' | 'hide' | 'showHidden' | 'lock' | 'unlockAll' | 'toggleLocal' | 'localIds'>;
  /** Whether the camera sits on a named view (numpad), so its vectors are meant to be world axes. */
  readonly onNamedView: boolean;
  /** The user moved the camera: it stops following the design's box, and the worker is told; `named` sets onNamedView. */
  cameraMoved(named?: boolean): void;
  /** Fits the whole design, and goes on following its box until the user moves the camera. */
  frameAll(): void;
  tellView(): void;
  setTool(tool: ViewTool): void;
  /** G, R or S on the selected parts, or in edit mode on the pick. */
  start(mode: TransformMode): void;
  /** Tab: edit mode on or off, any menu and press under way dropped. */
  toggleMode(): void;
  openLinked(): void;
  /** B or Shift+B: the next drag draws a box that adds or takes away; with `clip` (Alt+B), the clipping box's region. */
  armBox(how: 'add' | 'remove', clip?: ClipWait): void;
  openToolMenu(): void;
  /** Whether the loft can open now: in object mode. */
  readonly loftOpens: boolean;
  openLoft(): void;
  /** Whether the loft is open. */
  readonly loftOpen: boolean;
  /** Takes out the loft's cross-section under the pointer, if there is one. */
  removeLoftRing(): void;
  /** tool.cancel: calls off what a tool is doing in the view; false when nothing was (ViewPane.cancelTool). */
  cancelTool(): boolean;
  userActed(): void;
}

const TOOLS: Partial<Record<ActionId, ViewTool>> = {
  'tool.select': 'select',
  'tool.move': 'move',
  'tool.rotate': 'rotate',
  'tool.scale': 'scale',
  'tool.measure': 'measure',
  'tool.annotate': 'annotate',
  'tool.eraser': 'eraser',
};

const MODES: Partial<Record<ActionId, TransformMode>> = {
  'transform.move': 'move',
  'transform.rotate': 'rotate',
  'transform.scale': 'scale',
};

/** What the page lends the cuts: its design, status bar, unit and keys, and the view's element (the strip, the smoke hook). */
export interface CutDeps {
  session: Pick<DocumentSession, 'host' | 'onState'>;
  status: StatusFn;
  units(): Units;
  keymap(): readonly Binding[];
  /** The view's element: the height cut's strip is placed in it, and its `data-clip` holds the planes (read by the smoke test). */
  element: HTMLElement;
  /** The status bar's place for what is cut (cutLabel), shown while a cut or a box is on. */
  shows: HTMLElement;
  /** Calls `fn` on each unit switch (ViewPane.onUnits), so the note and the strip show the new unit at once. */
  onUnits(fn: () => void): () => void;
  /** How high over a floor the ship is cut at first (Settings.floorCutFt), and what keeps the height the strip is set to for the tabs opened later. */
  floorCutFt?: number;
  saveFloorCut?(ft: number): void;
}

/**
 * Registers the view's actions, and makes the page's CutView (with `cutDeps`, the cuts follow the open design). The
 * answer takes them out again.
 */
export function registerViewActions(r: ActionRegistry, view: ActionView, cutDeps?: CutDeps, moves?: CameraMoves): () => void {
  const offs: (() => void)[] = [];
  /** Registers `run` for `id` (in `mode` only when given): a run counts as the user acting. */
  const add = (id: ActionId, run: () => void, mode?: 'object' | 'edit', more: Omit<ActionHandler, 'run'> = {}): void => {
    offs.push(
      r.register(
        id,
        {
          ...more,
          run: () => {
            run();
            view.userActed();
          },
        },
        mode,
      ),
    );
  };
  const sel = (): Selection => view.selection;

  for (const [a, named] of Object.entries(NAMED_VIEWS) as [ActionId, NonNullable<(typeof NAMED_VIEWS)[ActionId]>][]) {
    add(a, () => {
      // From a side of what is level in the view.
      const { level } = view.viewport;
      view.viewport.orbit = { ...namedView(view.viewport.orbit, named), ...(level ? { up: level } : {}) };
      view.cameraMoved(namedAfter(a, view.onNamedView));
    });
  }
  for (const [a, tool] of Object.entries(TOOLS) as [ActionId, ViewTool][]) add(a, () => view.setTool(tool));
  for (const [a, mode] of Object.entries(MODES) as [ActionId, TransformMode][]) add(a, () => view.start(mode));
  add('mode.toggle', () => view.toggleMode());
  // In edit mode these are the pick's (model/edit-actions.ts).
  // Hidden and locked parts, and those outside local view, are left out (the active part can always be picked). Those
  // out of sight come first, so that the last one, the active part, is one the user sees.
  const whole = (): number[] => {
    const seen = (id: number): number => Number(view.scene.inSight(id));
    return view.shown.whole().sort((a, b) => seen(a) - seen(b));
  };
  add('select.all', () => sel().set([...whole().filter((id) => id !== sel().active), ...(sel().active === null ? [] : [sel().active!])]), 'object');
  add('select.none', () => sel().click(null), 'object');
  add('select.invert', () => {
    const had = new Set(sel().ids);
    sel().set(view.shown.withAlong(whole().filter((id) => !had.has(id) && view.scene.inSight(id))));
  }, 'object');
  add('select.linked', () => view.openLinked(), 'object');
  add('select.box', () => view.armBox('add'));
  add('select.boxRemove', () => view.armBox('remove'));
  add('tool.menu', () => view.openToolMenu());
  add('view.frameAll', () => {
    view.frameAll();
    view.tellView();
  });
  add('view.frameSelected', () => {
    if (sel().ids.length) {
      view.viewport.frameSelected(sel().ids);
      view.cameraMoved();
    }
  });
  add('view.flip', () => {
    const { level } = view.viewport;
    const { up: _, ...told } = view.viewport.orbit;
    view.viewport.orbit = level ? { ...flipView(told), up: level } : flipView(view.viewport.orbit);
    view.cameraMoved(namedAfter('view.flip', view.onNamedView));
  });
  add('view.ortho', () => {
    view.viewport.orbit = { ...view.viewport.orbit, ortho: !view.viewport.orbit.ortho };
    view.cameraMoved();
  });
  // A key bound to a zoom row steps once a press, about the view's center; the wheel zooms at the pointer (view-pane.ts).
  for (const [a, steps] of [['nav.zoomIn', 1], ['nav.zoomOut', -1]] as const) {
    add(a, () => {
      const [w, h] = view.viewport.cssSize;
      if (w <= 0 || h <= 0) return;
      view.viewport.orbit = zoomAt(view.viewport.orbit, steps, [0, 0], w / h);
      view.cameraMoved(view.onNamedView);
    });
  }
  // Object › Show/Hide: each a step on the game's own flags. A running move (a Shift+D copy too) keeps them out (busy).
  const needsParts = { available: () => (sel().ids.length ? true : TEXT.menu.needsParts) };
  add('object.hide', () => view.shown.hide('selected'), 'object', { ...needsParts, repeatable: true });
  add('object.hideUnselected', () => view.shown.hide('unselected'), 'object');
  add('object.showHidden', () => void view.shown.showHidden(), 'object');
  add('object.lock', () => view.shown.lock(), 'object', needsParts);
  add('object.unlockAll', () => view.shown.unlockAll(), 'object');
  add('view.localView', () => view.shown.toggleLocal(), undefined, { available: () => (view.shown.localIds !== null || sel().ids.length ? true : TEXT.flags.localNeedsParts) });
  // View › As in Game, Form, Wireframe, X-Ray and Face Orientation: view state only (no undo step), kept by the window. They run while a
  // move, turn or resize runs (whileBusy): the drawing changes and the drag goes on. The worker is told, for
  // render_view's as_user.
  for (const [a, what] of [['view.asInGame', 'game'], ['view.form', 'form'], ['view.wireframe', 'wireframe'], ['view.xray', 'xray'], ['view.faceOrientation', 'faceOrientation']] as const) {
    add(a, () => {
      view.scene.setDisplay(toggled(view.scene.display, what));
      view.viewport.invalidate();
      view.tellView();
    }, undefined, { whileBusy: true });
  }
  add('tool.loft', () => view.openLoft(), undefined, { available: () => (view.loftOpens ? true : TEXT.frame.loftObjectMode) });
  // Stand here: with a point (its mouse row), there; from the menu or F3, at the next click. Walk navigation (Shift+`).
  offs.push(
    r.register('view.standHere', {
      run: (at) => {
        if (at) moves?.standAt([at[0], at[1]]);
        else moves?.armStand();
        view.userActed();
      },
    }, 'object'),
  );
  add('view.walk', () => moves?.startWalk());
  add('loft.remove', () => view.removeLoftRing(), undefined, { available: () => (view.loftOpen ? true : TEXT.loft.notOpen) });
  offs.push(registerCuts(add, view, cutDeps, moves));
  return () => offs.forEach((off) => off());
}

/**
 * The cuts' actions over the page's one CutView: View › Floor View, Page Up and Page Down, View › Height Cut and Alt+B.
 * View state only: no undo step, nothing saved. Each change redraws, and the worker is told (WindowView.clip, for
 * render_view's as_user). While `moves` stands or walks, the cut drawn rises. The answer stops the following.
 */
function registerCuts(add: (id: ActionId, run: () => void) => void, view: ActionView, deps: CutDeps | undefined, moves?: Pick<CameraMoves, 'standingEye' | 'onStanding'>): () => void {
  const status: StatusFn = (t, k) => deps?.status(t, k);
  const keymap = (): readonly Binding[] => deps?.keymap() ?? [];
  const cut = new CutView({ scene: { setClipPlanes: (p) => view.scene.setClipPlanes(p) }, invalidate: () => view.viewport.invalidate(), status, units: () => deps?.units() ?? 'ft', ...(deps?.floorCutFt !== undefined ? { aboveFt: deps.floorCutFt } : {}) });
  setPageCut(cut);
  const offs: (() => void)[] = [() => void (pageCut() === cut && setPageCut(null))];
  /** The status bar's note of what is cut, in the unit shown now. */
  const note = (): void => {
    if (!deps) return;
    deps.shows.textContent = cutLabel(cut, deps.units());
    deps.shows.hidden = deps.shows.textContent === '';
  };
  let told = '';
  offs.push(
    cut.onChange(() => {
      const clip = JSON.stringify(cut.planes().map(clipOf));
      if (deps) {
        deps.element.dataset.clip = clip; // read by the smoke test
        note();
      }
      if (clip === told) return;
      told = clip;
      view.tellView();
    }),
  );
  if (deps) {
    // The open design: each step reads the floors again; another design in the tab starts with no cut.
    let host = deps.session.host;
    const follow = (): void => cut.setDesign(host.design, host.companion);
    let offHost = host.onChange(follow);
    follow();
    offs.push(
      deps.session.onState(() => {
        if (deps.session.host === host) return;
        offHost();
        host = deps.session.host;
        offHost = host.onChange(follow);
        cut.clear();
        follow();
      }),
      () => offHost(),
      heightStrip(deps.element, cut, () => deps.units(), (fn) => deps.onUnits(fn)),
      floorStrip(deps.element, cut, () => deps.units(), (fn) => deps.onUnits(fn), (ft) => deps.saveFloorCut?.(ft)),
      deps.onUnits(note),
    );
  }
  // Standing or walking raises the cut drawn; the set cut stays (CutView.stand).
  if (moves) {
    const stand = (): void => cut.stand(moves.standingEye?.[2] ?? null);
    offs.push(moves.onStanding(stand));
    stand();
  }
  const target = (): api.Vec3 => view.viewport.orbit.target;
  add('view.floorView', () => cut.floorView(cut.cut.kind !== 'floor', target()));
  add('floor.up', () => cut.step(1, target()));
  add('floor.down', () => cut.step(-1, target()));
  add('view.heightCut', () => {
    if (cut.cut.kind === 'height') {
      cut.heightCut(null);
      return status(TEXT.cut.heightOff);
    }
    // At the height the view looks at, inside the design's height.
    const [lo, hi] = cut.zRange() ?? [-Infinity, Infinity];
    cut.heightCut(Math.min(hi, Math.max(lo, target()[2])));
  });
  add('view.clipBox', () => {
    if (cut.box) {
      cut.clipBox(null);
      return status(TEXT.cut.boxOff);
    }
    view.armBox('add', {
      done: (rect) => {
        const [w, h] = view.viewport.cssSize;
        if (w <= 0 || h <= 0) return status('');
        cut.clipBox(boxPlanes(view.viewport.placedCamera(), { x0: rect[0], y0: rect[1], x1: rect[2], y1: rect[3] }, { w, h }));
        status(withKeys(TEXT.cut.boxOn, keymap()));
      },
      // Called off (let go in place, Esc, another button or B): the prompt goes.
      off: () => status(''),
    });
    status(withKeys(TEXT.cut.boxPrompt, keymap()));
  });
  return () => offs.forEach((off) => off());
}
