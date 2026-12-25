// SPDX-License-Identifier: MIT
// The app's own question dialog (Task 12): what it asks is what the native box asked, with Electron's defaults filled
// in, and its keys answer as the native box's do. The page (src/question/question.ts) and main
// (main/question-overlay.ts) both use these rules.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { accessKeyOf, questionKey, questionOf } from '../src/shared/question';
import { TEXT } from '../src/shared/text';

describe('the question as the dialog asks it', () => {
  it("keeps the caller's message, detail, title, buttons, default and cancel ids as they are", () => {
    const q = questionOf({ type: 'question', message: 'm', detail: 'd', title: 't', buttons: ['Save', "Don't save", 'Cancel'], defaultId: 0, cancelId: 2, noLink: true });
    expect(q).toEqual({ type: 'question', message: 'm', detail: 'd', title: 't', buttons: ['Save', "Don't save", 'Cancel'], defaultId: 0, cancelId: 2 });
    const f = questionOf({ type: 'question', message: 'm', buttons: ['Allow', 'Keep closed'], defaultId: 1, cancelId: 1 });
    expect([f.defaultId, f.cancelId, f.detail, f.title]).toEqual([1, 1, undefined, undefined]);
  });

  it("fills in Electron's defaults: one OK button for none, the first button as default, the cancel id by its rule", () => {
    // A box with no buttons shows one OK on Windows, answering 0.
    expect(questionOf({ type: 'error', message: 'x' })).toMatchObject({ buttons: [TEXT.buttons.ok], defaultId: 0, cancelId: 0 });
    expect(questionOf({ message: 'x', buttons: [] })).toMatchObject({ type: 'none', buttons: [TEXT.buttons.ok] });
    // One button, no ids: both 0.
    expect(questionOf({ message: 'x', buttons: ['Close'] })).toMatchObject({ defaultId: 0, cancelId: 0 });
    // No cancel id: the first button called Cancel or No, any case; else 1 when the default is 0, else 0.
    expect(questionOf({ message: 'x', buttons: ['Yes', 'no', 'cancel'] }).cancelId).toBe(1);
    expect(questionOf({ message: 'x', buttons: ['A', 'B', 'CANCEL'] }).cancelId).toBe(2);
    expect(questionOf({ message: 'x', buttons: ['A', 'B'], defaultId: 0 }).cancelId).toBe(1);
    expect(questionOf({ message: 'x', buttons: ['A', 'B'], defaultId: 1 }).cancelId).toBe(0);
    expect(questionOf({ message: 'x', buttons: ['A', 'B'] }).cancelId).toBe(0);
    // A default id outside the buttons: the first button has the focus, as Windows does.
    expect(questionOf({ message: 'x', buttons: ['A', 'B'], defaultId: 5, cancelId: 1 }).defaultId).toBe(0);
  });
});

describe('access keys', () => {
  it('an & marks the next letter as the access key, && is an &, and a label without one has none', () => {
    expect(accessKeyOf('Save')).toEqual({ text: 'Save', at: -1, key: null });
    expect(accessKeyOf('&Save')).toEqual({ text: 'Save', at: 0, key: 's' });
    expect(accessKeyOf("Do&n't save")).toEqual({ text: "Don't save", at: 2, key: 'n' });
    expect(accessKeyOf('Fish && &Chips')).toEqual({ text: 'Fish & Chips', at: 7, key: 'c' });
    expect(accessKeyOf('A&')).toEqual({ text: 'A', at: -1, key: null });
  });
});

describe("the dialog's keys", () => {
  const q = { buttons: ['&Save', "Don't save", 'Cancel'], defaultId: 0, cancelId: 2 };
  const key = (k: string, mods: Partial<{ altKey: boolean; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }> = {}) => ({ key: k, altKey: false, ctrlKey: false, metaKey: false, shiftKey: false, ...mods });

  it('Esc answers the cancel button, Enter the focused one (the default until the focus moves)', () => {
    expect(questionKey(key('Escape'), q, 0)).toEqual({ pick: 2 });
    expect(questionKey(key('Enter'), q, 0)).toEqual({ pick: 0 });
    expect(questionKey(key('Enter'), q, 1)).toEqual({ pick: 1 });
    // No button focused (the page itself had the focus): Enter answers the default.
    expect(questionKey(key('Enter'), q, -1)).toEqual({ pick: 0 });
    expect(questionKey(key('Enter'), { ...q, defaultId: 1 }, -1)).toEqual({ pick: 1 });
  });

  it('Tab and Shift+Tab move between the buttons and wrap round, never leaving them; the arrows move too', () => {
    expect(questionKey(key('Tab'), q, 0)).toEqual({ focus: 1 });
    expect(questionKey(key('Tab'), q, 2)).toEqual({ focus: 0 });
    expect(questionKey(key('Tab', { shiftKey: true }), q, 0)).toEqual({ focus: 2 });
    expect(questionKey(key('Tab'), q, -1)).toEqual({ focus: 0 });
    expect(questionKey(key('ArrowRight'), q, 1)).toEqual({ focus: 2 });
    expect(questionKey(key('ArrowLeft'), q, 0)).toEqual({ focus: 2 });
  });

  it('an access key answers its button, with or without Alt; other letters and Ctrl keys do nothing', () => {
    expect(questionKey(key('s'), q, 1)).toEqual({ pick: 0 });
    expect(questionKey(key('S', { altKey: true }), q, 1)).toEqual({ pick: 0 });
    expect(questionKey(key('d'), q, 0)).toBeNull();
    expect(questionKey(key('s', { ctrlKey: true }), q, 0)).toBeNull();
    // The app's own labels have no &: no letter answers, as with the native box today.
    const plain = { buttons: [TEXT.buttons.save, TEXT.buttons.dontSave, TEXT.buttons.cancel], defaultId: 0, cancelId: 2 };
    for (const k of ['s', 'd', 'c', 'n']) expect(questionKey(key(k), plain, 0)).toBeNull();
  });

  it("a held key's repeats do nothing: the Enter or Esc that raised the question doesn't answer it", () => {
    for (const k of ['Enter', 'Escape', 's', 'Tab']) expect(questionKey({ ...key(k), repeat: true }, q, 0), k).toBeNull();
  });

  it('Space is left to the focused button, which presses it as a click', () => {
    expect(questionKey(key(' '), q, 1)).toBeNull();
  });
});

describe('the page', () => {
  const read = (rel: string): string => readFileSync(fileURLToPath(new URL(`../${rel}`, import.meta.url)), 'utf8');

  it('is an alertdialog labelled by its message and described by its detail, and the renderer build makes it', () => {
    const page = read('question.html');
    const dialog = /<section[^>]*id="question"[^>]*>/.exec(page)?.[0] ?? '';
    expect(dialog).toMatch(/role="alertdialog"/);
    expect(dialog).toMatch(/aria-modal="true"/);
    expect(dialog).toMatch(/aria-labelledby="message"/);
    expect(dialog).toMatch(/aria-describedby="detail"/);
    expect(page).toMatch(/id="message"/);
    expect(page).toMatch(/id="detail"/);
    expect(read('vite.renderer.config.ts')).toMatch(/question: at\('question\.html'\)/);
  });
});
