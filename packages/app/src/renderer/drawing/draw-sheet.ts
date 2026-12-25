// SPDX-License-Identifier: MIT
// A canvas one draws on: its size and pixel ratio, what of the drawing is in sight, the wheel and the buttons that slide it, and a press
// that becomes a click or a drag. A form's sections stand on one of these; what is drawn and
// what a press does is theirs, by the hooks. It knows no ship and no edit.
//
// The hand: a press waits. Let go in place it is a click; moved on, it is a drag, if there is one from there. The wheel zooms at the pointer,
// the buttons that turn or slide the 3D view slide the drawing. Esc, undo, another button or a lost pointer calls a drag off.
import './drawing.css';
import type * as api from '@drydock-soh/core/api';
import { actionFor, ctrlHeld, type Binding } from '../../shared/keys';
import { selectButton } from '../mouse-map';
import { panRoles } from '../surface/uv-pan';
import { el } from '../systems/dom';
import { lostCaptureDrops } from '../view/navigation';
import { placeAt, type Px, type Sight } from './sheet';

/** A press moved further than this is a drag. */
const SLOP_PX = 4;
const ZOOM = 1.18;
/** How much larger than with all of it in sight a drawing gets. */
const MOST_ZOOM = 12;

/** A rectangle of a drawing, in feet. */
export interface Box2 {
  readonly x0: number;
  readonly y0: number;
  readonly x1: number;
  readonly y1: number;
}

/** The keys held with the pointer. */
export interface Mods {
  readonly ctrl: boolean;
  readonly alt: boolean;
  readonly shift: boolean;
}

/** Where the pointer is: on the canvas, and in the drawing. */
export interface SheetPlace {
  readonly px: Px;
  readonly at: api.Vec2;
}

/** A drag from its start on. The sheet drives it, and ends it by one of `release` and `cancel`. */
export interface SheetDrag {
  /** The pointer is at `at`; again in place when Ctrl, Alt or Shift goes down or up. */
  to(at: api.Vec2, m: Mods): void;
  /** Lets go there. */
  release(): void | Promise<unknown>;
  /** Esc, undo or a lost pointer: everything is as it was. */
  cancel(): void;
}

/** What a press is, worked out as the button goes down: by the time it has moved on, something else may lie there. */
export interface SheetPress {
  /** What a drag from here is, asked once it has moved on; null: a press here is a click wherever it is let go. */
  readonly begin: (() => SheetDrag | null) | null;
  readonly click: () => void;
  /** It takes Alt for itself, also where Alt makes the left button the middle one. */
  readonly alt?: boolean;
}

/** What is in sight of one drawing. A sheet that shows two by turns keeps one of these for each (`SheetHooks.view`). Made by `sheetView`. */
export interface SheetView {
  /** What has to be in sight when all of it is. Asked at every frame while `fit` is on and nothing is dragged. */
  readonly bounds: () => Box2;
  /** What is left free round it: in the drawing's own measure, and on the screen. */
  readonly roundFt: api.Vec2;
  readonly roundPx: Px;
  /** All of it is in sight, and stays so as the sheet gets another size. */
  fit: boolean;
  scale: number;
  middle: api.Vec2;
}
export const sheetView = (bounds: () => Box2, roundFt: api.Vec2, roundPx: Px): SheetView => ({ bounds, roundFt, roundPx, fit: true, scale: 1, middle: [0, 0] });

export interface SheetHooks {
  /** What the canvas is, for a screen reader. */
  readonly label: string;
  /** The drawing that shows now. */
  view(): SheetView;
  /** Whether the sheet is on the page: nothing is drawn while it isn't. Left out: always. */
  shown?(): boolean;
  draw(c: CanvasRenderingContext2D, s: Sight): void;
  /** After every frame, also on a page whose canvas can't be drawn on: for what stands over the drawing. */
  drawn?(): void;
  /** What a press of the select button there is; null: nothing. */
  press(p: SheetPlace, m: Mods): SheetPress | null;
  double?(p: SheetPlace, m: Mods): void;
  /**
   * The pointer rests or moves over the drawing with no button down, asked again at every frame, as something else may lie under it now; null:
   * it left, or a drag began. Answers the pointer's shape there; nothing leaves it as it is.
   */
  point(p: SheetPlace | null): string | void;
  /** Which buttons and keys do what: the workspace's context has both. */
  readonly hand: { keymap(): readonly Binding[]; emulate(): boolean };
}

/** A press, from the button down on. */
interface Held {
  readonly from: Px;
  readonly button: number;
  readonly pointer: number;
  readonly begin: SheetPress['begin'];
  readonly click: () => void;
  /** It slides the drawing. */
  readonly pans: boolean;
  last: Px;
  drag: SheetDrag | null;
  /** It moved on. */
  begun: boolean;
}

export class DrawSheet {
  readonly canvas = el('canvas');
  private size: Px = [0, 0];
  private held: Held | null = null;
  /** Where the pointer rests over the drawing; null: elsewhere. */
  private over: Px | null = null;
  private due = false;
  private gone = false;
  private watch: ResizeObserver | null = null;

  /** The canvas goes into `area` and gets its size. What stands over the drawing is appended to `area` after this. */
  constructor(private readonly area: HTMLElement, private readonly h: SheetHooks) {
    this.canvas.setAttribute('role', 'img');
    this.canvas.setAttribute('aria-label', h.label);
    area.append(this.canvas);
    this.listen();
    if (typeof ResizeObserver !== 'undefined') {
      this.watch = new ResizeObserver(() => this.resized());
      this.watch.observe(area);
    }
  }

  // ------------------------------------------------------------------ what is in sight

  /** Of the drawing that shows. */
  get sight(): Sight {
    return this.sightOf(this.h.view());
  }
  sightOf(v: SheetView): Sight {
    // Kept fitted while a drag runs, too: but not made anew, or the drawing would slide under the pointer as what is dragged grows.
    if (v.fit && !this.busy) Object.assign(v, this.fitted(v));
    return { size: this.size, scale: v.scale, middle: v.middle };
  }
  /** All of the drawing that shows in sight again. */
  fit(): void {
    this.h.view().fit = true;
    this.draw();
  }
  private fitted(v: SheetView): Pick<SheetView, 'scale' | 'middle'> {
    const b = v.bounds();
    const along = (i: 0 | 1, long: number): number => Math.max(1, this.size[i] - v.roundPx[i]) / (long + v.roundFt[i]);
    return { scale: Math.min(along(0, b.x1 - b.x0), along(1, b.y1 - b.y0)), middle: [(b.x0 + b.x1) / 2, (b.y0 + b.y1) / 2] };
  }

  /** The place it stands in has another size, or the sheet came back to the page. */
  resized(): void {
    const { width, height } = this.area.getBoundingClientRect();
    this.size = [width, height];
    this.draw();
  }

  // ------------------------------------------------------------------ drawing

  /** Draws at the next frame, however often it is asked for before that. */
  draw(): void {
    if (this.due || this.gone) return;
    this.due = true;
    const run = (): void => {
      this.due = false;
      if (!this.gone) this.now();
    };
    if (typeof requestAnimationFrame === 'function') requestAnimationFrame(run);
    else queueMicrotask(run);
  }
  private now(): void {
    if (this.h.shown?.() === false) return;
    if (!(this.size[0] > 0 && this.size[1] > 0)) {
      const { width, height } = this.area.getBoundingClientRect();
      this.size = [width, height];
      if (!(width > 0 && height > 0)) return;
    }
    // What lies under a resting pointer may be another now.
    if (this.over && !this.held) this.rest(this.over);
    const [w, h] = this.size;
    const c = this.canvas.getContext('2d');
    if (c) {
      const ratio = Math.min(2, window.devicePixelRatio || 1);
      const [pw, ph] = [Math.round(w * ratio), Math.round(h * ratio)];
      // A new size clears the canvas and costs more than clearing it.
      if (this.canvas.width !== pw || this.canvas.height !== ph) Object.assign(this.canvas, { width: pw, height: ph });
      c.setTransform(ratio, 0, 0, ratio, 0, 0);
      c.clearRect(0, 0, w, h);
      this.h.draw(c, this.sight);
    }
    this.h.drawn?.();
  }

  // ------------------------------------------------------------------ the hand

  /** Where the pointer is over the drawing; null: elsewhere. */
  get pointer(): Px | null {
    return this.over;
  }
  /** A button is down here, moved on or not. */
  get pressed(): boolean {
    return this.held !== null;
  }
  /** A drag runs here, which no command may cut into. */
  get busy(): boolean {
    return this.held?.drag != null;
  }

  /** A key while a button is down here: Esc and undo call it off, the rest is the drag's. True when taken. For the pane that has the keys. */
  key(e: KeyboardEvent): boolean {
    if (!this.held) return false;
    if (e.code === 'Escape' || this.undoes(e)) this.cancel();
    else if (this.busy) this.keyUp(e);
    else return false;
    // Alt let go by itself would open the window's menu.
    e.preventDefault();
    return true;
  }
  private undoes(e: KeyboardEvent): boolean {
    return actionFor({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey }, ['window'], this.h.hand.keymap()) === 'edit.undo';
  }
  /** Ctrl, Alt or Shift went down or up in a drag: it is worked out again in place. */
  keyUp(e: KeyboardEvent): void {
    if (this.held?.drag) this.drive(this.held, modsOf(e));
  }

  /** Ends a press with nothing done. */
  cancel(): void {
    const g = this.held;
    if (!g) return;
    this.held = null;
    if (this.canvas.hasPointerCapture?.(g.pointer)) this.canvas.releasePointerCapture(g.pointer);
    g.drag?.cancel();
    this.draw();
  }

  /** The sheet leaves the page under the pointer, which it is told nothing of. */
  left(): void {
    if (!this.over) return;
    this.over = null;
    this.h.point(null);
  }

  dispose(): void {
    this.cancel();
    this.gone = true;
    this.left();
    this.watch?.disconnect();
    this.canvas.remove();
  }

  private place(px: Px): SheetPlace {
    return { px, at: placeAt(this.sight, px) };
  }
  private rest(px: Px): void {
    const shape = this.h.point(this.place(px));
    if (typeof shape === 'string') this.canvas.style.cursor = shape;
  }

  private listen(): void {
    const { canvas } = this;
    const pxOf = (e: MouseEvent): Px => {
      const r = canvas.getBoundingClientRect();
      return [e.clientX - r.left, e.clientY - r.top];
    };
    canvas.addEventListener('pointerdown', (e) => this.down(e, pxOf(e)));
    canvas.addEventListener('pointermove', (e) => {
      const px = pxOf(e);
      this.over = px;
      const g = this.held;
      if (!g) return this.rest(px);
      g.last = px;
      if (!g.begun && Math.hypot(px[0] - g.from[0], px[1] - g.from[1]) > SLOP_PX) {
        g.begun = true;
        g.drag = g.begin?.() ?? null;
        // The pointer keeps its shape: it says what the drag does.
        if (g.drag && !g.pans) this.h.point(null);
      }
      if (g.pans && g.begun) canvas.style.cursor = 'grabbing';
      this.drive(g, modsOf(e));
    });
    canvas.addEventListener('pointerup', (e) => {
      const g = this.held;
      if (!g || e.button !== g.button) return;
      this.held = null;
      if (canvas.hasPointerCapture?.(e.pointerId)) canvas.releasePointerCapture(e.pointerId);
      if (g.drag) void g.drag.release();
      else if (!g.begun || g.begin === null) g.click();
      this.draw();
    });
    canvas.addEventListener('pointercancel', () => this.cancel());
    canvas.addEventListener('lostpointercapture', (e) => {
      if (this.held && lostCaptureDrops(e.buttons ?? 0)) this.cancel();
    });
    canvas.addEventListener('pointerleave', () => {
      this.over = null;
      if (!this.held) this.h.point(null);
    });
    canvas.addEventListener('dblclick', (e) => this.h.double?.(this.place(pxOf(e)), modsOf(e)));
    canvas.addEventListener('contextmenu', (e) => e.preventDefault());
    canvas.addEventListener('wheel', (e) => {
      e.preventDefault();
      if (e.deltaY !== 0) this.zoom(pxOf(e), e.deltaY < 0 ? ZOOM : 1 / ZOOM);
    }, { passive: false });
  }

  private zoom(px: Px, by: number): void {
    const v = this.h.view();
    const { at } = this.place(px);
    const least = this.fitted(v).scale;
    const scale = Math.min(least * MOST_ZOOM, v.scale * by);
    // Out as far as it goes is all of it again.
    if (scale <= least * 1.0001) v.fit = true;
    else Object.assign(v, { fit: false, scale, middle: [at[0] - (px[0] - this.size[0] / 2) / scale, at[1] + (px[1] - this.size[1] / 2) / scale] });
    this.draw();
  }

  private down(e: PointerEvent, px: Px): void {
    this.over = px;
    if (this.held) {
      // Another button calls off what the first one began, as in the view.
      if (e.button !== this.held.button) {
        e.preventDefault();
        this.cancel();
        return;
      }
      this.cancel();
    }
    const keymap = this.h.hand.keymap();
    const roles = panRoles({ button: e.button, shift: e.shiftKey, ctrl: ctrlHeld(e), alt: e.altKey }, { space: false, tool: false, keymap, emulate: this.h.hand.emulate() });
    const mine = e.button === (selectButton(keymap) ?? 0) ? this.h.press(this.place(px), modsOf(e)) : null;
    const press = { from: px, button: e.button, pointer: e.pointerId, last: px, drag: null, begun: false };
    if (roles.drag !== null && !(e.altKey && mine?.alt)) {
      e.preventDefault();
      this.held = { ...press, pans: true, begin: () => this.panDrag(px), click: () => undefined };
    } else if (mine) this.held = { ...press, pans: false, begin: mine.begin, click: mine.click };
    else return;
    this.canvas.setPointerCapture?.(e.pointerId);
  }

  private panDrag(from: Px): SheetDrag {
    const v = this.h.view();
    const { scale, middle } = this.sight;
    v.fit = false;
    return {
      to: () => {
        const to = this.held?.last ?? from;
        v.middle = [middle[0] - (to[0] - from[0]) / scale, middle[1] + (to[1] - from[1]) / scale];
        this.draw();
      },
      release: () => undefined,
      cancel: () => undefined,
    };
  }

  private drive(g: Held, m: Mods): void {
    g.drag?.to(placeAt(this.sight, g.last), m);
    if (g.drag) this.draw();
  }
}

const modsOf = (e: { readonly ctrlKey: boolean; readonly metaKey: boolean; readonly altKey: boolean; readonly shiftKey: boolean }): Mods => ({ ctrl: ctrlHeld(e), alt: e.altKey, shift: e.shiftKey });
