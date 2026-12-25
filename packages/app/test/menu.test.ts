// SPDX-License-Identifier: MIT
// The app menu's template (main/menu.ts) on its own: what a question up over the menu's window grays, and the Undo and
// Redo labels as the focused design's state gives them (Surface A Task 0).
import { describe, expect, it } from 'vitest';
import type { MenuItemConstructorOptions } from 'electron';
import { menuTemplate, type MenuOptions } from '../src/main/menu';
import { KEYMAP } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';

const BASE: MenuOptions = { platform: 'win32', dev: false, keymap: KEYMAP, clip: false, command: () => undefined };

/** The item labeled `label` in the top menu labeled `menu`. */
function itemOf(template: MenuItemConstructorOptions[], menu: string, label: string): MenuItemConstructorOptions {
  const top = template.find((m) => m.label === menu);
  const found = (top?.submenu as MenuItemConstructorOptions[] | undefined)?.find((i) => i.label === label);
  if (!found) throw new Error(`no ${menu} › ${label}`);
  return found;
}

describe('the app menu', () => {
  it("the window's quit and close commands are disabled while a question is up and restored after", () => {
    const up = menuTemplate({ ...BASE, questionUp: true });
    expect(itemOf(up, TEXT.menu.file, TEXT.menu.quit).enabled).toBe(false);
    expect(itemOf(up, TEXT.menu.file, TEXT.menu.close).enabled).toBe(false);
    // The menu built for a window with no question (the question answered, or another window focused) has them on.
    for (const o of [{ ...BASE, questionUp: false }, BASE]) {
      const t = menuTemplate(o);
      expect(itemOf(t, TEXT.menu.file, TEXT.menu.quit).enabled).not.toBe(false);
      expect(itemOf(t, TEXT.menu.file, TEXT.menu.close).enabled).not.toBe(false);
    }
  });

  it('File holds Finalize and Save to Library, each sending its own action, grayed in a window with no tab, with no default key', () => {
    const sent: string[] = [];
    const t = menuTemplate({ ...BASE, command: (a) => void sent.push(a) });
    for (const [label, action] of [[TEXT.menu.finalize, 'file.finalize'], [TEXT.menu.saveToLibrary, 'file.saveToLibrary']] as const) {
      const item = itemOf(t, TEXT.menu.file, label);
      expect(item.enabled).not.toBe(false);
      expect(item.accelerator).toBeUndefined();
      (item.click as () => void)();
      expect(sent.at(-1)).toBe(action);
      expect(itemOf(menuTemplate({ ...BASE, empty: true }), TEXT.menu.file, label).enabled).toBe(false);
      // Neither action has a chord, numpad or other.
      expect(KEYMAP.find((b) => b.action === action)?.chords).toEqual([]);
    }
  });

  it("the Undo label follows the focused design's state", () => {
    const named = menuTemplate({ ...BASE, undoLabel: 'Move', redoLabel: 'Rotate' });
    const undo = itemOf(named, TEXT.menu.edit, TEXT.menu.undoThis('Move'));
    expect(undo.enabled).toBe(true);
    expect(itemOf(named, TEXT.menu.edit, TEXT.menu.redoThis('Rotate')).enabled).toBe(true);
    const none = menuTemplate({ ...BASE, undoLabel: null, redoLabel: null });
    expect(itemOf(none, TEXT.menu.edit, TEXT.menu.undo).enabled).toBe(false);
    expect(itemOf(none, TEXT.menu.edit, TEXT.menu.redo).enabled).toBe(false);
    // Unknown (no design focused yet): the plain labels, left as they are.
    const unknown = menuTemplate(BASE);
    expect(itemOf(unknown, TEXT.menu.edit, TEXT.menu.undo).enabled).toBeUndefined();
  });

  it('View has the looks, each sending its own action', () => {
    const sent: string[] = [];
    const t = menuTemplate({ ...BASE, command: (a) => void sent.push(a) });
    const looks = [[TEXT.menu.asInGame, 'view.asInGame'], [TEXT.menu.form, 'view.form'], [TEXT.menu.wireframe, 'view.wireframe']] as const;
    for (const [label] of looks) (itemOf(t, TEXT.menu.view, label).click as () => void)();
    expect(sent).toEqual(looks.map(([, action]) => action));
  });

  it('View › Animate Effects is a checkbox on the effectsPlay setting, set through its own call and grayed under a question', () => {
    const set: boolean[] = [];
    for (const on of [false, true]) {
      const t = menuTemplate({ ...BASE, effectsPlay: on, setEffectsPlay: (v) => void set.push(v) });
      const item = itemOf(t, TEXT.menu.view, TEXT.menu.animateEffects);
      expect(item.type).toBe('checkbox');
      expect(item.checked).toBe(on);
      expect(item.enabled).not.toBe(false);
      (item.click as () => void)();
    }
    // Each click asks for the other state: main saves it, or with a question up builds the menu again (F15).
    expect(set).toEqual([true, false]);
    const up = itemOf(menuTemplate({ ...BASE, effectsPlay: true, questionUp: true, setEffectsPlay: () => undefined }), TEXT.menu.view, TEXT.menu.animateEffects);
    expect(up.enabled).toBe(false);
  });
});
