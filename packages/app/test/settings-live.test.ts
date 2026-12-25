// SPDX-License-Identifier: MIT
// The window's live settings (renderer/settings-live.ts): the effective keymap follows each settings message, the
// listeners hear each change once, and the tooltips built once are written again when the keymap changes.
import { TEXT } from '../src/shared/text';
import { describe, expect, it } from 'vitest';
import { changedFields, keyTips, LiveSettings } from '../src/renderer/settings-live';
import { DEFAULT_SETTINGS, type Settings } from '../src/shared/ipc';
import { actionFor, KEYMAP, withKeys } from '../src/shared/keys';

const F2 = { code: 'F2', ctrl: false, shift: false, alt: false };
const withSave = (code: string): Settings => ({ ...DEFAULT_SETTINGS, keymap: [{ action: 'file.save', context: 'window', chords: [{ code }] }] });

describe('live settings', () => {
  it('keymap follows set, and listeners hear each change once', () => {
    const live = new LiveSettings(DEFAULT_SETTINGS);
    expect(live.keymap()).toEqual(KEYMAP);
    expect(actionFor(F2, ['window'], live.keymap())).toBeNull();
    let heard = 0;
    const off = live.onChange(() => heard++);
    live.set(withSave('F2'));
    expect(heard).toBe(1);
    expect(actionFor(F2, ['window'], live.keymap())).toBe('file.save');
    // Ctrl+S is the default's no longer.
    expect(actionFor({ code: 'KeyS', ctrl: true, shift: false, alt: false }, ['window'], live.keymap())).toBeNull();
    expect(live.now.keymap).toEqual(withSave('F2').keymap);
    // The keymap is made once a set: the same list until the next.
    expect(live.keymap()).toBe(live.keymap());
    const before = live.keymap();
    live.set({ ...live.now, units: 'ft' });
    expect(heard).toBe(2);
    expect(live.now.units).toBe('ft');
    expect(live.keymap()).not.toBe(before);
    expect(live.keymap()).toEqual(before);
    off();
    live.set(DEFAULT_SETTINGS);
    expect(heard).toBe(2);
    expect(actionFor(F2, ['window'], live.keymap())).toBeNull();
  });

  it('a tooltip built once shows the new key after a rebinding', () => {
    const live = new LiveSettings(DEFAULT_SETTINGS);
    const tip = keyTips(live);
    const button = { title: '' };
    const text = (): string => withKeys('Saves ({key:file.save}).', live.keymap());
    tip(button, text);
    expect(button.title).toBe(`Saves (${TEXT.keys.ctrl}+S).`);
    live.set(withSave('F2'));
    expect(button.title).toBe('Saves (F2).');
    // A tooltip with a reason of its own (a grayed button) is the text function's to choose; it is asked again.
    let grayed = true;
    const other = { title: '' };
    const forget = tip(other, () => (grayed ? 'Not here' : text()));
    expect(other.title).toBe('Not here');
    grayed = false;
    live.set(withSave('F3'));
    expect(other.title).toBe('Saves (F3).');
    expect(button.title).toBe('Saves (F3).');
    // A button that goes before the page does is let go of.
    forget();
    live.set(withSave('F4'));
    expect([button.title, other.title]).toEqual(['Saves (F4).', 'Saves (F3).']);
  });

  it('changedFields names only what a settings message changed, so a keymap change leaves the units alone', () => {
    const a = { ...DEFAULT_SETTINGS, keymap: [{ action: 'file.save', context: 'window' as const, chords: [{ code: 'F2' }] }] };
    // The same values in new objects (each message is a fresh copy): nothing changed.
    expect([...changedFields(a, JSON.parse(JSON.stringify(a)))]).toEqual([]);
    expect([...changedFields(a, withSave('F3'))]).toEqual(['keymap']);
    expect([...changedFields(a, { ...a, units: 'ft' })]).toEqual(['units']);
    expect([...changedFields(a, { ...a, emulate3Button: true, grid: { sizeFt: 2, snapFt: null } })].sort()).toEqual(['emulate3Button', 'grid']);
  });

  it('the defaults are frozen through, so no window can change another\'s copy', () => {
    expect(Object.isFrozen(DEFAULT_SETTINGS.keymap)).toBe(true);
    expect(Object.isFrozen(DEFAULT_SETTINGS.recentProjects)).toBe(true);
    expect(Object.isFrozen(DEFAULT_SETTINGS.grid)).toBe(true);
  });
});
