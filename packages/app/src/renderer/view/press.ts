// SPDX-License-Identifier: MIT
// What a left press in the view does, as Blender's Tweak tool and its transform tools' default drag: a press on a
// handle drags it; on the selection it moves, turns or resizes it (the tool says which); with the Select tool on a part
// or picture not selected, it selects that first; anywhere else, or with Shift or Ctrl held, a drag draws a box. The
// press only chooses: it becomes a drag past a click's 3 px (isClick), and a press released in place is a click. Edit
// mode follows the same rule with the points, edges or faces of its pick in place of parts, and its handles sit at the
// picked points' median.
//
// Prior art: Blender's Tweak tool (Toolbar: Tweak) and Select Box as the drag on empty space; its transform tools
// start a free move, turn or resize from a drag on the selection. In edit mode, Blender's gizmos at the selection's
// Median Point (Transform Pivot Point). While a hull tool waits for the view (ToolPointer), a drag draws its line
// (Slice, as Blender's Bisect) in place of a tweak or a box, and a click goes to it first (Plates' clicks on the skin).
// A tool whose drag sets a value (push-pull, inset, bevel, as Blender's E, I and Ctrl+B) takes the drag the same way.
import type * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { boxHow, type BoxArmed } from '../model/edit-mode';
import { HANDLE_PX, handleLock, type HandleHit, type HandleTool } from './handles';
import type { Lock, TransformMode, TransformStart } from './transform';
import { GLOBAL_FRAME, type Frame } from './orientation';
import { isClick } from './navigation';
import type { KeyContext } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import type { ReferenceSelection } from '../model/reference-selection';
import { choosePick, hitsAt, type ClickMemory, type Selection } from './picking';
import type { Thing, Things } from './things';
import type { ReferencePlanes } from './reference-planes';
import type { ShipScene } from './ship-scene';
import { BoxDrag } from './box-drag';
import { DOUBLE_MS } from '../mouse-map';

type Px = readonly [number, number];

/** What is under a press: a handle, a part, a reference picture or an edit-mode element, and whether it is selected. */
export type PressTarget =
  | { handle: HandleHit }
  /** `take`: the parts a click on it takes, when that is more than the part or another one (things.ts). */
  | { part: number; picked: boolean; take?: readonly number[] }
  | { plane: string; locked: boolean; picked: boolean }
  | ElementTarget
  | null;

/**
 * What a press becomes once it moves: a handle drag, a tweak of the selection (after picking the target), or a box.
 * pressAction never gives 'click' (a press let go in place is the click), so ViewPress treats it as a box.
 */
export type PressAction = 'handle' | 'tweak' | 'pickThenTweak' | 'box' | 'click' | 'line' | 'gizmo' | 'value';

/**
 * A tweak with the Scale tool measures its factor against the press's distance from the pivot, but never less than
 * this share of the view's shorter side: a press on or near the pivot (where the part usually is) then grows smoothly.
 */
export const TWEAK_SCALE_FLOOR = 1 / 8;

/**
 * How a session starts from the pointer: a handle's drag along its axis, or a tweak of the selection from the press;
 * `far`, an edit-mode tweak pressed on the half live symmetry replaces.
 */
export type DragStart = { kind: 'handle'; axis: HandleHit; press: Px; shift: boolean } | { kind: 'tweak'; press: Px; far?: boolean };

/**
 * What a drag sets in the session's start: a box or arrow keeps to its axis (a scale box with Shift at the press to the
 * other two, D1), the Scale tool's circle and a tweak to none. A scale box measures against the drawn arrow, not the
 * press's distance from the pivot; the circle by the pointer's distance from the pivot, as S does; a tweak the same,
 * that distance floored at TWEAK_SCALE_FLOOR of the view's shorter side. `view` is the view's size in CSS pixels.
 */
export function dragFields(mode: TransformMode, drag: DragStart | undefined, ftPerPx: number, view: readonly [number, number]): Pick<TransformStart, 'lock' | 'scaleRefFt' | 'scaleFloorPx'> {
  if (!drag) return {};
  if (drag.kind === 'tweak') return mode === 'scale' ? { scaleFloorPx: Math.min(view[0], view[1]) * TWEAK_SCALE_FLOOR } : {};
  const { axis, shift } = drag;
  if (axis === 'even') return {};
  return mode === 'scale' ? { lock: handleLock(axis, shift), scaleRefFt: HANDLE_PX * ftPerPx } : { lock: { kind: 'axis', axis } };
}

/**
 * The tool a press acts with: Move, Rotate and Scale act as Select while the handles are off (the Surface tab), the other
 * tools as they are. The tool the user chose is kept elsewhere, so the Model tab gives it back.
 */
export function actingTool<T extends string>(tool: T, handlesOff: boolean): T | 'select' {
  return handlesOff && (tool === 'move' || tool === 'rotate' || tool === 'scale') ? 'select' : tool;
}

/**
 * The tool kept after the user picks `next`: with the handles off, picking Select while Select already acts (the chosen
 * tool is Move, Rotate or Scale, shown as Select) changes nothing, so the tool chosen before comes back on Model.
 */
export function storedToolAfter<T extends string>(stored: T, next: T, handlesOff: boolean): T {
  return next === 'select' && handlesOff && actingTool(stored, true) === 'select' ? stored : next;
}

/** What a drag does with `tool`, in words: a selection box where the handles are off, else the tool's own line. */
export function dragWords(tool: 'select' | 'move' | 'rotate' | 'scale', handlesOff: boolean): string {
  return handlesOff ? TEXT.tools.dragBox : TEXT.tools.drag[tool];
}

/** The status line for a tool as it is picked: how Measure, Annotate and the Eraser start, else what a drag does (dragWords). */
export function toolWords(tool: HandleTool | 'measure' | 'annotate' | 'eraser', handlesOff: boolean): string {
  return tool === 'measure' ? TEXT.measure.start : tool === 'annotate' ? TEXT.sketch.start : tool === 'eraser' ? TEXT.sketch.eraseStart : dragWords(tool, handlesOff);
}

/**
 * The rule, in order: after B (or Shift+B) a box; a handle drags; Shift or Ctrl draw a box that adds or takes away (a
 * click with Shift still toggles, decided at the release); a locked picture is never dragged, so a box. The Select tool
 * tweaks what it presses on, picking it first when it isn't selected; Move, Rotate and Scale tweak only what is
 * selected and draw a box from anything else. Nothing under the press: a box. `still` (the handles are off): a box from
 * anything, after B's.
 */
export function pressAction(o: { tool: HandleTool; target: PressTarget; shift: boolean; ctrl: boolean; boxArmed: boolean; still: boolean }): PressAction {
  const t = o.target;
  if (o.boxArmed) return 'box';
  // A view that moves nothing (the Surface tab, handles off): every drag is a box, or the Select tool would move the part being textured.
  if (o.still) return 'box';
  if (t && 'handle' in t) return 'handle';
  if (o.shift || o.ctrl || !t) return 'box';
  if ('plane' in t && t.locked) return 'box';
  if (o.tool === 'select') return t.picked ? 'tweak' : 'pickThenTweak';
  return t.picked ? 'tweak' : 'box';
}

/**
 * An edit-mode element under a press, picked when the pick holds it (EditMode.elementTarget); `far` when it lies on the
 * half live symmetry replaces.
 */
export type ElementTarget = { element: number; picked: boolean; far: boolean };

/**
 * The target of a press. In object mode: the handle under it, else the nearest part hit, else (only when no part is
 * hit) the shown picture hit, picked when it is the selected one. In edit mode (`element`): the handle, else the
 * element under the press.
 */
export function pressTarget(
  o:
    | { handle: HandleHit | null; element: ElementTarget | null }
    | { handle: HandleHit | null; hit: { part: number; take?: readonly number[] } | null; plane: { id: string; locked: boolean } | null; selection: Selection; pickedPlane: string | null },
): PressTarget {
  if (o.handle !== null) return { handle: o.handle };
  if ('element' in o) return o.element;
  if (o.hit) {
    const { part, take } = o.hit;
    const ids = new Set(o.selection.ids);
    return { part, picked: ids.has(part) || (take !== undefined && take.every((id) => ids.has(id))), ...(take ? { take } : {}) };
  }
  if (o.plane) return { plane: o.plane.id, locked: o.plane.locked, picked: o.pickedPlane === o.plane.id };
  return null;
}

/**
 * pressTarget for the view as it is: `handle` is the handle under the press (or null); the ray through the press is
 * asked for only when there is none, and meets the parts (hitsAt) and then the shown pictures.
 */
export function targetInView(o: {
  handle: HandleHit | null;
  ray: () => THREE.Ray;
  scene: ShipScene;
  planes: ReferencePlanes;
  companion: api.Companion;
  selection: Selection;
  pickedPlane: string | null;
  /** Parts a press passes through (the locked ones: ShownParts.unpickable). */
  skip?: ReadonlySet<number>;
  things?: Things;
}): PressTarget {
  const ray = o.handle === null ? o.ray() : null;
  const [part, ...behind] = ray ? hitsAt(o.scene, ray, o.skip) : [];
  const plane = ray && part === undefined ? o.planes.hit(ray, (p) => p.shown) : null;
  const locked = plane ? (o.companion.references.find((r) => r.id === plane.id)?.locked ?? false) : false;
  return pressTarget({
    handle: o.handle,
    hit: part === undefined ? null : { part, ...(o.things ? { take: o.things.at(part, behind).ids } : {}) },
    plane: plane ? { id: plane.id, locked } : null,
    selection: o.selection,
    pickedPlane: o.pickedPlane,
  });
}

/**
 * Where the handles are drawn, which, and turned to what frame, for the toolbar's `tool`: during a handle drag (`drag`
 * with an axis), the dragged axis's alone, carried along by the session's matrix, in its lock's frame; none during a
 * tweak or a keyed G, R or S. Otherwise in `frame` (the header's orientation, orientation.ts; Global when left out),
 * in edit mode at the picked points' median (EditSelection.pivot), none with nothing picked; in object mode where
 * `object` says. None with the Select or measure tool, or while `off` (no WebGL, Set scale... or the loft's clicks).
 */
export function handlePlace(o: {
  tool: HandleTool | 'measure' | 'annotate' | 'eraser';
  /** The handles are hidden for this tab (ViewPane.setHandlesOff): none, even in a drag. */
  handlesOff?: boolean;
  off: boolean;
  session: { matrix(): api.Mat4; readonly lock?: Lock } | null;
  drag: { axis: HandleHit | null; pivot: api.Vec3 } | null;
  edit: { pivot(): api.Vec3 | null } | null;
  object: () => { pivot: api.Vec3; only: null } | null;
  frame?: () => Frame;
}): { pivot: api.Vec3; only: HandleHit | null; frame: Frame } | null {
  if (o.tool === 'select' || o.tool === 'measure' || o.tool === 'annotate' || o.tool === 'eraser' || o.off || o.handlesOff) return null;
  if (o.session) {
    const l = o.session.lock;
    const frame = (l && l.kind !== 'free' && l.frame) || GLOBAL_FRAME;
    return o.drag && o.drag.axis !== null ? { pivot: api.applyPoint(o.session.matrix(), o.drag.pivot), only: o.drag.axis, frame } : null;
  }
  const at = o.edit ? o.edit.pivot() : o.object()?.pivot;
  return at ? { pivot: at, only: null, frame: o.frame?.() ?? GLOBAL_FRAME } : null;
}

/**
 * Edit mode's side of a press (EditMode): the element under a point of the view, a pick of one element (a Select-tool
 * tweak on one not picked, as a click), a click, and a box's pick.
 */
export interface ElementPress {
  elementTarget(px: Px): ElementTarget | null;
  pickElement(element: number): void;
  clickAt(px: Px, shift: boolean): void;
  boxPick(rect: [number, number, number, number], how: 'replace' | 'add' | 'remove'): void;
}

/** What a hull tool waits for from the view: see ToolPointer.wait. */
export type ToolWait = {
  /** A line drawn from `a` to `b`, with the keys held as it was let go. */
  line?: (a: Px, b: Px, mods: { ctrl: boolean; shift: boolean }) => void;
  /** Where the line being drawn ends as the tool will take it (straight, where it nearly is), so that it is drawn so; left out, at the pointer. */
  lineEnd?: (a: Px, b: Px, mods: { ctrl: boolean; shift: boolean }) => Px;
  /** A click; `ctrl` says whether Ctrl was held at it. */
  click?: (px: Px, mods: { ctrl: boolean; shift: boolean }) => boolean;
  /** A Shift+click: true when the tool took it. */
  shiftClick?: (px: Px, mods: { ctrl: boolean; shift: boolean }) => boolean;
  /** The second click of a double click, in place of `click`: true when the tool took it. The first came as a click of its own. */
  double?: (px: Px, mods: { ctrl: boolean; shift: boolean }) => boolean;
  /** A layer of keys of the tool's own, over the mode's and the window's (keyContexts). */
  layer?: KeyContext;
  /** The menu's click (the right one), before any menu: false leaves it to the menus, anything else keeps them shut. */
  menu?: (px: Px) => boolean | void;
  /** The pointer at rest over the view, no button held. */
  hover?: (px: Px, mods: { ctrl: boolean; shift: boolean }) => void;
  /** Another wait took this one's place, or ended it: whoever waits takes away what it drew. It must not call `wait` here. */
  off?: () => void;
  /** The pointer left the view: nothing is under it. */
  left?: () => void;
  /** What the thing under `px` is called while the tool waits, for the label at the pointer; null: the part's own name, and '': no label. */
  name?: (px: Px) => string | null;
  /** A selection box let go over parts `ids`: the ones the view is to pick, or null when whoever waits picked what it takes itself. */
  box?: (ids: readonly number[], rect: readonly [number, number, number, number], how: 'replace' | 'add' | 'remove') => readonly number[] | null;
  /** The wheel turned (dy in pixels, ToolPointer.wheeled): true when the tool took it, so the view doesn't zoom. */
  wheel?: (px: Px, dy: number) => boolean;
  /**
   * A left drag sets a value: `move` from the press `a` to `b` as it goes, `end` kept at the release or put back;
   * `from`, where the dashed guide to the pointer starts (the pick's middle), null for none; `takes`, whether a press at
   * `px` starts the drag (false lets the press do what it does without the tool); `first`, whether it does so even over
   * one of the view's own handles, which else come first.
   */
  drag?: { takes?(px: Px, mods: { ctrl: boolean; shift: boolean }): boolean; first?(px: Px): boolean; move(a: Px, b: Px, mods: { ctrl: boolean; shift: boolean }): void; end(keep: boolean): void; from?(): Px | null };
};

/** Neither Ctrl nor Shift. */
const NO_MODS = { ctrl: false, shift: false } as const;

/**
 * What an open hull tool waits for from the view's left press: a line drawn across it (`line`, given the press and the
 * release), a click (`click`, true when the tool took it; a click it leaves selects as ever), a drag that sets a value
 * (`drag`), and from the pointer at rest and the wheel (`hover`, `wheel`). The tool panel sets it and clears it; the
 * view's press and pointer read it.
 */
export class ToolPointer {
  private want: ToolWait | null = null;
  private readonly told = new Set<() => void>();

  private standing: ToolWait | null = null;
  private readonly begun = new Set<() => void>();

  /** `fn` runs as a tool begins to wait for presses, where none did. */
  onBegin(fn: () => void): void {
    this.begun.add(fn);
  }

  /**
   * What a tab waits for while no tool does: the Interior tab's pointer. A tool's wait takes its place whole, and ends by
   * giving it back, so the tab's clicks and drags outlast a hull tool used on it.
   */
  stand(w: ToolWait | null): void {
    this.standing = w;
    for (const fn of this.told) fn();
  }

  private get now(): ToolWait | null {
    return this.want ?? this.standing;
  }

  /** What the tool waits for now, or null for nothing. */
  wait(w: ToolWait | null): void {
    const was = this.want;
    this.want = w;
    if (was !== w) was?.off?.();
    if (!was && w && (w.click ?? w.shiftClick ?? w.line ?? w.drag)) for (const fn of this.begun) fn();
    for (const fn of this.told) fn();
  }

  /** The tool's own name for what is under `px`, or null. */
  nameAt(px: Px): string | null {
    return this.now?.name?.(px) ?? null;
  }

  /** Whether a drag draws a line now. */
  get waitsForLine(): boolean {
    return this.now?.line !== undefined;
  }

  /** Whether a drag sets the tool's value now. */
  get waitsForDrag(): boolean {
    return this.now?.drag !== undefined;
  }

  /** Whether a press at `px` starts the tool's value drag (the tool may say why not in the status bar). */
  takesDrag(px: Px, mods: { ctrl: boolean; shift: boolean } = { ctrl: false, shift: false }): boolean {
    const d = this.now?.drag;
    return d !== undefined && (d.takes?.(px, mods) ?? true);
  }

  /** Whether something of the tool's lies over the view's own handles at `px`. */
  coversHandles(px: Px): boolean {
    return this.now?.drag?.first?.(px) ?? false;
  }

  /** A line drawn from `a` to `b`: the tool's. */
  drawn(a: Px, b: Px, mods: { ctrl: boolean; shift: boolean } = NO_MODS): void {
    this.now?.line?.(a, b, mods);
  }

  /** Where the line from `a` to the pointer at `b` is drawn to. */
  lineTo(a: Px, b: Px, mods: { ctrl: boolean; shift: boolean } = NO_MODS): Px {
    return this.now?.lineEnd?.(a, b, mods) ?? b;
  }

  /** A click at `px`: true when the tool took it. */
  clicked(px: Px, mods: { ctrl: boolean; shift: boolean } = NO_MODS): boolean {
    return this.now?.click?.(px, mods) ?? false;
  }

  /** A Shift+click at `px`: true when the tool took it. */
  shiftClicked(px: Px, mods: { ctrl: boolean; shift: boolean } = { ctrl: false, shift: true }): boolean {
    return this.now?.shiftClick?.(px, mods) ?? false;
  }

  /** The second click of a double click at `px`: true when the tool took it. */
  doubled(px: Px, mods: { ctrl: boolean; shift: boolean } = NO_MODS): boolean {
    return this.now?.double?.(px, mods) ?? false;
  }

  /** The tool's own layer of keys; null for none. */
  get layer(): KeyContext | null {
    return this.now?.layer ?? null;
  }

  /** A selection box let go over parts `ids`: what the view picks, null for nothing more. */
  boxed(ids: readonly number[], rect: readonly [number, number, number, number], how: 'replace' | 'add' | 'remove'): readonly number[] | null {
    return this.now?.box ? this.now.box(ids, rect, how) : ids;
  }

  /** Whether a right click opens a menu of the tool's own. */
  get hasMenu(): boolean {
    return this.now?.menu !== undefined;
  }

  /** The menu's click at `px`: true when the tool took it. */
  menued(px: Px): boolean {
    // Asked first: a tool that closes itself on this click (the knife) has no menu left to ask about after it.
    const had = this.hasMenu;
    const took = this.now?.menu?.(px);
    return had && took !== false;
  }

  /** The pointer at rest at `px`. */
  hovered(px: Px, mods: { ctrl: boolean; shift: boolean } = NO_MODS): void {
    this.now?.hover?.(px, mods);
  }
  /** The pointer left the view. */
  left(): void {
    this.now?.left?.();
  }

  /**
   * The wheel turned at `px`, `dy` in the event's deltaMode `mode`: true when the tool took it. The tool gets pixels,
   * lines and pages counted as a notch's 100 px (3 lines a notch, a page a notch).
   */
  wheeled(px: Px, dy: number, mode = 0): boolean {
    return this.now?.wheel?.(px, dy * (mode === 1 ? 100 / 3 : mode === 2 ? 100 : 1)) ?? false;
  }

  /** The value drag from `a` is at `b`. */
  dragged(a: Px, b: Px, mods: { ctrl: boolean; shift: boolean }): void {
    this.now?.drag?.move(a, b, mods);
  }

  /** Where the value drag's guide starts; null for none. */
  dragFrom(): Px | null {
    return this.now?.drag?.from?.() ?? null;
  }

  /** The value drag ended: kept, or put back. */
  dragEnded(keep: boolean): void {
    this.now?.drag?.end(keep);
  }

  /** `fn` runs each time what the tool waits for changes; the returned function stops it. */
  onChange(fn: () => void): () => void {
    this.told.add(fn);
    return () => this.told.delete(fn);
  }
}

/** The line drawn while a tool's line drag runs: a page element over the view, from the press to the pointer. */
class DrawnLine {
  private el: HTMLElement | null = null;

  constructor(private readonly parent: HTMLElement) {}

  get shown(): boolean {
    return this.el !== null;
  }

  draw(a: Px, b: Px): void {
    if (!this.el) {
      this.el = document.createElement('div');
      this.el.className = 'draw-line';
      this.parent.append(this.el);
    }
    const st = this.el.style;
    st.left = `${a[0]}px`;
    st.top = `${a[1]}px`;
    st.width = `${Math.hypot(b[0] - a[0], b[1] - a[1])}px`;
    st.transform = `rotate(${Math.atan2(b[1] - a[1], b[0] - a[0])}rad)`;
  }

  remove(): void {
    this.el?.remove();
    this.el = null;
  }
}

/** Alt+B's wait for a drag: `done` takes the rectangle drawn; `off` is told when the wait ends without one. */
export interface ClipWait {
  done(rect: [number, number, number, number]): void;
  off(): void;
}

/**
 * A press held: where, with which button, tool and keys, what it chose, B's box if one was waiting, and whether it
 * began in edit mode (a press outlived by its mode is dropped).
 */
interface Held {
  px: Px;
  button: number;
  /** The tool at the press; a middle press after B has none, as it only draws a box. */
  tool?: HandleTool;
  action: PressAction;
  target: PressTarget;
  shift: boolean;
  ctrl: boolean;
  armed: BoxArmed | null;
  /** Alt+B's wait was on at the press: the box drawn is the clipping box's region, given to this, and picks nothing. */
  clip: ClipWait | null;
  edit: boolean;
}

/**
 * The view's left press (and a middle one after B), from the press to the release, in object and edit mode: B or
 * Shift+B arm the next drag's box; a press that moves past 3 px draws the box or starts a tweak; a release in place is
 * a click. This finds the target, picks (a click, a box, what a Select-tool tweak presses on) and keeps the one box;
 * edit mode's picks go to its ElementPress, and the view only starts the session.
 */
export class ViewPress {
  private held: Held | null = null;
  private armedNow: BoxArmed | null = null;
  /** Alt+B waits: the next drag's rectangle goes here (arm's `clip`), not to the selection. */
  private clipNow: ClipWait | null = null;
  private readonly box: BoxDrag;
  private readonly line: DrawnLine;
  /** A tool's value drag is running (past 3 px): its release keeps it, Esc puts it back. */
  private valuing = false;
  /** The keys held as a tool's line was last drawn: its release goes by them. */
  private lineMods: { ctrl: boolean; shift: boolean } = NO_MODS;
  // The last click's spot and the parts under it, so a click again in place takes the one behind.
  private mem: ClickMemory | null = null;
  /** The last click that took a thing: where and when, for a double click, which goes inside it. */
  private last: { px: Px; at: number; thing: Thing } | null = null;

  /** The last click a tool took, for its double click. */
  private toolClick: { px: Px; at: number } | null = null;

  constructor(
    private readonly o: {
      /** The view's element: the box is drawn in it, and it shows the box cursor while B waits. */
      element: HTMLElement;
      scene: ShipScene;
      planes: ReferencePlanes;
      selection: Selection;
      references: ReferenceSelection;
      /** The open design's companion, for which pictures are locked. */
      companion(): api.Companion;
      /** The ray through a point of the view. */
      ray(px: Px): THREE.Ray;
      /** The parts a box over `rect` takes: in solid shading those with a pixel in sight there (the id render), in X-Ray and wireframe every part with a triangle there (box-through.ts's partsInView). */
      partsIn(rect: [number, number, number, number]): number[];
      /** `ids` with the parts out of sight that go along when they are all taken (ShownParts.withAlong); none when left out. */
      withAlong?(ids: readonly number[]): number[];
      /** The parts a click or a tweak passes through (locked ones, drawn but not picked); none when left out. */
      skip?(): ReadonlySet<number>;
      /** What a click on a part takes: the thing it is of, or the user's group. Left out, the part. */
      things?: Things;
      /** Whether a move, turn or resize is running: a click then does nothing. */
      transforming(): boolean;
      /** Edit mode's picks while it is on, else null. */
      elements(): ElementPress | null;
      /**
       * A tweak went past 3 px: the view starts `mode` on the selection (in edit mode the pick) from `press`, the
       * pointer now at `px`. Select and Move move in the screen plane, Rotate turns about the view axis, Scale resizes
       * evenly. `far`: in edit mode, pressed on the half live symmetry replaces.
       */
      tweak(mode: TransformMode, press: Px, px: Px, mods: { ctrl: boolean; shift: boolean }, far: boolean): void;
      /**
       * A press on a hull tool's plane gizmo (PlaneGizmo.press) or on the arrow out of picked faces (PullArrow.press): true when it was taken and the drag runs by itself.
       * It wins over everything under it, as a handle does; only B's waiting box comes first.
       */
      gizmo?(px: Px): boolean;
      /**
       * Whether the plane gizmo would take a press at `px`. A Shift press that it would take waits for its release
       * (a Shift+click on what is under the pointer, ignoring the gizmo) or for 3 px of travel (the gizmo's fine drag).
       */
      gizmoTakes?(px: Px): boolean;
      /** What an open hull tool waits for: its line drag wins over a tweak or a box, and its clicks come first. */
      pointer?: ToolPointer;
    },
  ) {
    this.box = new BoxDrag(o.element);
    this.line = new DrawnLine(o.element);
  }

  /** B ('add') or Shift+B ('remove') waits for the next left or middle drag. */
  get armed(): BoxArmed | null {
    return this.armedNow;
  }

  /**
   * With `clip` (Alt+B), the next drag draws the clipping box's region and hands it to `clip.done`, selecting nothing.
   * An Alt+B wait replaced by another wait is called off (`off`).
   */
  arm(how: BoxArmed, clip?: ClipWait): void {
    const was = this.clipNow;
    this.armedNow = how;
    this.clipNow = clip ?? null;
    if (was && was !== this.clipNow) was.off();
    this.o.element.classList.toggle('box-armed', true);
  }

  /** Whether Esc has something here to cancel: a press held (it may still become a click), a box, or B's wait. */
  get busy(): boolean {
    return this.held !== null || this.box.shown || this.line.shown || this.valuing || this.armedNow !== null;
  }

  /** A new design: a click in place no longer means the part behind. */
  forget(): void {
    this.mem = this.last = null;
  }

  /**
   * A press of the select button (`button`, the keymap's select.click: the left one by default) with `tool`: what it
   * chooses (pressAction) on what is under it. A press on the plane gizmo is the gizmo's (null, nothing held); one on a
   * handle is the view's to drag at once and gives the handle back; any other is held and gives null.
   */
  left(p: { px: Px; button?: number; tool: HandleTool; handle: HandleHit | null; shift: boolean; ctrl: boolean; still?: boolean }): HandleHit | null {
    const o = this.o;
    const button = p.button ?? 0;
    // A Shift press on the gizmo is decided at the release, as a Shift click is: in place it selects, past 3 px it drags.
    if (this.armedNow === null && p.shift && o.gizmoTakes?.(p.px)) {
      this.down({ px: p.px, button, tool: p.tool, action: 'gizmo', target: null, shift: true, ctrl: p.ctrl });
      return null;
    }
    if (this.armedNow === null && o.gizmo?.(p.px)) return null;
    // A tool waiting for a line: the drag draws it, whatever is under the press but a handle (a press in place clicks).
    if (this.armedNow === null && p.handle === null && o.pointer?.waitsForLine) {
      this.down({ px: p.px, button, tool: p.tool, action: 'line', target: null, shift: p.shift, ctrl: p.ctrl });
      return null;
    }
    // A tool whose drag sets its value: the drag is the tool's, as the line's (a press in place still clicks).
    if (this.armedNow === null && p.handle === null && o.pointer?.takesDrag(p.px, { ctrl: p.ctrl, shift: p.shift })) {
      this.down({ px: p.px, button, tool: p.tool, action: 'value', target: null, shift: p.shift, ctrl: p.ctrl });
      return null;
    }
    const ed = o.elements();
    const target = ed
      ? pressTarget({ handle: p.handle, element: p.handle === null ? ed.elementTarget(p.px) : null })
      : targetInView({ handle: p.handle, ray: () => o.ray(p.px), scene: o.scene, planes: o.planes, companion: o.companion(), selection: o.selection, pickedPlane: o.references.id, ...(o.skip ? { skip: o.skip() } : {}), ...(o.things ? { things: o.things } : {}) });
    const action = pressAction({ tool: p.tool, target, shift: p.shift, ctrl: p.ctrl, boxArmed: this.armedNow !== null, still: p.still === true });
    if (action === 'handle' && target && 'handle' in target) return target.handle;
    this.down({ px: p.px, button, tool: p.tool, action, target, shift: p.shift, ctrl: p.ctrl });
    return null;
  }

  /** A middle press: after B or Shift+B it draws the box (it takes away) and gives true; otherwise it is the view's. */
  middle(px: Px, shift: boolean, ctrl: boolean): boolean {
    if (this.armedNow === null) return false;
    this.down({ px, button: 1, action: 'box', target: null, shift, ctrl });
    return true;
  }

  /** A press: what it chose, with the keys held. B's waiting box goes with it. */
  private down(p: Omit<Held, 'armed' | 'clip' | 'edit'>): void {
    this.box.remove();
    this.line.remove();
    this.endValue(false);
    this.held = { ...p, armed: this.armedNow, clip: this.clipNow, edit: this.o.elements() !== null };
    this.disarm();
  }

  /** The pointer moved with the button held. True when the press took it. */
  move(px: Px, mods: { ctrl: boolean; shift: boolean }): boolean {
    const p = this.held;
    if (!p) return false;
    if (p.edit !== (this.o.elements() !== null)) {
      this.cancel(); // edit mode opened or closed under the press
      return true;
    }
    if (!this.box.shown && !this.line.shown && !this.valuing && isClick(p.px, px)) return true;
    if (p.action === 'value') {
      this.valuing = true;
      this.o.pointer?.dragged(p.px, px, mods);
      // The guide from the pick's middle to the pointer, as Blender's Inset and Bevel draw it.
      const from = this.o.pointer?.dragFrom();
      if (from) this.line.draw(from, px);
      return true;
    }
    if (p.action === 'line') {
      this.lineMods = mods;
      this.line.draw(p.px, this.o.pointer?.lineTo(p.px, px, mods) ?? px);
      return true;
    }
    if (p.action === 'gizmo') {
      this.held = null;
      this.o.gizmo?.(p.px); // the gizmo takes the pointer from here, its drag measured from the press
      return true;
    }
    if ((p.action === 'tweak' || p.action === 'pickThenTweak') && p.tool) {
      this.held = null;
      if (p.action === 'pickThenTweak') this.pick(p.target);
      const far = p.target !== null && 'element' in p.target && p.target.far;
      this.o.tweak(p.tool === 'select' ? 'move' : p.tool, p.px, px, mods, far);
      return true;
    }
    this.box.draw(p.px, px, p.clip ? 'clip' : 'select');
    return true;
  }

  /** The button let go. True when the press was this one's. */
  up(px: Px, button: number, shift: boolean): boolean {
    const p = this.held;
    if (!p || button !== p.button) return false;
    this.held = null;
    const boxed = this.box.shown;
    const lined = this.line.shown;
    const valued = this.valuing;
    this.box.remove();
    this.line.remove();
    this.valuing = false;
    if (p.edit !== (this.o.elements() !== null)) {
      if (valued) this.o.pointer?.dragEnded(false);
      p.clip?.off();
      return true;
    }
    if (valued) this.o.pointer?.dragEnded(true);
    else if (p.clip) {
      // Alt+B's region; let go in place, it is called off.
      if (boxed) p.clip.done([p.px[0], p.px[1], px[0], px[1]]);
      else p.clip.off();
    } else if (lined) this.o.pointer?.drawn(p.px, px, this.lineMods);
    // A press with no tool is a middle press after B (middle), which draws a box and never clicks.
    else if (boxed) this.boxed([p.px[0], p.px[1], px[0], px[1]], boxHow({ armed: p.armed, middle: p.tool === undefined, shift: p.shift, ctrl: p.ctrl }));
    else if (p.tool !== undefined && isClick(p.px, px)) this.click(px, shift || p.action === 'gizmo', p.ctrl);
    return true;
  }

  /** Drops the press, the box and B's wait, selecting nothing. True when there was something to drop. */
  cancel(): boolean {
    const had = this.busy;
    const clip = this.held?.clip ?? this.clipNow;
    this.clipNow = null;
    this.held = null;
    clip?.off();
    this.box.remove();
    this.line.remove();
    this.endValue(false);
    this.disarm();
    return had;
  }

  /** A value drag running ends: kept, or put back. */
  private endValue(keep: boolean): void {
    if (!this.valuing) return;
    this.valuing = false;
    this.o.pointer?.dragEnded(keep);
  }

  private disarm(): void {
    this.armedNow = null;
    this.clipNow = null;
    this.o.element.classList.toggle('box-armed', false);
  }

  /** A Select-tool tweak on a part, picture or element not selected: it is selected first. */
  private pick(t: PressTarget): void {
    if (t && 'element' in t) this.o.elements()?.pickElement(t.element);
    else if (t && 'part' in t) {
      this.mem = this.last = null;
      if (t.take) this.o.selection.set(t.take);
      else this.o.selection.click(t.part);
      this.o.things?.clicked(t.part);
    } else if (t && 'plane' in t) this.o.references.set(t.plane);
  }

  /** A box let go: the parts inside it (in sight, or through faces in X-Ray and wireframe), as `how` says; replacing also drops a picked picture. */
  private boxed(rect: [number, number, number, number], how: 'replace' | 'add' | 'remove'): void {
    const ed = this.o.elements();
    if (ed) return ed.boxPick(rect, how);
    this.mem = null;
    if (how === 'replace') this.o.references.set(null);
    const under = this.o.partsIn(rect);
    const found = this.o.pointer ? this.o.pointer.boxed(under, rect, how) : under;
    if (found === null) return;
    const ids = this.o.things?.all(found) ?? found;
    if (how === 'remove' || !ids.length) return this.o.selection.setMany(ids, how);
    const [these, had] = [new Set(ids), how === 'add' ? this.o.selection.ids : []];
    const next = [...had.filter((id) => !these.has(id)), ...ids];
    this.o.selection.set(this.o.withAlong?.(next) ?? next);
  }

  /** A click: picks the part under `px` (again in place: the one behind), or a picture; Shift toggles. */
  private click(px: Px, shift: boolean, ctrl: boolean): void {
    if (this.o.transforming()) return;
    const mods = { ctrl, shift };
    const before = this.toolClick;
    this.toolClick = null;
    if (before && performance.now() - before.at <= DOUBLE_MS && isClick(before.px, px) && this.o.pointer?.doubled(px, mods)) return;
    if (shift ? this.o.pointer?.shiftClicked(px, mods) : this.o.pointer?.clicked(px, mods)) {
      this.toolClick = { px, at: performance.now() };
      return;
    }
    const ed = this.o.elements();
    if (ed) return ed.clickAt(px, shift);
    const ray = this.o.ray(px);
    const ids = hitsAt(this.o.scene, ray, this.o.skip?.());
    const things = this.o.things;
    const last = this.last;
    this.last = null;
    if (shift) {
      this.mem = null;
      if (ids.length) this.o.selection.toggle(things?.at(ids[0]!, ids.slice(1)).ids ?? [ids[0]!]);
      return;
    }
    // A double click: inside what the first click took, at the first part of it under the pointer.
    if (things && last && performance.now() - last.at <= DOUBLE_MS && isClick(last.px, px)) {
      const main = last.thing.ids;
      const at = ids.find((id, i) => main.includes(id) || main.includes(things.mainOf(id, ids.slice(i + 1))));
      const into = at === undefined ? null : things.into(last.thing, at);
      if (into) {
        this.mem = null;
        return this.o.selection.set(into.ids, into.alone);
      }
    }
    // With no part under the pointer, a shown picture that isn't locked is picked, as an image empty in Blender.
    if (ids.length === 0) {
      this.mem = null;
      things?.clicked(null);
      const hit = this.o.planes.hit(ray, (p) => p.shown && !p.locked);
      this.o.references.set(hit?.id ?? null);
      if (hit) return;
    }
    if (!things) {
      const r = choosePick(ids, px, this.mem);
      this.mem = r.mem;
      return this.o.selection.click(r.id);
    }
    // One thing after another, each by its own number: the part of it that is active.
    const under = things.under(ids);
    const r = choosePick(under.map((t) => t.ids.at(-1)!), px, this.mem);
    this.mem = r.mem;
    const thing = r.mem ? under[r.mem.index]! : null;
    if (!thing) return this.o.selection.click(null);
    this.last = { px, at: performance.now(), thing };
    this.o.selection.set(thing.ids);
    things.clicked(r.id);
  }
}
