// SPDX-License-Identifier: MIT
// A pie menu at the pointer: a floating menu laid out round it, one entry in each direction, the View pie's (`). The
// direction the pointer moves from the center lights an entry; a click chooses it, as does a click on an entry, Enter,
// or the entry's live shortcut from the keymap. Letting go of the key that opened it, once an entry
// is lit, chooses that one. Its key again, Esc, a right click, a click away from the pie or the window losing focus
// closes it; a middle press closes it and goes on to the view, so the drag orbits. While it is open every key goes to
// it, so a 1 in edit mode picks Front instead of points. Opening it closes any floating menu (openAlone).
//
// Prior art: Blender's pie menus (the View pie on the key left of 1): eight places round the pointer in the order
// W, E, S, N, NW, NE, SW, SE, a dead zone in the middle, the direction of the pointer choosing, and release-to-choose
// when the key is held.
import { actionFor, ctrlHeld, type ActionId, type Binding, type KeyContext } from '../../shared/keys';
import type { MenuChoice } from '../model/edit-menus';
import { menuPlace, openAlone } from './floating-menu';

/** The places round the center, in Blender's order (W, E, S, N, NW, NE, SW, SE), as unit steps on the page (y down). */
export const PIE_DIRECTIONS: readonly (readonly [number, number])[] = [
  [-1, 0], [1, 0], [0, 1], [0, -1],
  [-Math.SQRT1_2, -Math.SQRT1_2], [Math.SQRT1_2, -Math.SQRT1_2], [-Math.SQRT1_2, Math.SQRT1_2], [Math.SQRT1_2, Math.SQRT1_2],
];
/** Where a ninth entry stands: under the lower one. No way of the pointer lights it from the center, only being on it. */
const BELOW: readonly [number, number] = [0, 1.45];
/** How far the entries sit from the center (px). */
export const PIE_RADIUS = 100;
/** Within this distance of the center (px) the pointer lights no entry. */
export const PIE_DEAD_ZONE = 16;
/** How far past the radius a click still counts as on the pie (px): an entry's half width and a little. */
const PIE_REACH = 80;

/** The entry the pointer at [dx, dy] from the center points to, of `n` entries; -1 inside the dead zone. */
export function pieSlot(dx: number, dy: number, n: number): number {
  const len = Math.hypot(dx, dy);
  if (len < PIE_DEAD_ZONE || n <= 0) return -1;
  let best = -1;
  let most = -Infinity;
  for (let i = 0; i < Math.min(n, PIE_DIRECTIONS.length); i++) {
    const [x, y] = PIE_DIRECTIONS[i]!;
    const dot = (dx * x + dy * y) / len;
    if (dot > most) {
      most = dot;
      best = i;
    }
  }
  return best;
}

export interface PieKeyPress {
  readonly code: string;
  readonly ctrl: boolean;
  readonly shift: boolean;
  readonly alt: boolean;
}

/** Contexts checked for a pie slice's live shortcuts while the pie is open. */
const PIE_SHORTCUT_CONTEXTS: readonly KeyContext[] = ['edit', 'object', 'window'];

/**
 * What a key pressed while the pie is open does: close it, choose entry `i`, or nothing (every key is kept from the view).
 * Matches live `keymap` bindings for the pie's own choices first (so 1→Front, Ctrl+1→Back, 3→Right, Ctrl+3→Left,
 * 5→Ortho, 7→Top, Ctrl+7→Bottom, .→Frame Selected and Shift+`→Walk work in both modes and follow user remappings),
 * then closes on Esc or the pie's open chord, or chooses the lit entry on Enter.
 */
export function pieKey(
  press: PieKeyPress,
  o: {
    lit: number;
    choices: readonly string[];
    keymap: readonly Binding[];
    openAction?: ActionId;
    openKeys?: readonly string[];
  },
): { kind: 'close' } | { kind: 'choose'; i: number } | { kind: 'none' } {
  if (press.code === 'Escape') return { kind: 'close' };
  const choiceSet = new Set(o.choices);
  const pieBindings = o.keymap.filter((b) => choiceSet.has(b.action));
  const matched = actionFor(press, PIE_SHORTCUT_CONTEXTS, pieBindings);
  if (matched !== null) {
    const i = o.choices.indexOf(matched);
    if (i >= 0) return { kind: 'choose', i };
  }
  if (o.openAction !== undefined && o.keymap.some((b) => b.action === o.openAction)) {
    const openBindings = o.keymap.filter((b) => b.action === o.openAction);
    if (actionFor(press, PIE_SHORTCUT_CONTEXTS, openBindings) === o.openAction) return { kind: 'close' };
  } else if (!press.ctrl && !press.shift && !press.alt && o.openKeys?.includes(press.code)) {
    return { kind: 'close' };
  }
  if ((press.code === 'Enter' || press.code === 'NumpadEnter') && !press.ctrl && !press.shift && !press.alt && o.lit >= 0) {
    return { kind: 'choose', i: o.lit };
  }
  return { kind: 'none' };
}

/**
 * What a press of mouse `button` while the pie is open does, as Blender's pies: `entry`, the entry under the pointer; `choose`, the lit entry; `hold`, nothing yet (on the pie with none lit); `cancel`, close it and use the press up (a
 * right click anywhere, or a left one away from the pie, so no menu opens and the selection stays); `pass`, close it and
 * let the press go on to the view (the middle button and the side ones, so a drag orbits).
 */
export function piePress(button: number, o: { onEntry: boolean; onPie: boolean; lit: number }): 'entry' | 'choose' | 'hold' | 'cancel' | 'pass' {
  if (button === 2) return 'cancel';
  if (button !== 0) return 'pass';
  if (o.onEntry) return 'entry';
  if (!o.onPie) return 'cancel';
  return o.lit >= 0 ? 'choose' : 'hold';
}

/** Where the center goes for the pointer at `px` in a view `pane` [w, h]: there, moved in so the whole pie shows. */
export function pieCenter(px: readonly [number, number], pane: readonly [number, number]): [number, number] {
  const r = PIE_RADIUS + PIE_REACH;
  const [x, y] = menuPlace([px[0] - r, px[1] - r], [2 * r, 2 * r], pane);
  return [x + r, y + r];
}

export class PieMenu {
  private el: HTMLElement | null = null;
  private off: () => void = () => undefined;

  get open(): boolean {
    return this.el !== null;
  }

  /**
   * Shows up to eight `choices` round `px`, and a ninth under them, inside `parent`, `title` in the middle; `pick` gets the chosen entry.
   * `openKeys`: the key codes that open it, whose release chooses the lit entry.
   * `keymap`: the live keymap used to match slice shortcuts while open.
   * `openAction`: the action that opened the pie, whose live chord also closes it.
   */
  show<C extends MenuChoice>(
    parent: HTMLElement,
    px: readonly [number, number],
    title: string,
    choices: readonly C[],
    pick: (c: C) => void,
    openKeys: readonly string[] = [],
    keymap: readonly Binding[] = [],
    openAction?: ActionId,
  ): void {
    this.close();
    const shown = choices.slice(0, PIE_DIRECTIONS.length + 1);
    const [cx, cy] = pieCenter(px, [parent.clientWidth, parent.clientHeight]);
    const el = document.createElement('div');
    el.className = 'pie-menu';
    el.setAttribute('role', 'menu');
    el.style.left = `${Math.round(cx)}px`;
    el.style.top = `${Math.round(cy)}px`;
    const head = document.createElement('div');
    head.className = 'pie-title';
    head.textContent = title;
    el.append(head);
    const choose = (i: number): void => {
      const c = shown[i];
      if (!c?.enabled) return;
      this.close();
      pick(c);
    };
    const buttons = shown.map((c, i) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.setAttribute('role', 'menuitem');
      b.dataset.id = c.id;
      b.textContent = c.label;
      if (c.key?.shown) {
        const k = document.createElement('span');
        k.className = 'fm-key';
        k.textContent = c.key.shown;
        b.append(k);
      }
      b.disabled = !c.enabled;
      if (c.why) b.title = c.why;
      const [dx, dy] = PIE_DIRECTIONS[i] ?? BELOW;
      b.style.left = `${Math.round(dx * PIE_RADIUS)}px`;
      b.style.top = `${Math.round(dy * PIE_RADIUS)}px`;
      el.append(b);
      return b;
    });
    parent.append(el);
    this.el = el;
    const alone = openAlone(this.closeFn);
    let lit = -1;
    const light = (i: number): void => {
      buttons[lit]?.classList.remove('lit');
      lit = i;
      buttons[lit]?.classList.add('lit');
    };
    /** The pointer's place from the center, on the page. */
    const fromCenter = (e: { clientX: number; clientY: number }): [number, number] => {
      const r = parent.getBoundingClientRect();
      return [e.clientX - r.left - cx, e.clientY - r.top - cy];
    };
    /**
     * The entry under the pointer, or -1. The entries take no pointer events of their own (pointer-events: none), so
     * every press lands on the view under them: a middle press on one still reaches the view and orbits.
     */
    const under = (e: { clientX: number; clientY: number }): number =>
      buttons.findIndex((b) => {
        const r = b.getBoundingClientRect();
        return e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom;
      });
    const move = (e: PointerEvent): void => {
      const [dx, dy] = fromCenter(e);
      const on = under(e);
      light(on >= 0 ? on : pieSlot(dx, dy, buttons.length));
    };
    const down = (e: PointerEvent): void => {
      const [dx, dy] = fromCenter(e);
      const on = under(e);
      const what = piePress(e.button, { onEntry: on >= 0, onPie: Math.hypot(dx, dy) <= PIE_RADIUS + PIE_REACH, lit });
      if (what === 'pass') return this.close();
      e.preventDefault();
      e.stopPropagation();
      if (what === 'cancel') this.close();
      else if (what === 'entry') choose(on);
      else if (what === 'choose') choose(lit);
    };
    const choiceIds = shown.map((c) => c.id);
    const key = (e: KeyboardEvent): void => {
      e.preventDefault();
      e.stopPropagation();
      if (e.repeat) return;
      const what = pieKey(
        { code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey },
        { lit, choices: choiceIds, keymap, openKeys, ...(openAction !== undefined ? { openAction } : {}) },
      );
      if (what.kind === 'close') this.close();
      else if (what.kind === 'choose') choose(what.i);
    };
    const up = (e: KeyboardEvent): void => {
      if (!openKeys.includes(e.code) || lit < 0) return;
      e.preventDefault();
      e.stopPropagation();
      choose(lit);
    };
    const opts = { capture: true };
    window.addEventListener('pointermove', move, opts);
    window.addEventListener('pointerdown', down, opts);
    window.addEventListener('keydown', key, opts);
    window.addEventListener('keyup', up, opts);
    window.addEventListener('blur', this.closeFn);
    this.off = () => {
      alone();
      window.removeEventListener('pointermove', move, opts);
      window.removeEventListener('pointerdown', down, opts);
      window.removeEventListener('keydown', key, opts);
      window.removeEventListener('keyup', up, opts);
      window.removeEventListener('blur', this.closeFn);
    };
  }

  private readonly closeFn = (): void => this.close();

  close(): void {
    this.off();
    this.off = () => undefined;
    this.el?.remove();
    this.el = null;
  }
}
