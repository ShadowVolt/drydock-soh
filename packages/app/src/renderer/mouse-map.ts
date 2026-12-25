// SPDX-License-Identifier: MIT
// Which mouse button and wheel turn do what in the view, read from the keymap (shared/keys.ts): the select button,
// the loop pick, the right-click menu, orbit and pan, the zoom rows, and the double presses (Stand here). The view asks at each press and wheel turn,
// so a rebinding counts from the next one.
//
// Prior art: Blender's keymap holds mouse events (LEFTMOUSE, MIDDLEMOUSE, WHEELUPMOUSE, with click and click-drag
// values) beside keys; Preferences › Input › Emulate 3 Button Mouse makes Alt with the left button the middle button.
import type { ActionId, Binding, Chord, KeyContext } from '../shared/keys';
import { altClickIsLoop, isClick } from './view/navigation';

/**
 * What a press is for: turning or sliding the view, selecting, the right-click menu, edit mode's loop pick (or its add),
 * placing the 3D cursor, or the first press of a double press (which does nothing on its own).
 */
export type MouseRole = 'orbit' | 'pan' | 'select' | 'menu' | 'loop' | 'loopAdd' | 'cursor' | 'doubleFirst';

/** The rows a press can answer, by action. */
const ROLES: Readonly<Partial<Record<ActionId, MouseRole>>> = {
  'select.click': 'select',
  'select.loop': 'loop',
  'select.loopAdd': 'loopAdd',
  'view.contextMenu': 'menu',
  'nav.orbit': 'orbit',
  'nav.pan': 'pan',
  'cursor.place': 'cursor',
};

type Mods = { shift: boolean; ctrl: boolean; alt: boolean };

/** Whether `c` is button `button` with exactly these modifiers and this gesture (a button chord without one is a click). */
function matches(c: Chord, button: number, m: Mods, gesture: 'click' | 'drag' | 'double'): boolean {
  return c.code === `Mouse${button}` && (c.gesture ?? 'click') === gesture && !!c.ctrl === m.ctrl && !!c.shift === m.shift && !!c.alt === m.alt;
}

/** The role of the first row, in `contexts`' order, with a chord for this press and gesture; null for none. */
function roleOf(button: number, m: Mods, gesture: 'click' | 'drag', contexts: readonly KeyContext[], keymap: readonly Binding[]): MouseRole | null {
  for (const context of contexts) {
    for (const b of keymap) {
      const role = ROLES[b.action];
      if (role && b.context === context && b.chords.some((c) => matches(c, button, m, gesture))) return role;
    }
  }
  return null;
}

/** The select button: the button of select.click's first button chord, or null when it has none (nothing selects). */
export function selectButton(keymap: readonly Binding[]): number | null {
  const c = keymap.find((b) => b.action === 'select.click')?.chords.find((x) => /^Mouse[0-4]$/.test(x.code));
  return c ? Number(c.code.slice(5)) : null;
}

/**
 * What a press becomes if it is let go within a click's few pixels (`click`) and what if it is dragged (`drag`), so
 * the view can wait to decide. Ctrl, Shift and Alt match exactly, as keys do. The select button is the exception: a
 * press of it that no other row takes is a select whatever is held (Shift+click adds, a Ctrl drag boxes: press.ts's
 * rule), and its drag is null, the ordinary press; a press with the button and modifiers of a live double row
 * (Stand here's) is 'doubleFirst' instead: in place it selects nothing, and dragged it is that ordinary press. With `emulate` on, a left drag with Alt counts as a middle drag
 * with Alt dropped (Blender's Emulate 3 Button Mouse), so it orbits, or with Shift pans, where the middle drag does.
 * In edit mode Alt+left's click is the loop pick either way.
 */
export function pressRoles(
  e: { button: number; shift: boolean; ctrl: boolean; alt: boolean },
  contexts: readonly KeyContext[],
  keymap: readonly Binding[],
  emulate: boolean,
): { click: MouseRole | null; drag: 'orbit' | 'pan' | null } {
  const m: Mods = { shift: e.shift, ctrl: e.ctrl, alt: e.alt };
  let role = roleOf(e.button, m, 'drag', contexts, keymap);
  if (emulate && e.button === 0 && e.alt) role = roleOf(1, { ...m, alt: false }, 'drag', contexts, keymap) ?? role;
  const drag = role === 'orbit' || role === 'pan' ? role : null;
  let click = roleOf(e.button, m, 'click', contexts, keymap);
  // A press with the chord of a live double row (Stand here's Alt+double-click) is waited on: let go in place it is
  // 'doubleFirst', which selects nothing, so the selection stays as it was; dragged, it is the ordinary press.
  const halfDouble = contexts.some((c) => keymap.some((b) => b.context === c && b.chords.some((x) => matches(x, e.button, m, 'double'))));
  if (click === null && drag === null && e.button === selectButton(keymap)) click = halfDouble ? 'doubleFirst' : 'select';
  return { click, drag };
}

/** Two presses within this long and this close make a double press (Chord.gesture 'double'). */
export const DOUBLE_MS = 400;
export const DOUBLE_PX = 4;

/**
 * Tells a double press of a mouse row (a chord with gesture 'double', such as Stand here's Alt+double-click) from two
 * clicks: the second press of the same button with the same Ctrl, Shift and Alt within 400 ms and 4 px of the first
 * is the double, and answers the first row in `contexts`' order with that chord; any other press starts the count
 * again, and so does a first press dragged away before it was let go (`up`). The first press goes on as its ordinary press, as a double-click's first click does in any editor.
 */
export class DoublePress {
  private last: { button: number; m: Mods; at: readonly [number, number]; timeMs: number } | null = null;

  /** A press: the action of the double row it completes, or null (the press may be a double's first). */
  press(e: Mods & { button: number; at: readonly [number, number]; timeMs: number }, contexts: readonly KeyContext[], keymap: readonly Binding[]): ActionId | null {
    const m: Mods = { shift: e.shift, ctrl: e.ctrl, alt: e.alt };
    const l = this.last;
    const again = l !== null && l.button === e.button && l.m.shift === m.shift && l.m.ctrl === m.ctrl && l.m.alt === m.alt
      && e.timeMs - l.timeMs <= DOUBLE_MS && Math.hypot(e.at[0] - l.at[0], e.at[1] - l.at[1]) <= DOUBLE_PX;
    if (!again) {
      this.last = { button: e.button, m, at: [e.at[0], e.at[1]], timeMs: e.timeMs };
      return null;
    }
    this.last = null;
    for (const context of contexts) {
      const row = keymap.find((b) => b.context === context && b.chords.some((c) => matches(c, e.button, m, 'double')));
      if (row) return row.action;
    }
    return null;
  }

  /**
   * A button let go at `at`: a first press let go more than 4 px from where it began was a drag, not a click, so no
   * press after it makes a double with it (an Alt+drag box, then another from the same corner).
   */
  up(e: { button: number; at: readonly [number, number] }): void {
    const l = this.last;
    if (l && l.button === e.button && Math.hypot(e.at[0] - l.at[0], e.at[1] - l.at[1]) > DOUBLE_PX) this.last = null;
  }
}

/**
 * The zoom row a wheel turn answers: WheelUp (deltaY below 0) or WheelDown, matched against the zoom rows' wheel
 * chords with exact modifiers. A turn with modifiers no row binds zooms as the plain wheel does. Null for no turn, or
 * when no row has the wheel's direction.
 */
export function wheelAction(e: { deltaY: number; shift: boolean; ctrl: boolean; alt: boolean }, keymap: readonly Binding[]): 'nav.zoomIn' | 'nav.zoomOut' | null {
  if (e.deltaY === 0) return null;
  const code = e.deltaY < 0 ? 'WheelUp' : 'WheelDown';
  const zoom = keymap.filter((b): b is Binding & { action: 'nav.zoomIn' | 'nav.zoomOut' } => b.action === 'nav.zoomIn' || b.action === 'nav.zoomOut');
  const find = (m: Mods) => zoom.find((b) => b.chords.some((c) => c.code === code && !!c.ctrl === m.ctrl && !!c.shift === m.shift && !!c.alt === m.alt))?.action ?? null;
  return find(e) ?? find({ shift: false, ctrl: false, alt: false });
}

/** Button `b`'s bit in a pointer event's `buttons` (left 1, right 2, middle 4, then 8 and 16); 0 for none. */
export function buttonBit(b: number | null): number {
  return b === null ? 0 : ([1, 4, 2, 8, 16][b] ?? 0);
}

/**
 * Whether a pointer event's `buttons` hold another button than `select` (the select button): a second press during a
 * drag the select button started, which calls it off, as a right press calls off Blender's tweak. Null: every button
 * is another.
 */
export function otherButtonHeld(buttons: number, select: number | null): boolean {
  return (buttons & ~buttonBit(select)) !== 0;
}

type Px = [number, number];

/**
 * A press the view waits on (pressRoles gave it a drag, or a click other than select): while the pointer stays within
 * the click's few pixels (the loop pick's 4, else isClick's 3) it may still be that click; past them it is its orbit or
 * pan, counted from where it stopped being a click so the turn starts smoothly, or with no drag an ordinary press of the
 * select button from where it began. `e` is the press, kept for that press.
 */
export class WaitingPress<E extends { shiftKey: boolean }> {
  private last: Px;
  private moved = false;

  constructor(
    readonly roles: { click: MouseRole | null; drag: 'orbit' | 'pan' | null },
    readonly e: E,
    readonly at: Px,
  ) {
    this.last = at;
  }

  /** The pointer is at `px`: 'wait' while it may still be a click, 'press' for the ordinary press, else the travel since the last move. */
  move(px: readonly [number, number]): 'wait' | 'press' | [number, number] {
    if (!this.moved) {
      const { click } = this.roles;
      if (click && (click === 'loop' || click === 'loopAdd' ? altClickIsLoop : isClick)(this.at, px)) return 'wait';
      this.moved = true;
      if (!this.roles.drag) return 'press';
      if (click) this.last = [px[0], px[1]];
    }
    const step: [number, number] = [px[0] - this.last[0], px[1] - this.last[1]];
    this.last = [px[0], px[1]];
    return step;
  }

  /** Let go: 'moved' when it turned the view, else its click (null for none). */
  up(): 'moved' | MouseRole | null {
    return this.moved ? 'moved' : this.roles.click;
  }
}
