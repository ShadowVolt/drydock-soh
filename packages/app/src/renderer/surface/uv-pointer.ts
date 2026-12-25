// SPDX-License-Identifier: MIT
// The UV editor's pointer (moved out of uv-editor.ts, Surface C Task 14, with no change in what it does): the listeners on
// its canvas area for hover, a click, a box, a pan (the middle button, Space or the Pan button), the wheel's zoom, and
// the window's blur; and the press, the pan and the capture they hold between a pointer down and its up. It reads and
// writes the editor's state through a PointerHost, which the editor makes of its own fields.
import { ctrlHeld } from '../../shared/keys';
import { buttonBit, WaitingPress } from '../mouse-map';
import { lostCaptureDrops } from '../view/navigation';
import { panRoles } from './uv-pan';
import type { UvTransformRun } from './uv-transform';

type Px = readonly [number, number];

/** A press that may become a box, or a click. */
export interface UvPress {
  px: Px;
  shift: boolean;
  ctrl: boolean;
  boxed: boolean;
  armed: boolean;
}

/** What the pointer listeners read and write of the editor. */
export interface PointerHost {
  readonly element: HTMLElement;
  readonly box: HTMLElement;
  readonly canvas: { pan(dx: number, dy: number): void; zoomAt(px: Px, factor: number): void };
  readonly ctx: { keymap(): Parameters<typeof panRoles>[1]['keymap']; emulate(): boolean };
  /** The pointer is over the canvas; `inside`, over the editor, its header too. */
  over: boolean;
  inside: boolean;
  last: Px;
  run: UvTransformRun | null;
  press: UvPress | null;
  /** A press that pans, or may still be a click (the Pan button's), and the button that began it. */
  drag: WaitingPress<{ shiftKey: boolean; ctrlKey: boolean; metaKey: boolean }> | null;
  dragButton: number;
  boxArmed: boolean;
  readonly spaceNow: boolean;
  readonly panToolNow: boolean;
  pxOf(e: { clientX: number; clientY: number }): Px;
  cancelGesture(): void;
  lostFocus(): void;
  unhover(): void;
  hoverAt(px: Px): void;
  clickAt(px: Px, mods: { shift: boolean; ctrl: boolean }): void;
  boxPick(b: readonly [number, number, number, number], how: 'replace' | 'add' | 'remove'): void;
  pickIsland(px?: Px, add?: boolean, doubled?: boolean, remove?: boolean): void;
}

/** Puts the pointer's listeners on `area`; answers the functions that take them off. */
export function listenPointer(h: PointerHost, area: HTMLElement): (() => void)[] {
  const offs: (() => void)[] = [];
  const on = (type: string, fn: (e: PointerEvent & WheelEvent & MouseEvent) => void, opts?: AddEventListenerOptions): void => {
    area.addEventListener(type, fn as EventListener, opts);
    offs.push(() => area.removeEventListener(type, fn as EventListener));
  };
  on('pointerenter', () => (h.over = true));
  on('pointerleave', () => {
    h.over = false;
    h.unhover();
  });
  // The header counts too, for Esc: the Pan button is clicked there.
  const el = h.element as HTMLElement;
  const inside = (on: boolean) => () => void (h.inside = on);
  for (const [type, fn] of [['pointerenter', inside(true)], ['pointerleave', inside(false)]] as const) {
    el.addEventListener(type, fn);
    offs.push(() => el.removeEventListener(type, fn));
  }
  // A window that loses focus never sees the release of its key or button.
  if (typeof window !== 'undefined' && typeof window.addEventListener === 'function') {
    const blur = (): void => h.lostFocus();
    window.addEventListener('blur', blur);
    offs.push(() => window.removeEventListener('blur', blur));
  }
  const capture = (e: PointerEvent): void => void (area as Partial<HTMLElement>).setPointerCapture?.(e.pointerId);
  const release = (e: PointerEvent): void => {
    if ((area as Partial<HTMLElement>).hasPointerCapture?.(e.pointerId)) area.releasePointerCapture(e.pointerId);
  };
  on('pointerdown', (e) => {
    h.over = true;
    const px = h.pxOf(e);
    h.last = px;
    if (h.run) {
      if (e.button === 0) void h.run.confirm();
      else if (e.button === 2) h.run.cancel();
      return;
    }
    // Another button than the one holding a box or a pan calls it off, as it does in the 3D view; the same one again
    // (its release never came) starts over.
    if ((h.press || h.drag) && e.button !== (h.drag ? h.dragButton : 0)) {
      release(e);
      h.cancelGesture();
      return void e.preventDefault?.();
    }
    h.cancelGesture();
    // Which presses pan, as the view reads them: its orbit and pan bindings, the middle button, Space or the Pan button with the left.
    const roles = panRoles({ button: e.button, shift: e.shiftKey, ctrl: ctrlHeld(e), alt: e.altKey }, { space: h.spaceNow, tool: h.panToolNow, keymap: h.ctx.keymap(), emulate: h.ctx.emulate() });
    if (roles.drag) {
      e.preventDefault?.();
      h.drag = new WaitingPress(roles, e, [px[0], px[1]]);
      h.dragButton = e.button;
      capture(e);
      return;
    }
    if (e.button !== 0) return;
    h.press = { px, shift: e.shiftKey, ctrl: ctrlHeld(e), boxed: false, armed: h.boxArmed };
    h.boxArmed = false;
    h.element.classList.remove('box-armed');
    capture(e);
  });
  on('pointermove', (e) => {
    const px = h.pxOf(e);
    h.last = px;
    if (h.run) return h.run.pointer(px, { ctrl: ctrlHeld(e), shift: e.shiftKey });
    // The press's button is no longer held (let go outside the editor, with no release seen here): it is over.
    if ((h.press || h.drag) && typeof e.buttons === 'number' && (e.buttons & buttonBit(h.drag ? h.dragButton : 0)) === 0) h.cancelGesture();
    const d = h.drag;
    if (d) {
      const step = d.move(px);
      if (step === 'wait') return;
      if (step === 'press') return h.cancelGesture();
      h.element.classList.add('panning');
      h.canvas.pan(step[0], step[1]);
      return;
    }
    const p = h.press;
    if (p && (p.boxed || Math.max(Math.abs(px[0] - p.px[0]), Math.abs(px[1] - p.px[1])) > 3)) {
      p.boxed = true;
      Object.assign(h.box.style, { left: `${Math.min(p.px[0], px[0])}px`, top: `${Math.min(p.px[1], px[1])}px`, width: `${Math.abs(px[0] - p.px[0])}px`, height: `${Math.abs(px[1] - p.px[1])}px` });
      h.box.hidden = false;
      return;
    }
    h.hoverAt(px);
  });
  on('pointerup', (e) => {
    const px = h.pxOf(e);
    const d = h.drag;
    if (d && e.button === h.dragButton) {
      release(e);
      h.drag = null;
      h.element.classList.remove('panning');
      // Let go in place, the Pan button's press is the click it began as.
      if (d.up() === 'select') h.clickAt(d.at, { shift: d.e.shiftKey, ctrl: ctrlHeld(d.e) });
      return;
    }
    const p = h.press;
    if (!p || e.button !== 0) return;
    release(e);
    h.press = null;
    h.box.hidden = true;
    if (p.boxed) h.boxPick([p.px[0], p.px[1], px[0], px[1]], p.ctrl ? 'remove' : p.shift || p.armed ? 'add' : 'replace');
    else h.clickAt(px, { shift: p.shift, ctrl: p.ctrl });
  });
  // The system took the pointer, or the capture went while a button was still down: nothing is left held.
  on('pointercancel', () => h.cancelGesture());
  on('lostpointercapture', (e) => {
    if (lostCaptureDrops(e.buttons ?? 0)) h.cancelGesture();
  });
  on('dblclick', (e) => h.pickIsland(h.pxOf(e), e.shiftKey, true, ctrlHeld(e)));
  on('wheel', (e) => {
    e.preventDefault?.();
    h.canvas.zoomAt(h.pxOf(e), e.deltaY < 0 ? 1.2 : 1 / 1.2);
  }, { passive: false });
  on('contextmenu', (e) => e.preventDefault?.());
  return offs;
}
