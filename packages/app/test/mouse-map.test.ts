// SPDX-License-Identifier: MIT
// Which mouse button and wheel turn do what, read from the keymap (renderer/mouse-map.ts): the default buttons, the
// emulated middle button, a rebound or unbound orbit, and the wheel's zoom rows.
import { describe, expect, it } from 'vitest';
import { DoublePress, otherButtonHeld, pressRoles, selectButton, WaitingPress, wheelAction } from '../src/renderer/mouse-map';
import { effectiveKeymap, KEYMAP, type KeyContext } from '../src/shared/keys';

const r = (button: number, mods = {}, contexts: KeyContext[] = ['object', 'window'], emulate = false, km = KEYMAP) =>
  pressRoles({ button, shift: false, ctrl: false, alt: false, ...mods }, contexts, km, emulate);
const wheel = (deltaY: number, mods = {}) => ({ deltaY, shift: false, ctrl: false, alt: false, ...mods });

describe('mouse buttons from the keymap', () => {
  it('the default buttons: middle orbits, Shift+middle pans, right drag orbits and right click opens the menu, left selects', () => {
    expect(r(1).drag).toBe('orbit');
    expect(r(1, { shift: true }).drag).toBe('pan');
    expect(r(2)).toEqual({ click: 'menu', drag: 'orbit' });
    expect(r(2, { shift: true }).drag).toBe('pan');
    expect(r(0).click).toBe('select');
    expect(r(0).drag).toBeNull();
    // The select button selects whatever is held: Shift+click adds, a Ctrl drag boxes (press.ts decides).
    expect(r(0, { shift: true })).toEqual({ click: 'select', drag: null });
    expect(r(0, { ctrl: true })).toEqual({ click: 'select', drag: null });
    expect(selectButton(KEYMAP)).toBe(0);
  });

  it('emulate off: Alt+left click in edit mode is the loop and its drag is no orbit', () => {
    expect(r(0, { alt: true }, ['edit', 'window'], false)).toEqual({ click: 'loop', drag: null });
    expect(r(0, { alt: true }, ['object', 'window'], false).drag).toBeNull();
    // In object mode Alt+left is Stand here's double press (view.standHere): its single press selects nothing, so
    // standing on a floor keeps the selection.
    expect(r(0, { alt: true }, ['object', 'window'], false)).toEqual({ click: 'doubleFirst', drag: null });
    // The view waits on it: let go in place it is that click, which selects nothing; dragged past a click's 3 px it is
    // the ordinary press of the select button from where it began (a box, a handle, a stroke), as before.
    const inPlace = new WaitingPress(r(0, { alt: true }, ['object', 'window'], false), { shiftKey: false }, [100, 100]);
    expect(inPlace.move([102, 101])).toBe('wait');
    expect(inPlace.up()).toBe('doubleFirst');
    const dragged = new WaitingPress(r(0, { alt: true }, ['object', 'window'], false), { shiftKey: false }, [100, 100]);
    expect(dragged.move([110, 100])).toBe('press');
    // Other modifiers on the select button still select; in edit mode the double row isn't live.
    expect(r(0, { alt: true, shift: true }, ['object', 'window'], false).click).toBe('select');
    // Rebound to Alt+middle, the left button's Alt press selects again.
    const km = effectiveKeymap([{ action: 'view.standHere', context: 'object', chords: [{ code: 'Mouse1', alt: true, gesture: 'double' }] }]);
    expect(r(0, { alt: true }, ['object', 'window'], false, km).click).toBe('select');
  });

  it("Shift+Alt+left click adds the loop in edit mode (Blender's extend), with emulate off and on (review I1)", () => {
    expect(r(0, { alt: true, shift: true }, ['edit', 'window'], false)).toEqual({ click: 'loopAdd', drag: null });
    expect(r(0, { alt: true, shift: true }, ['edit', 'window'], true)).toEqual({ click: 'loopAdd', drag: 'pan' });
    // In object mode there is no loop: an ordinary Shift press with Alt held.
    expect(r(0, { alt: true, shift: true }, ['object', 'window'], false)).toEqual({ click: 'select', drag: null });
  });

  it('emulate on: Alt+left drag orbits, Shift+Alt+left drag pans, and the Alt+click is still the loop', () => {
    expect(r(0, { alt: true }, ['edit', 'window'], true)).toEqual({ click: 'loop', drag: 'orbit' });
    expect(r(0, { alt: true, shift: true }, ['object', 'window'], true).drag).toBe('pan');
    expect(r(0, { alt: true }, ['object', 'window'], true).drag).toBe('orbit');
    // Without Alt the left button still selects.
    expect(r(0, {}, ['object', 'window'], true)).toEqual({ click: 'select', drag: null });
  });

  it('rebinding orbit to a side button moves it; with orbit unbound no button orbits', () => {
    const side = effectiveKeymap([{ action: 'nav.orbit', context: 'window', chords: [{ code: 'Mouse3', gesture: 'drag' }] }]);
    expect(r(3, {}, undefined, false, side).drag).toBe('orbit');
    expect(r(1, {}, undefined, false, side).drag).toBeNull();
    const none = effectiveKeymap([{ action: 'nav.orbit', context: 'window', chords: [] }]);
    expect([0, 1, 2, 3, 4].map((b) => r(b, {}, undefined, true, none).drag)).not.toContain('orbit');
    expect([0, 1, 2, 3, 4].map((b) => r(b, { alt: true }, ['edit', 'window'], true, none).drag)).not.toContain('orbit');
  });

  it('the select button follows select.click: moved to the right button, the left one no longer selects', () => {
    const right = effectiveKeymap([
      { action: 'select.click', context: 'window', chords: [{ code: 'Mouse2', gesture: 'click' }] },
      { action: 'view.contextMenu', context: 'window', chords: [{ code: 'Mouse0', gesture: 'click' }] },
    ]);
    expect(selectButton(right)).toBe(2);
    expect(r(0, {}, undefined, false, right).click).toBe('menu');
    expect(r(2, {}, undefined, false, right)).toEqual({ click: 'select', drag: 'orbit' });
    const unbound = effectiveKeymap([{ action: 'select.click', context: 'window', chords: [] }]);
    expect(selectButton(unbound)).toBeNull();
    expect(r(0, {}, undefined, false, unbound)).toEqual({ click: null, drag: null });
  });

  it('Shift+right: a click places the cursor and a drag pans; plain right is the menu and the orbit', () => {
    expect(r(2, { shift: true })).toEqual({ click: 'cursor', drag: 'pan' });
    expect(r(2)).toEqual({ click: 'menu', drag: 'orbit' });
    // In edit mode too: the row is the window's.
    expect(r(2, { shift: true }, ['edit', 'window'])).toEqual({ click: 'cursor', drag: 'pan' });
  });

  it('with the select button on the right button, Shift+right-click still places the cursor', () => {
    const km = effectiveKeymap([{ action: 'select.click', context: 'window', chords: [{ code: 'Mouse2', gesture: 'click' }] }, { action: 'view.contextMenu', context: 'window', chords: [{ code: 'Mouse0', gesture: 'click' }] }]);
    expect(r(2, { shift: true }, undefined, false, km).click).toBe('cursor');
    // Taken off its chord, Shift+right-click is the select button's again (Shift adds).
    const off = effectiveKeymap([{ action: 'select.click', context: 'window', chords: [{ code: 'Mouse2', gesture: 'click' }] }, { action: 'cursor.place', context: 'window', chords: [] }, { action: 'nav.pan', context: 'window', chords: [] }]);
    expect(r(2, { shift: true }, undefined, false, off).click).toBe('select');
  });

  it('the wheel zooms by direction; a rebinding moves it; a modified wheel nobody binds still zooms', () => {
    expect(wheelAction(wheel(-1), KEYMAP)).toBe('nav.zoomIn');
    expect(wheelAction(wheel(1), KEYMAP)).toBe('nav.zoomOut');
    expect(wheelAction(wheel(1, { ctrl: true }), KEYMAP)).toBe('nav.zoomOut');
    expect(wheelAction(wheel(0), KEYMAP)).toBeNull();
    const swapped = effectiveKeymap([
      { action: 'nav.zoomIn', context: 'window', chords: [{ code: 'WheelDown' }] },
      { action: 'nav.zoomOut', context: 'window', chords: [{ code: 'WheelUp' }] },
    ]);
    expect(wheelAction(wheel(1), swapped)).toBe('nav.zoomIn');
    // A modified wheel a row binds goes to that row; with both rows unbound the wheel zooms nothing.
    const ctrlIn = effectiveKeymap([{ action: 'nav.zoomIn', context: 'window', chords: [{ code: 'WheelUp' }, { code: 'WheelDown', ctrl: true }] }]);
    expect(wheelAction(wheel(1, { ctrl: true }), ctrlIn)).toBe('nav.zoomIn');
    expect(wheelAction(wheel(1), ctrlIn)).toBe('nav.zoomOut');
    const off = effectiveKeymap([{ action: 'nav.zoomIn', context: 'window', chords: [] }, { action: 'nav.zoomOut', context: 'window', chords: [] }]);
    expect(wheelAction(wheel(-1), off)).toBeNull();
  });

  it("a drag the select button started: another button held or pressed cancels it, whichever the select button is (review I2)", () => {
    // Left is the select button: the right held too cancels; the left alone doesn't.
    expect(otherButtonHeld(1, 0)).toBe(false);
    expect(otherButtonHeld(1 | 2, 0)).toBe(true);
    // Right is the select button (buttons bit 2): the right alone is the drag, the left held too cancels it.
    expect(otherButtonHeld(2, 2)).toBe(false);
    expect(otherButtonHeld(2 | 1, 2)).toBe(true);
    expect(otherButtonHeld(4, 1)).toBe(false);
  });

  it('a press the view waits on: a click while still, then its gesture from where it stopped being one, or an ordinary press (review M6)', () => {
    const menu = new WaitingPress({ click: 'menu', drag: 'orbit' }, { shiftKey: false }, [100, 100]);
    expect(menu.move([102, 101])).toBe('wait');
    expect(menu.move([110, 100])).toEqual([0, 0]); // past the click: the turn starts here, smoothly
    expect(menu.move([115, 98])).toEqual([5, -2]);
    expect(menu.up()).toBe('moved');
    const click = new WaitingPress({ click: 'menu', drag: 'orbit' }, { shiftKey: false }, [100, 100]);
    expect(click.move([101, 101])).toBe('wait');
    expect(click.up()).toBe('menu');
    // The loop allows 4 px; past them with no orbit (emulate off) it is an ordinary press.
    const loop = new WaitingPress({ click: 'loop', drag: null }, { shiftKey: false }, [100, 100]);
    expect(loop.move([104, 100])).toBe('wait');
    expect(loop.move([105, 100])).toBe('press');
    // A middle drag has no click: it turns from the first move.
    const middle = new WaitingPress({ click: null, drag: 'orbit' }, { shiftKey: false }, [100, 100]);
    expect(middle.move([101, 100])).toEqual([1, 0]);
  });

  it('a double Alt+left press within 400 ms and 4 px is view.standHere; slower or farther apart is two clicks', () => {
    const OBJ: KeyContext[] = ['object', 'window'];
    const alt = (at: [number, number], timeMs: number, mods = {}) => ({ button: 0, shift: false, ctrl: false, alt: true, at, timeMs, ...mods });
    const d = new DoublePress();
    expect(d.press(alt([100, 100], 1000), OBJ, KEYMAP)).toBeNull();
    expect(d.press(alt([103, 102], 1390), OBJ, KEYMAP)).toBe('view.standHere');
    // A third press starts again: it is no double of the second.
    expect(d.press(alt([103, 102], 1500), OBJ, KEYMAP)).toBeNull();
    // Too slow: two clicks; the second can start a double of its own.
    const slow = new DoublePress();
    expect(slow.press(alt([100, 100], 0), OBJ, KEYMAP)).toBeNull();
    expect(slow.press(alt([100, 100], 401), OBJ, KEYMAP)).toBeNull();
    expect(slow.press(alt([100, 100], 600), OBJ, KEYMAP)).toBe('view.standHere');
    // Too far apart.
    const far = new DoublePress();
    expect(far.press(alt([100, 100], 0), OBJ, KEYMAP)).toBeNull();
    expect(far.press(alt([105, 100], 100), OBJ, KEYMAP)).toBeNull();
    // Another button, other modifiers, no Alt, or edit mode: no double.
    const other = new DoublePress();
    expect(other.press(alt([100, 100], 0), OBJ, KEYMAP)).toBeNull();
    expect(other.press(alt([100, 100], 100, { shift: true }), OBJ, KEYMAP)).toBeNull();
    const plain = new DoublePress();
    expect(plain.press(alt([100, 100], 0, { alt: false }), OBJ, KEYMAP)).toBeNull();
    expect(plain.press(alt([100, 100], 100, { alt: false }), OBJ, KEYMAP)).toBeNull();
    const edit = new DoublePress();
    expect(edit.press(alt([100, 100], 0), ['edit', 'window'], KEYMAP)).toBeNull();
    expect(edit.press(alt([100, 100], 100), ['edit', 'window'], KEYMAP)).toBeNull();
    // A drag is no click: a press dragged away and let go, then a press back where it began, is no double (an Alt+drag
    // box, then another from the same corner). Let go in place, it still counts.
    const drag = new DoublePress();
    expect(drag.press(alt([100, 100], 0), OBJ, KEYMAP)).toBeNull();
    drag.up({ button: 0, at: [300, 250] });
    expect(drag.press(alt([100, 100], 100), OBJ, KEYMAP)).toBeNull();
    const still = new DoublePress();
    expect(still.press(alt([100, 100], 0), OBJ, KEYMAP)).toBeNull();
    still.up({ button: 0, at: [101, 101] });
    expect(still.press(alt([100, 100], 100), OBJ, KEYMAP)).toBe('view.standHere');
    // A rebinding counts: a double on the middle button.
    const km = effectiveKeymap([{ action: 'view.standHere', context: 'object', chords: [{ code: 'Mouse1', gesture: 'double' }] }]);
    const mid = new DoublePress();
    expect(mid.press({ ...alt([0, 0], 0), button: 1, alt: false }, OBJ, km)).toBeNull();
    expect(mid.press({ ...alt([0, 0], 50), button: 1, alt: false }, OBJ, km)).toBe('view.standHere');
  });
});
