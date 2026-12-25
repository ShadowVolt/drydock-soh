// SPDX-License-Identifier: MIT
// Which key presses a field keeps from the window's shortcuts.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { inField, isFunctionKey, typingInField } from '../src/renderer/typing';

class El {
  isContentEditable = false;
}
class Input extends El {
  constructor(readonly type: string) {
    super();
  }
}
const g = globalThis as Record<string, unknown>;
const names = ['HTMLElement', 'HTMLInputElement', 'HTMLTextAreaElement', 'HTMLSelectElement'];
let saved: unknown[];
beforeEach(() => {
  saved = names.map((n) => g[n]);
  Object.assign(g, { HTMLElement: El, HTMLInputElement: Input, HTMLTextAreaElement: class extends El {}, HTMLSelectElement: class extends El {} });
});
afterEach(() => names.forEach((n, i) => (g[n] = saved[i])));
const press = (target: unknown, code: string, ctrlKey = false): KeyboardEvent => ({ target, code, ctrlKey, metaKey: false }) as never;

describe('keys pressed in a field', () => {
  it('a text field keeps plain keys and Ctrl+Z; a slider keeps plain keys, and Ctrl+Z undoes the design', () => {
    const text = new Input('text'), slider = new Input('range');
    expect(typingInField(press(text, 'KeyG'))).toBe(true);
    expect(typingInField(press(text, 'KeyZ', true))).toBe(true);
    expect([typingInField(press(text, 'KeyS', true)), inField(press(text, 'KeyS', true))]).toEqual([false, true]);
    expect(typingInField(press(slider, 'ArrowLeft'))).toBe(true);
    expect([typingInField(press(slider, 'KeyZ', true)), inField(press(slider, 'KeyZ', true))]).toEqual([false, false]);
    expect(inField(press(new El(), 'KeyG'))).toBe(false);
  });

  it("a function key is the window's from any field: F5 plays, F3 searches", () => {
    for (const type of ['text', 'number', 'range']) for (const code of ['F1', 'F3', 'F5', 'F8', 'F12']) expect(typingInField(press(new Input(type), code)), `${type} ${code}`).toBe(false);
    expect([isFunctionKey(press(null, 'F5')), isFunctionKey(press(null, 'KeyF'))]).toEqual([true, false]);
    expect(typingInField(press(new Input('text'), 'KeyF'))).toBe(true);
  });

  it('a menu of choices (a select) keeps plain keys; its Ctrl+Z, Ctrl+Y and Ctrl+Shift+Z are the window\'s, and only what runs from a field runs', () => {
    const menu = new (g.HTMLSelectElement as new () => El)();
    for (const code of ['ArrowDown', 'KeyM', 'Delete', 'KeyX', 'Space']) expect(typingInField(press(menu, code)), code).toBe(true);
    for (const code of ['KeyZ', 'KeyY']) expect(typingInField(press(menu, code, true)), code).toBe(false);
    expect(typingInField({ ...press(menu, 'KeyZ', true), shiftKey: true } as never)).toBe(false);
    // Still a field: Ctrl+X, Ctrl+V and the like, which act on parts, don't run from it (registry.ts runsFromField).
    expect(inField(press(menu, 'KeyX', true))).toBe(true);
  });

  it("a switch just pressed has the keys: Ctrl+Z takes its step back, and it stays a field for the rest", () => {
    for (const box of [new Input('checkbox'), new Input('radio')]) {
      for (const code of ['KeyZ', 'KeyY']) expect(typingInField(press(box, code, true)), `${box.type} ${code}`).toBe(false);
      expect(typingInField(press(box, 'Space'))).toBe(true);
      expect(inField(press(box, 'KeyX', true))).toBe(true);
    }
  });
});
