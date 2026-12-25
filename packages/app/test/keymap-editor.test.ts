// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import {
  accepts,
  asRowGesture,
  cautionText,
  chordFromKey,
  chordFromPointer,
  chordFromWheel,
  clashText,
  editorRows,
  refusal,
  resetAll,
  resetOne,
  setChord,
} from '../src/prefs/keymap-editor';
import { chordText, effectiveKeymap, FIELD_CHORDS, KEYMAP, type KeyOverride } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';

const row = (a: string, context?: string) =>
  editorRows(KEYMAP, [], '')
    .flatMap((g) => g.rows)
    .find((r) => r.action === a && (context === undefined || r.context === context))!;

describe('the keymap editor', () => {
  it('editorRows groups by context and filters by label or key', () => {
    const found = (q: string) => editorRows(KEYMAP, [], q).flatMap((x) => x.rows.map((r) => r.action));
    expect(found(TEXT.actions['file.save'])).toContain('file.save');
    expect(found(chordText({ code: 'KeyZ', ctrl: true }).toLowerCase())).toContain('edit.undo');
  });

  // The filter matches English words.
  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('a word typed into the filter finds every row with it', () => {
    const g = editorRows(KEYMAP, [], 'save');
    expect(g.flatMap((x) => x.rows.map((r) => r.action))).toEqual(['file.save', 'file.saveAs', 'file.saveToLibrary', 'view.saveImage', 'interior.saveRoom', 'uv.saveLayout']);
    // Object mode's Paste of parts (plan E2 Task 9), then the text fields' own.
    expect(editorRows(KEYMAP, [], 'paste').flatMap((x) => x.rows.map((r) => [r.context, r.label]))).toEqual([['object', TEXT.actions['object.paste']], ['object', TEXT.actions['object.pastePlain']], ['field', TEXT.prefs.field.paste]]);
  });

  it('the groups come in the order Window, Object mode, Edit mode, Loft, Transform, Tool menu, then the text fields, read-only', () => {
    const g = editorRows(KEYMAP, [], '');
    expect(g.map((x) => x.title)).toEqual([...Object.values(TEXT.prefs.contexts)]);
    const field = g.at(-1)!;
    expect(field.context).toBe('field');
    expect(field.rows.map((r) => r.chords)).toEqual(FIELD_CHORDS.chords.map((c) => [c]));
    expect(field.rows.every((r) => r.fixed === FIELD_CHORDS.fixed)).toBe(true);
    // The filter drops a group with no row left, and matches the words case-insensitively
    expect(editorRows(KEYMAP, [], TEXT.actions['view.frameAll'].toUpperCase()).map((x) => x.title)).toEqual([TEXT.prefs.contexts.window]);
  });

  it("a row shows the user's chords, says it changed, and keeps the fixed rows' reason and the zoom rows' note", () => {
    const o: KeyOverride[] = [{ action: 'file.save', context: 'window', chords: [{ code: 'F2' }] }];
    const save = editorRows(KEYMAP, o, '').flatMap((g) => g.rows).find((r) => r.action === 'file.save')!;
    expect(save).toMatchObject({ label: TEXT.actions['file.save'], chords: [{ code: 'F2' }], changed: true, input: 'key' });
    expect(row('file.save').changed).toBe(false);
    expect(row('select.add').fixed).toBe(TEXT.keys.fixed.selectButton);
    expect(row('nav.zoomIn').note).toBe(TEXT.prefs.wheelNote);
    expect(row('nav.zoomOut').note).toBe(TEXT.prefs.wheelNote);
    expect(row('file.save').note).toBeUndefined();
    // An override of a fixed row is kept in the file but changes nothing here
    const typed = editorRows(KEYMAP, [{ action: 'transform.typed', context: 'transform', chords: [] }], '').flatMap((g) => g.rows).find((r) => r.action === 'transform.typed')!;
    expect(typed.changed).toBe(false);
    expect(typed.chords.length).toBeGreaterThan(0);
  });

  it('a modifier alone is no chord; Cmd counts as Ctrl on a Mac', () => {
    expect(chordFromKey({ code: 'ShiftLeft', ctrlKey: false, shiftKey: true, altKey: false, metaKey: false }, false)).toBeNull();
    expect(chordFromKey({ code: 'KeyK', ctrlKey: false, shiftKey: false, altKey: false, metaKey: true }, true)).toEqual({ code: 'KeyK', ctrl: true });
    expect(chordFromKey({ code: 'KeyK', ctrlKey: true, shiftKey: true, altKey: true, metaKey: false }, false)).toEqual({ code: 'KeyK', ctrl: true, shift: true, alt: true });
    expect(chordFromKey({ code: 'F2', ctrlKey: false, shiftKey: false, altKey: false, metaKey: false }, false)).toEqual({ code: 'F2' });
    for (const code of ['ControlLeft', 'AltRight', 'MetaLeft', 'ShiftRight']) expect(chordFromKey({ code, ctrlKey: false, shiftKey: false, altKey: false, metaKey: false }, false), code).toBeNull();
  });

  it('a press over the capture field is its button with the gesture and modifiers', () => {
    expect(chordFromPointer({ button: 2, ctrlKey: false, shiftKey: false, altKey: false, metaKey: false }, 'click', false)).toEqual({ code: 'Mouse2', gesture: 'click' });
    expect(chordFromPointer({ button: 3, ctrlKey: false, shiftKey: true, altKey: false, metaKey: false }, 'drag', false)).toEqual({ code: 'Mouse3', shift: true, gesture: 'drag' });
    expect(chordFromPointer({ button: 0, ctrlKey: false, shiftKey: false, altKey: false, metaKey: true }, 'click', true)).toEqual({ code: 'Mouse0', ctrl: true, gesture: 'click' });
  });

  it('setChord to the default drops the override; removing the last chord leaves the action with none', () => {
    const o = setChord([], KEYMAP, { action: 'file.save', context: 'window', index: 0 }, { code: 'F2' });
    expect(setChord(o, KEYMAP, { action: 'file.save', context: 'window', index: 0 }, { code: 'KeyS', ctrl: true })).toEqual([]);
    expect(setChord([], KEYMAP, { action: 'object.delete', context: 'object', index: 1 }, null)).toEqual([{ action: 'object.delete', context: 'object', chords: [{ code: 'KeyX' }] }]);
  });

  it('setChord adds past the end, keeps entries it does not know in their places, and leaves fixed rows alone', () => {
    const later: KeyOverride = { action: 'later.thing', context: 'window', chords: [{ code: 'F9' }] };
    const o = setChord([later], KEYMAP, { action: 'file.save', context: 'window', index: 5 }, { code: 'F2' });
    expect(o).toEqual([later, { action: 'file.save', context: 'window', chords: [{ code: 'KeyS', ctrl: true }, { code: 'F2' }] }]);
    // The same chord twice in a row is kept once
    expect(setChord(o, KEYMAP, { action: 'file.save', context: 'window', index: 9 }, { code: 'F2' })).toEqual(o);
    // Removing it again gives the default back, so the entry goes
    expect(setChord(o, KEYMAP, { action: 'file.save', context: 'window', index: 1 }, null)).toEqual([later]);
    expect(setChord([later], KEYMAP, { action: 'transform.typed', context: 'transform', index: 0 }, { code: 'KeyQ' })).toEqual([later]);
    // Every chord of an action taken off: it keeps an entry with none
    const none = setChord(setChord([], KEYMAP, { action: 'file.save', context: 'window', index: 0 }, null), KEYMAP, { action: 'file.save', context: 'window', index: 0 }, null);
    expect(none).toEqual([{ action: 'file.save', context: 'window', chords: [] }]);
  });

  it('Reset takes one row back to its default; Reset All keeps only the entries this version does not know', () => {
    const later: KeyOverride = { action: 'later.thing', context: 'window', chords: [] };
    const o: KeyOverride[] = [
      { action: 'file.save', context: 'window', chords: [{ code: 'F2' }] },
      later,
      { action: 'view.front', context: 'object', chords: [{ code: 'KeyQ' }] },
    ];
    expect(resetOne(o, 'file.save', 'window')).toEqual([later, o[2]]);
    expect(resetOne(o, 'view.front', 'window')).toEqual(o);
    expect(resetAll(o, KEYMAP)).toEqual([later]);
  });

  it('a row takes only its kind of input', () => {
    expect(accepts(row('view.frameAll'), { code: 'Mouse3', gesture: 'click' })).toBe(false);
    expect(accepts(row('nav.orbit'), { code: 'KeyO' })).toBe(false);
    expect(accepts(row('nav.zoomIn'), { code: 'WheelDown' })).toBe(true);
    expect(accepts(row('nav.zoomIn'), { code: 'Equal', ctrl: true })).toBe(true);
    expect(accepts(row('nav.zoomIn'), { code: 'Mouse1', gesture: 'click' })).toBe(false);
    expect(accepts(row('nav.orbit'), { code: 'Mouse3', gesture: 'drag' })).toBe(true);
    expect(accepts(row('view.frameAll'), { code: 'WheelUp' })).toBe(false);
  });

  it('refusal says what a row takes, and a tool menu row takes a plain key only', () => {
    expect(refusal(row('view.frameAll'), { code: 'Mouse3', gesture: 'click' })).toBe(TEXT.prefs.takes(TEXT.actions['view.frameAll'], TEXT.prefs.kinds.key));
    expect(refusal(row('nav.orbit'), { code: 'KeyO' })).toBe(TEXT.prefs.takes(TEXT.actions['nav.orbit'], TEXT.prefs.kinds.button));
    expect(refusal(row('nav.zoomIn'), { code: 'Mouse1', gesture: 'click' })).toBe(TEXT.prefs.takes(TEXT.actions['nav.zoomIn'], TEXT.prefs.kinds.keyOrWheel));
    expect(refusal(row('tool.move'), { code: 'KeyG', shift: true })).toBe(TEXT.prefs.plainOnly(TEXT.actions['tool.move']));
    expect(refusal(row('tool.move'), { code: 'KeyQ' })).toBeNull();
    expect(refusal(row('file.save'), { code: 'F2' })).toBeNull();
  });

  it('chordFromWheel captures a wheel turn by direction, and no turn is no chord', () => {
    const w = (deltaY: number) => chordFromWheel({ deltaY, ctrlKey: false, shiftKey: false, altKey: false, metaKey: false }, false);
    expect(w(-120)).toEqual({ code: 'WheelUp' });
    expect(w(120)).toEqual({ code: 'WheelDown' });
    expect(w(0)).toBeNull();
    expect(chordFromWheel({ deltaY: 3, ctrlKey: true, shiftKey: false, altKey: false, metaKey: false }, false)).toEqual({ code: 'WheelDown', ctrl: true });
  });

  it('moving the select button onto Right-click shows the clash with the context menu', () => {
    expect(clashText(KEYMAP, 'select.click', 'window', { code: 'Mouse2', gesture: 'click' })).toBe(TEXT.prefs.alsoBound(TEXT.actions['view.contextMenu'], TEXT.prefs.contexts.window));
  });

  it('clashText names the other action in the same or an overlapping context', () => {
    expect(clashText(KEYMAP, 'select.similar', 'edit', { code: 'KeyS', ctrl: true })).toBe(TEXT.prefs.alsoBound(TEXT.actions['file.save'], TEXT.prefs.contexts.window));
    expect(clashText(KEYMAP, 'tool.select', 'toolMenu', { code: 'KeyG' })).toBe(TEXT.prefs.alsoBound(TEXT.actions['tool.move'], TEXT.prefs.contexts.toolMenu));
    expect(clashText(KEYMAP, 'loft.remove', 'loft', { code: 'KeyG' })).toBeNull();
  });

  it("clashText names the typed keys' fixed row for a transform key, skips the row's own action, and reads the user's keymap", () => {
    expect(clashText(KEYMAP, 'transform.axisX', 'transform', { code: 'Digit1' })).toBe(TEXT.prefs.alsoBound(TEXT.actions['transform.typed'], TEXT.prefs.contexts.transform));
    // Enter and Esc confirm and cancel with any modifier held, so Shift+Enter is theirs too
    expect(clashText(KEYMAP, 'transform.axisX', 'transform', { code: 'Enter', shift: true })).toBe(TEXT.prefs.alsoBound(TEXT.actions['transform.confirm'], TEXT.prefs.contexts.transform));
    // The front view's own two rows don't clash with each other
    expect(clashText(KEYMAP, 'view.front', 'object', { code: 'Numpad1' })).toBeNull();
    expect(clashText(KEYMAP, 'file.save', 'window', { code: 'KeyS', ctrl: true })).toBeNull();
    const moved = effectiveKeymap([{ action: 'file.save', context: 'window', chords: [{ code: 'F2' }] }]);
    expect(clashText(moved, 'select.similar', 'edit', { code: 'KeyS', ctrl: true })).toBeNull();
    expect(clashText(moved, 'help.keys', 'window', { code: 'F2' })).toBe(TEXT.prefs.alsoBound(TEXT.actions['file.save'], TEXT.prefs.contexts.window));
  });

  it('a caution under the select button on the right, and under a Ctrl+Alt chord', () => {
    expect(cautionText('select.click', { code: 'Mouse2', gesture: 'click' })).toBe(TEXT.prefs.rightSelect);
    expect(cautionText('select.click', { code: 'Mouse0', gesture: 'click' })).toBeNull();
    expect(cautionText('file.save', { code: 'KeyQ', ctrl: true, alt: true })).toBe(TEXT.prefs.altGr);
    expect(cautionText('file.save', { code: 'F5', ctrl: true, alt: true })).toBeNull();
    expect(cautionText('file.save', { code: 'KeyQ', ctrl: true })).toBeNull();
  });
});

describe('door builder Task 9: the Walk group, and a double press captured for Stand here', () => {
  it('the walk rows are a group of their own, after the tool menu; a click captured on Stand here is its double press', () => {
    const groups = editorRows(KEYMAP, [], '');
    const at = groups.findIndex((g) => g.context === 'walk');
    expect(at).toBe(groups.findIndex((g) => g.context === 'toolMenu') + 1);
    expect(groups[at]!.title).toBe(TEXT.prefs.contexts.walk);
    expect(groups[at]!.rows.map((r) => r.action)).toEqual(['walk.forward', 'walk.back', 'walk.left', 'walk.right', 'walk.up', 'walk.down', 'walk.fast', 'walk.keep', 'walk.cancel']);
    const stand = KEYMAP.find((b) => b.action === 'view.standHere');
    expect(asRowGesture(stand, { code: 'Mouse1', shift: true, gesture: 'click' })).toEqual({ code: 'Mouse1', shift: true, gesture: 'double' });
    expect(asRowGesture(stand, { code: 'Mouse1', gesture: 'drag' })).toEqual({ code: 'Mouse1', gesture: 'drag' });
    // Any other row keeps the click.
    expect(asRowGesture(KEYMAP.find((b) => b.action === 'cursor.place'), { code: 'Mouse1', gesture: 'click' })).toEqual({ code: 'Mouse1', gesture: 'click' });
  });
});
