// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { keyForMain, MAIN_KEYS, menuTemplate } from '../src/main/menu';
import { EMPTY_WINDOW_ACTIONS, emptyWindowKey } from '../src/main/empty-window';
import { MAIN_ACTIONS } from '../src/shared/ipc';
import type { MenuItemConstructorOptions } from 'electron';
import {
  ACTION_IDS, acceleratorOf, actionFor, chordText, clashes, ctrlHeld, effectiveKeymap, FIELD_CHORDS, HULL_TOOL_KEYS, hullToolKey, KEYMAP, keysText,
  menuAccelerator, shownOf, typedOf, withKeys, chordKind, type ActionId, type Binding, type Chord, type KeyContext,
  keymapOf,
} from '../src/shared/keys';
import { ADD_ENTRIES } from '../src/shared/add-menu';
import { HULL_TOOL_LIST } from '../src/shared/hull-tool-list';
import { menuEntries } from '../src/shared/model-menus';
import { TEXT } from '../src/shared/text';
import { searchEntries } from '../src/renderer/actions/search';
import { offered } from '../src/shared/detail-tools';
import { VIEW_PIE } from '../src/renderer/actions/view-pie';
import { DISPLAY_TOGGLES } from '../src/renderer/model/model-workspace';
import { keyGroups } from '../src/renderer/workspaces';
import * as api from '@drydock-soh/core/api';
import { FEET_PER_METER } from '../src/shared/grid-snap';
import { registryFor } from './helpers/registry-for';
import { ActionRegistry, keyContexts, runsFromField } from '../src/renderer/actions/registry';
import { doorSelection, registerDoorActions } from '../src/renderer/model/door-selection';
import { DOOR_ENTRIES } from '../src/shared/door-menu';
import { NO_PROPS, propMenuState } from '../src/shared/prop-menu';
import { registerLibraryActions, registerPropActions } from '../src/renderer/props/prop-actions';
import { registerClipActions } from '../src/renderer/actions/clip-actions';
import { registerAddActions } from '../src/renderer/model/model-workspace';

/** The contexts the page asks in: object mode's keys then the window's, edit mode's then the window's, or a transform's. */
const OBJECT: KeyContext[] = ['object', 'window'];
const EDIT: KeyContext[] = ['edit', 'window'];
const TRANSFORM: KeyContext[] = ['transform'];
/** The action a press does in the default keymap, asked as object mode asks unless `contexts` says otherwise. */
const act = (e: { code: string; ctrl: boolean; shift: boolean; alt: boolean }, contexts: readonly KeyContext[] = OBJECT) => actionFor(e, contexts, KEYMAP);
/** A plain key press as Electron's before-input-event gives it: no modifier, not repeated. */
const KEY_DOWN = { type: 'keyDown', code: '', control: false, meta: false, shift: false, alt: false, isAutoRepeat: false };

/** The MenuOptions the menu cases build on. */
/** For checks of the English words themselves: they read the real texts only. */
const OTHER_WORDS = Boolean(process.env.DRYDOCK_OTHER_WORDS);
const esc = (): string => chordText({ code: 'Escape' });

const MENU_OPTS = {
  platform: 'win32',
  dev: false,
  command: () => undefined,
  keymap: KEYMAP,
  clip: false,
} satisfies Parameters<typeof menuTemplate>[0];

const k = (code: string, m: { ctrl?: boolean; shift?: boolean; alt?: boolean } = {}) => ({
  code,
  ctrl: m.ctrl ?? false,
  shift: m.shift ?? false,
  alt: m.alt ?? false,
});

/** Whether keyForMain answers `action` for one of its default chords. */
function MAIN_KEYS_OF(action: ActionId): boolean {
  const row = KEYMAP.find((b) => b.action === action)!;
  const chord = row.chords[0]!;
  return keyForMain({ ...KEY_DOWN, code: chord.code, control: chord.ctrl === true, shift: chord.shift === true, alt: chord.alt === true }, 'win32', KEYMAP) === action;
}

describe('keys', () => {
  it('chordText reads a chord the way F1 and menus show it', () => {
    expect(chordText({ code: 'KeyS', ctrl: true, shift: true })).toBe([TEXT.keys.ctrl, TEXT.keys.shift, 'S'].join('+'));
    expect(chordText({ code: 'Numpad1' })).toBe(TEXT.keys.numpad('1'));
    expect(chordText({ code: 'NumpadDecimal' })).toBe(TEXT.keys.numpad('.'));
    expect(acceleratorOf({ code: 'KeyS', ctrl: true })).toBe('CmdOrCtrl+S');
    expect(acceleratorOf({ code: 'Numpad7' })).toBe('num7');
    // Every key the plan binds has its words and its menu form; a code with none reads as itself (pre-flight F3).
    expect(chordText({ code: 'NumpadDivide', alt: true })).toBe(`${TEXT.keys.alt}+${TEXT.keys.numpad('/')}`);
    expect(acceleratorOf({ code: 'NumpadDivide' })).toBe('numdiv');
    expect([chordText({ code: 'Comma' }), chordText({ code: 'Space', shift: true }), chordText({ code: 'F3' }), chordText({ code: 'Slash' })]).toEqual([',', `${TEXT.keys.shift}+${TEXT.keys.named.space}`, 'F3', '/']);
    expect([acceleratorOf({ code: 'Comma' }), acceleratorOf({ code: 'Space', shift: true }), acceleratorOf({ code: 'Delete', alt: true })]).toEqual([',', 'Shift+Space', 'Alt+Delete']);
    expect([chordText({ code: 'Period' }), chordText({ code: 'Home' }), chordText({ code: 'Delete' }), chordText({ code: 'Tab' }), chordText({ code: 'F1' }), chordText({ code: 'Digit1' })]).toEqual(['.', TEXT.keys.named.home, TEXT.keys.named.delete, TEXT.keys.named.tab, 'F1', '1']);
    expect(chordText({ code: 'IntlBackslash' })).toBe('IntlBackslash');
    // A held modifier reads as itself once, not as its code (review M1).
    expect(chordText({ code: 'ControlLeft', ctrl: true })).toBe(TEXT.keys.ctrl);
    expect(chordText({ code: 'ShiftRight', shift: true })).toBe(TEXT.keys.shift);
    expect(chordText({ code: 'AltLeft', ctrl: true })).toBe(`${TEXT.keys.ctrl}+${TEXT.keys.alt}`);
    expect(keysText(KEYMAP.find((b) => b.action === 'transform.snap')!)).toBe(TEXT.keys.ctrl);
    expect(acceleratorOf({ code: 'Mouse3', gesture: 'click' })).toBeUndefined();
    // Mouse buttons and the wheel (Task 3).
    const m = TEXT.keys.mouse;
    const [left, middle, right, four] = m.buttons;
    expect([
      chordText({ code: 'Mouse0', gesture: 'click' }), chordText({ code: 'Mouse1', gesture: 'drag' }), chordText({ code: 'Mouse2', shift: true, gesture: 'drag' }),
      chordText({ code: 'Mouse3', gesture: 'click' }), chordText({ code: 'WheelUp' }), chordText({ code: 'WheelDown' }), chordText({ code: 'Mouse0', alt: true, gesture: 'click' }),
    ]).toEqual([`${left}-${m.click}`, `${middle}-${m.drag}`, `${TEXT.keys.shift}+${right}-${m.drag}`, `${four}-${m.click}`, m.wheelUp, m.wheelDown, `${TEXT.keys.alt}+${left}-${m.click}`]);
    expect(acceleratorOf({ code: 'WheelUp' })).toBeUndefined();
  });

  it("an override replaces one action's chords in one context, and F1, the menu and the hull keys follow", () => {
    const km = effectiveKeymap([{ action: 'file.save', context: 'window', chords: [{ code: 'F2' }] }]);
    expect(actionFor({ code: 'F2', ctrl: false, shift: false, alt: false }, ['object', 'window'], km)).toBe('file.save');
    expect(actionFor({ code: 'KeyS', ctrl: true, shift: false, alt: false }, ['object', 'window'], km)).toBeNull();
    expect(shownOf(km.find((b) => b.action === 'file.save')!)).toContain('F2');
    const file = menuTemplate({ ...MENU_OPTS, keymap: km }).find((m) => m.label === TEXT.menu.file)!;
    expect((file.submenu as MenuItemConstructorOptions[]).find((i) => i.label === TEXT.menu.save)!.accelerator).toBe('F2');
    const r = effectiveKeymap([{ action: 'tool.loopCut', context: 'edit', chords: [{ code: 'KeyK' }] }]);
    expect(hullToolKey('loopCut', r)).toEqual({ accelerator: 'K', shown: 'K' });
    // The two rows of view.front stay apart: an override of the object-mode row leaves the numpad's.
    const front = effectiveKeymap([{ action: 'view.front', context: 'object', chords: [{ code: 'KeyQ' }] }]);
    expect(front.filter((b) => b.action === 'view.front').map((b) => b.chords.map((c) => c.code))).toEqual([['Numpad1'], ['KeyQ']]);
  });

  it("a way that names a key names it through the keymap: F1's line follows a rebinding (review I1)", () => {
    const hull = (km: readonly Binding[]) => shownOf(km.find((b) => b.action === 'tool.hull')!, undefined, km);
    // The key in brackets at the line's end, in whichever brackets the words use.
    const bracketed = (key: string) => new RegExp(`[(（]${key.replace(/[+]/g, '\\+')}[)）]$`);
    expect(hull(KEYMAP)).toMatch(bracketed(chordText({ code: 'Space', shift: true })));
    expect(hull(effectiveKeymap([{ action: 'tool.menu', context: 'window', chords: [{ code: 'Space', ctrl: true }] }]))).toMatch(bracketed(chordText({ code: 'Space', ctrl: true })));
    // With the tool menu and the right-click menu unbound, the line still reads as words, never "in no key" (Task 1 N3)
    const none = hull(effectiveKeymap([{ action: 'tool.menu', context: 'window', chords: [] }, { action: 'view.contextMenu', context: 'window', chords: [] }]));
    expect(none).toMatch(bracketed(TEXT.keys.none));
    expect(none).not.toMatch(new RegExp(`\\b(?:in|by) ${TEXT.keys.none}`));
    for (const b of KEYMAP) expect(b.way ?? '', b.action).not.toMatch(/\b(?:Ctrl|Shift|Alt)\+(?:Space|[A-Z0-9]\b)/);
  });

  it("the menu shows an action's key from its first row that has one: Front keeps 1 when Numpad 1 is unbound (review M2)", () => {
    const km = effectiveKeymap([{ action: 'view.front', context: 'window', chords: [] }]);
    const view = menuTemplate({ ...MENU_OPTS, keymap: km }).find((m) => m.label === TEXT.menu.view)!;
    const from = (view.submenu as MenuItemConstructorOptions[]).find((i) => i.label === TEXT.menu.viewFrom)!.submenu as MenuItemConstructorOptions[];
    expect(from.find((i) => i.label === TEXT.menu.front)!.accelerator).toBe('1');
  });

  it('an unbound action reads "no key" and keeps its way', () => {
    const km = effectiveKeymap([{ action: 'object.delete', context: 'object', chords: [] }]);
    expect(shownOf(km.find((b) => b.action === 'object.delete')!)).toBe(`${TEXT.keymap['object.delete'].way}${TEXT.keys.orWay}${TEXT.keys.none}`);
  });

  it('overrides for unknown actions or contexts, and for fixed rows, change nothing', () => {
    expect(effectiveKeymap([{ action: 'later.thing', context: 'window', chords: [{ code: 'KeyQ' }] }])).toEqual(KEYMAP);
    expect(effectiveKeymap([{ action: 'file.save', context: 'edit', chords: [{ code: 'KeyQ' }] }])).toEqual(KEYMAP);
    const fixedRow: Binding = { ...KEYMAP[0]!, fixed: 'test' };
    expect(effectiveKeymap([{ action: fixedRow.action, context: fixedRow.context, chords: [{ code: 'KeyQ' }] }], [fixedRow])).toEqual([fixedRow]);
  });

  it('a row that never had a key reads its way alone; the menu shows the first key a chord list has', () => {
    expect(shownOf(KEYMAP.find((b) => b.action === 'object.unlink')!)).toBe(`${TEXT.menu.object} › ${TEXT.menu.objectUnlink}`);
    expect(menuAccelerator({ ...KEYMAP.find((b) => b.action === 'file.save')!, chords: [{ code: 'Mouse3', gesture: 'click' }, { code: 'F2' }] })).toBe('F2');
  });

  it('every row that had a mouse gesture in F1 still has a line there', () => {
    for (const b of KEYMAP) expect(shownOf(b), b.action).not.toMatch(new RegExp(`^(?:${TEXT.keys.none})?$`));
  });

  it('clashes: same context, or window against a mode; the layers never clash with what is under them', () => {
    expect(clashes(effectiveKeymap([{ action: 'select.similar', context: 'edit', chords: [{ code: 'KeyS', ctrl: true }] }]))).toEqual([expect.stringContaining('file.save and select.similar')]);
    expect(clashes(KEYMAP)).toEqual([]);
  });

  it('Ctrl+Page Down is next tab and Ctrl+Page Up previous, beside Ctrl+Tab and Ctrl+Shift+Tab; plain Page Up and Down stay Floor Up and Down', () => {
    const main = (code: string, m: { control?: boolean; shift?: boolean } = {}) => keyForMain({ ...KEY_DOWN, code, control: m.control === true, shift: m.shift === true }, 'win32', KEYMAP);
    expect(main('PageDown', { control: true })).toBe('tab.next');
    expect(main('PageUp', { control: true })).toBe('tab.previous');
    expect(main('Tab', { control: true })).toBe('tab.next');
    expect(main('Tab', { control: true, shift: true })).toBe('tab.previous');
    expect(main('PageUp')).toBeNull();
    expect(act(k('PageUp'))).toBe('floor.up');
    expect(act(k('PageDown'))).toBe('floor.down');
  });

  it('the default keymap has no clash on Ctrl+Page Up or Ctrl+Page Down in any context', () => {
    expect(clashes(KEYMAP)).toEqual([]);
    for (const code of ['PageUp', 'PageDown']) {
      const holders = KEYMAP.filter((b) => b.chords.some((c) => c.code === code && c.ctrl === true && c.shift !== true && c.alt !== true));
      expect(holders.map((b) => b.action), code).toEqual([code === 'PageUp' ? 'tab.previous' : 'tab.next']);
    }
  });

  it('a settings override binding Ctrl+Page Up to Frame All shows as a clash with Previous Tab', () => {
    const map = effectiveKeymap([{ action: 'view.frameAll', context: 'window', chords: [{ code: 'PageUp', ctrl: true }] }]);
    expect(clashes(map)).toEqual([expect.stringContaining('tab.previous and view.frameAll')]);
  });

  it('the pivot rows: Transform, window-wide, no chords, reached in the header', () => {
    const row = (a: string) => KEYMAP.find((b) => b.action === a);
    for (const a of ['pivot.median', 'pivot.individual', 'pivot.cursor', 'pivot.active']) {
      expect(row(a), a).toMatchObject({ group: 'Transform', context: 'window', chords: [], input: 'key' });
      expect(row(a)!.way, a).toBe(TEXT.keymap['pivot.median'].way);
    }
    expect(clashes(KEYMAP)).toEqual([]);
  });

  it('the orientation rows: Transform, window-wide, no chords, reached in the header', () => {
    const row = (a: string) => KEYMAP.find((b) => b.action === a);
    for (const a of ['orientation.global', 'orientation.local', 'orientation.normal']) {
      expect(row(a), a).toMatchObject({ group: 'Transform', context: 'window', chords: [], input: 'key' });
      expect(row(a)!.way, a).toBe(TEXT.keymap['orientation.global'].way);
    }
    expect(clashes(KEYMAP)).toEqual([]);
  });

  it('the cursor rows clash with nothing, Shift+Right-click beside Shift+Right-drag', () => {
    // First the rows themselves (pre-flight F12: the clash check alone would pass before they exist).
    const row = (a: string) => KEYMAP.find((b) => b.action === a);
    expect(row('cursor.place')).toMatchObject({ group: 'View', context: 'window', chords: [{ code: 'Mouse2', shift: true, gesture: 'click' }], input: 'button' });
    expect(row('nav.pan')!.chords).toContainEqual({ code: 'Mouse2', shift: true, gesture: 'drag' });
    expect(row('view.cursorCenterFrame')).toMatchObject({ group: 'View', context: 'window', chords: [{ code: 'KeyC', shift: true }], input: 'key' });
    expect(row('snap.menu')).toMatchObject({ group: 'View', context: 'window', chords: [{ code: 'KeyS', shift: true }], input: 'key' });
    for (const a of ['cursor.toSelected', 'cursor.toOrigin', 'cursor.toGrid', 'selection.toCursor']) expect(row(a), a).toMatchObject({ group: 'View', context: 'window', chords: [], input: 'key' });
    expect(actionFor({ code: 'KeyC', ctrl: false, shift: true, alt: false }, ['object', 'window'], KEYMAP)).toBe('view.cursorCenterFrame');
    expect(actionFor({ code: 'KeyS', ctrl: false, shift: true, alt: false }, ['edit', 'window'], KEYMAP)).toBe('snap.menu');
    expect(clashes(KEYMAP)).toEqual([]);
    // The cursor row's way names the menus and Shift+S, the ways without a pointer (pre-flight F10).
    const way = withKeys(row('cursor.place')!.way ?? '', KEYMAP);
    expect(way).toContain(`${TEXT.menu.object} › ${TEXT.cursor.snap}`);
    expect(way).toContain(chordText({ code: 'KeyS', shift: true }));
    // View › Center Cursor and Frame All sends Shift+C's action and shows its key.
    const sent: string[] = [];
    const view = menuTemplate({ ...MENU_OPTS, command: (a) => void sent.push(a) }).find((m) => m.label === TEXT.menu.view)!.submenu as MenuItemConstructorOptions[];
    const item = view.find((i) => i.label === TEXT.cursor.centerFrame)!;
    expect(item.accelerator).toBe('Shift+C');
    (item.click as () => void)();
    expect(sent).toEqual(['view.cursorCenterFrame']);
  });

  it('withKeys puts the bound keys into text, and no what-text names a bindable key outright', () => {
    expect(withKeys('{key:transform.scale} resizes evenly', KEYMAP)).toBe('S resizes evenly');
    for (const b of KEYMAP) expect(b.what, b.action).not.toMatch(/\b(?:Ctrl|Shift|Alt)\+[A-Z0-9]|\b[A-Z] (?:Select|Move|Rotate|Scale|Measure|Loft|resizes)\b/);
  });

  it('the view keys follow Blender and core view names', () => {
    expect(act(k('Numpad1'))).toBe('view.front');
    expect(act(k('Numpad1', { ctrl: true }))).toBe('view.back');
    expect(act(k('Numpad3'))).toBe('view.right');
    expect(act(k('Numpad3', { ctrl: true }))).toBe('view.left');
    expect(act(k('Numpad7'))).toBe('view.top');
    expect(act(k('Numpad7', { ctrl: true }))).toBe('view.bottom');
    expect(act(k('Numpad5'))).toBe('view.ortho');
    expect(act(k('Home'))).toBe('view.frameAll');
    expect(act(k('Period'))).toBe('view.frameSelected');
    expect(act(k('NumpadDecimal'))).toBe('view.frameSelected');
    expect(act(k('KeyG'))).toBe('transform.move');
    expect(act(k('KeyR'))).toBe('transform.rotate');
    expect(act(k('KeyS'))).toBe('transform.scale');
    expect(act(k('F1'))).toBe('help.keys');
  });

  it("Shift+R is Repeat Last in both modes, as Blender's; a text field keeps it (it types R); Edit › Repeat Last shows the key", () => {
    expect(act(k('KeyR', { shift: true }), OBJECT)).toBe('repeat.last');
    expect(act(k('KeyR', { shift: true }), EDIT)).toBe('repeat.last');
    expect(act(k('KeyR', { shift: true }), TRANSFORM)).not.toBe('repeat.last');
    expect(KEYMAP.find((b) => b.action === 'repeat.last')).toMatchObject({ group: 'Edit', context: 'window', input: 'key' });
    expect(runsFromField('repeat.last')).toBe(false);
    expect(clashes(KEYMAP)).toEqual([]);
    const sent: string[] = [];
    const edit = menuTemplate({ ...MENU_OPTS, command: (a) => void sent.push(a) }).find((m) => m.label === TEXT.menu.edit)!.submenu as MenuItemConstructorOptions[];
    const item = edit.find((i) => i.label === TEXT.menu.repeatLast)!;
    expect(item.accelerator).toBe('Shift+R');
    (item.click as () => void)();
    expect(sent).toEqual(['repeat.last']);
  });

  it('Edit › Undo History has no key, as in Blender; its menu item sends its id and is grayed with nothing to undo or redo', () => {
    expect(KEYMAP.find((b) => b.action === 'history.list')).toMatchObject({ group: 'Edit', context: 'window', chords: [], input: 'key' });
    const sent: string[] = [];
    const itemWith = (undoLabel: string | null, redoLabel: string | null): MenuItemConstructorOptions => {
      const edit = menuTemplate({ ...MENU_OPTS, undoLabel, redoLabel, command: (a) => void sent.push(a) }).find((m) => m.label === TEXT.menu.edit)!.submenu as MenuItemConstructorOptions[];
      return edit.find((i) => i.label === TEXT.menu.undoHistory)!;
    };
    expect(itemWith(null, null).enabled).toBe(false);
    expect(itemWith(null, 'Move').enabled).toBe(true);
    const item = itemWith('Move', null);
    expect(item.enabled).toBe(true);
    expect(item.accelerator).toBeUndefined();
    (item.click as () => void)();
    expect(sent).toEqual(['history.list']);
  });

  it("Shift+D duplicates and Alt+D duplicates linked in object mode, as Blender's; Unlink is reached by the menus only", () => {
    expect(act(k('KeyD', { shift: true }), OBJECT)).toBe('object.duplicate');
    expect(act(k('KeyD', { alt: true }), OBJECT)).toBe('object.duplicateLinked');
    expect(act(k('KeyD', { shift: true }), EDIT)).toBeNull();
    expect(act(k('KeyD', { alt: true }), EDIT)).toBeNull();
    expect(KEYMAP.find((b) => b.action === 'object.unlink')).toMatchObject({ context: 'object', chords: [] });
    expect(KEYMAP.filter((b) => b.action.startsWith('object.duplicate')).map(menuAccelerator)).toEqual(['Shift+D', 'Alt+D']);
  });

  it("H hides, Shift+H hides the rest and Alt+H shows, in object mode, as Blender's; Lock is in the menus; Numpad / is local view", () => {
    expect(act(k('KeyH'), OBJECT)).toBe('object.hide');
    expect(act(k('KeyH', { shift: true }), OBJECT)).toBe('object.hideUnselected');
    expect(act(k('KeyH', { alt: true }), OBJECT)).toBe('object.showHidden');
    expect(act(k('KeyH'), EDIT)).not.toBe('object.hide');
    for (const a of ['object.lock', 'object.unlockAll'] as const) expect(KEYMAP.find((b) => b.action === a)).toMatchObject({ context: 'object', chords: [] });
    expect(act(k('NumpadDivide'), OBJECT)).toBe('view.localView');
    expect(act(k('NumpadDivide'), EDIT)).toBe('view.localView');
    expect(menuAccelerator(KEYMAP.find((b) => b.action === 'view.localView')!)).toBe('numdiv');
    expect(shownOf(KEYMAP.find((b) => b.action === 'object.lock')!)).toBe(`${TEXT.menu.object} › ${TEXT.menu.showHide} › ${TEXT.menu.lockSelected}`);
    expect(clashes(KEYMAP)).toEqual([]);
  });

  it("Shift+Z is wireframe and Alt+Z X-Ray, as Blender's, in both modes; Face Orientation has no key and is in the View menu", () => {
    for (const mode of [OBJECT, EDIT]) {
      expect(act(k('KeyZ', { shift: true }), mode)).toBe('view.wireframe');
      expect(act(k('KeyZ', { alt: true }), mode)).toBe('view.xray');
    }
    expect(KEYMAP.find((b) => b.action === 'view.faceOrientation')).toMatchObject({ context: 'window', chords: [] });
    expect(menuActions().has('view.faceOrientation')).toBe(true);
    expect(clashes(KEYMAP)).toEqual([]);
  });

  it("in edit mode H hides the picked elements, Shift+H the rest and Alt+H shows them, as Blender's; each in Mesh › Show/Hide", () => {
    expect(act(k('KeyH'), EDIT)).toBe('mesh.hide');
    expect(act(k('KeyH', { shift: true }), EDIT)).toBe('mesh.hideUnpicked');
    expect(act(k('KeyH', { alt: true }), EDIT)).toBe('mesh.showHidden');
    expect(act(k('KeyH'), OBJECT)).toBe('object.hide');
    for (const a of ['mesh.hide', 'mesh.hideUnpicked', 'mesh.showHidden'] as const) expect(KEYMAP.find((b) => b.action === a)).toMatchObject({ context: 'edit' });
    expect(shownOf(KEYMAP.find((b) => b.action === 'mesh.hide')!)).toContain(`${TEXT.menu.mesh} › ${TEXT.menu.showHide} › ${TEXT.menu.hideSelected}`);
    expect(clashes(KEYMAP)).toEqual([]);
  });

  it("the hull tools' keys in edit mode, as Blender's: Ctrl+R loop cut, I inset, Ctrl+B bevel (E is Extrude, plan E2)", () => {
    expect(act(k('KeyR', { ctrl: true }), EDIT)).toBe('tool.loopCut');
    expect(act(k('KeyE'), EDIT)).toBe('mesh.extrude');
    expect(act(k('KeyI'), EDIT)).toBe('tool.inset');
    expect(act(k('KeyB', { ctrl: true }), EDIT)).toBe('tool.bevel');
    // Not in object mode; Ctrl+I still inverts and B still draws a box
    for (const e of [k('KeyR', { ctrl: true }), k('KeyE'), k('KeyI'), k('KeyB', { ctrl: true })]) expect(act(e, OBJECT)).toBeNull();
    expect(act(k('KeyI', { ctrl: true }), EDIT)).toBe('select.invert');
    expect(act(k('KeyB'), EDIT)).toBe('select.box');
    expect(clashes(KEYMAP)).toEqual([]);
  });

  it('the number keys above the letters work as the numpad when idle, and type while transforming', () => {
    expect(act(k('Digit1'))).toBe('view.front');
    expect(act(k('Digit1', { ctrl: true }))).toBe('view.back');
    expect(act(k('Digit3'))).toBe('view.right');
    expect(act(k('Digit3', { ctrl: true }))).toBe('view.left');
    expect(act(k('Digit7'))).toBe('view.top');
    expect(act(k('Digit7', { ctrl: true }))).toBe('view.bottom');
    expect(act(k('Digit5'))).toBe('view.ortho');
    expect(act(k('Digit9'))).toBe('view.flip');
    expect(act(k('Numpad9'))).toBe('view.flip');
    expect(act(k('Digit1'), TRANSFORM)).toBe('transform.typed');
    expect(act(k('Digit9'), TRANSFORM)).toBe('transform.typed');
  });

  it('the file and edit keys', () => {
    expect(act(k('KeyN', { ctrl: true }))).toBe('file.new');
    // File › New Window is gone (a second launch opens a window): Ctrl+Shift+N runs nothing.
    expect(act(k('KeyN', { ctrl: true, shift: true }))).toBeNull();
    expect(act(k('KeyO', { ctrl: true }))).toBe('file.open');
    expect(act(k('KeyO', { ctrl: true, shift: true }))).toBe('file.openFolder');
    expect(act(k('KeyS', { ctrl: true }))).toBe('file.save');
    expect(act(k('KeyS', { ctrl: true, shift: true }))).toBe('file.saveAs');
    expect(act(k('KeyW', { ctrl: true }))).toBe('file.close');
    expect(act(k('KeyZ', { ctrl: true }))).toBe('edit.undo');
    expect(act(k('KeyZ', { ctrl: true, shift: true }))).toBe('edit.redo');
    expect(act(k('KeyY', { ctrl: true }))).toBe('edit.redo');
    // Keys no binding has, and Alt with any key, are left to the page.
    expect(act(k('KeyQ'))).toBeNull();
    expect(act(k('KeyS', { alt: true }))).toBeNull();
  });

  it('while transforming, the digits, Period and the axes type and constrain', () => {
    const t = (code: string, m?: { ctrl?: boolean; shift?: boolean }) => act(k(code, m), TRANSFORM);
    expect(t('Numpad1')).toBe('transform.typed');
    expect(t('Digit7')).toBe('transform.typed');
    expect(t('Period')).toBe('transform.typed');
    expect(t('NumpadDecimal')).toBe('transform.typed');
    expect(t('Minus')).toBe('transform.typed');
    expect(t('Backspace')).toBe('transform.typed');
    expect(t('KeyX')).toBe('transform.axisX');
    expect(t('KeyY')).toBe('transform.axisY');
    expect(t('KeyZ', { shift: true })).toBe('transform.planeZ');
    expect(t('KeyX', { shift: true })).toBe('transform.planeX');
    expect(t('ControlLeft', { ctrl: true })).toBe('transform.snap');
    expect(t('Enter')).toBe('transform.confirm');
    expect(t('NumpadEnter')).toBe('transform.confirm');
    expect(t('Escape')).toBe('transform.cancel');
    expect(['KeyG', 'KeyE', 'KeyF', 'KeyC'].map((c) => t(c))).toEqual(['slide.start', 'slide.even', 'slide.flip', 'slide.clamp']);
    expect(['PageUp', 'PageDown'].map((c) => t(c))).toEqual(['transform.reachUp', 'transform.reachDown']);
    // Idle keys are not live during a transform, and transform keys not when idle.
    expect(t('KeyS', { ctrl: true })).toBeNull();
    expect(act(k('KeyY'))).toBeNull(); // X is Delete when idle
    expect(act(k('Escape'))).toBe('tool.cancel'); // idle, Esc calls off a tool (a transform's Esc is transform.cancel)
  });

  it('no two bindings answer the same key in the same mode and context', () => {
    expect(clashes(KEYMAP)).toEqual([]);
  });

  it('clashes finds two bindings on one key in one mode, and none across modes', () => {
    const b = (action: string, code: string, mode?: 'object' | 'edit') =>
      ({ action, group: 'View', context: mode ?? 'window', what: '', chords: [{ code }], input: 'key' }) as Binding;
    expect(clashes([b('a', 'Digit1'), b('b', 'Digit1')]).length).toBe(1);
    expect(clashes([b('a', 'Digit1', 'object'), b('b', 'Digit1', 'edit')])).toEqual([]);
    // A binding for any mode meets one for a single mode; Alt and no Alt are two keys.
    expect(clashes([b('a', 'Digit1'), b('b', 'Digit1', 'edit')]).length).toBe(1);
    expect(clashes([b('a', 'KeyA'), { ...b('b', 'KeyA'), chords: [{ code: 'KeyA', alt: true }] }])).toEqual([]);
    // A right-drag and a right click share a button by design (review m16); the layers above never meet the rest.
    expect(clashes([{ ...b('a', 'Mouse2'), chords: [{ code: 'Mouse2', gesture: 'drag' }] }, { ...b('b', 'Mouse2'), chords: [{ code: 'Mouse2', gesture: 'click' }] }])).toEqual([]);
    for (const layer of ['loft', 'transform', 'toolMenu'] as const) expect(clashes([b('a', 'KeyX'), { ...b('b', 'KeyX'), context: layer }]), layer).toEqual([]);
    expect(clashes([{ ...b('a', 'KeyX'), context: 'loft' }, { ...b('b', 'KeyX'), context: 'loft' }]).length).toBe(1);
  });

  it('every action has one binding in each context it has, and only view.front and view.right have two, the Numpad first (and U three, R24); a panel\'s key is in each station\'s that has the panel', () => {
    const by = new Map<string, Binding[]>();
    for (const b of KEYMAP) by.set(b.action, [...(by.get(b.action) ?? []), b]);
    for (const [a, list] of by) {
      // The Unwrap menu's U: the UV editor's, and the view's in edit and object mode (pre-flight ruling R24).
      if (!a.startsWith('preview.panel.')) expect(list.length, a).toBe(a === 'view.front' || a === 'view.right' ? 2 : a === 'uv.unwrapMenu' ? 3 : 1);
      expect(new Set(list.map((b) => b.context)).size, a).toBe(list.length);
    }
    expect(by.get('view.front')![0]!).toMatchObject({ context: 'window', chords: [{ code: 'Numpad1' }] });
    expect(by.get('view.right')![0]!).toMatchObject({ context: 'window', chords: [{ code: 'Numpad3' }] });
    expect(by.get('view.front')![1]!).toMatchObject({ context: 'object', chords: [{ code: 'Digit1' }] });
    expect(by.get('view.right')![1]!).toMatchObject({ context: 'object', chords: [{ code: 'Digit3' }] });
    for (const b of KEYMAP) expect(shownOf(b), b.action).not.toBe('');
  });

  it("Ctrl is Cmd on a Mac and Ctrl elsewhere, for edit mode's keys as for the app's (review m-7)", () => {
    expect(ctrlHeld({ ctrlKey: true, metaKey: false }, false)).toBe(true);
    expect(ctrlHeld({ ctrlKey: false, metaKey: true }, false)).toBe(false);
    expect(ctrlHeld({ ctrlKey: false, metaKey: true }, true)).toBe(true);
    expect(ctrlHeld({ ctrlKey: true, metaKey: false }, true)).toBe(false);
  });

  it('1, 2 and 3 pick the select mode in edit mode and the view in object mode; the numpad is a view in both', () => {
    expect(act({ code: 'Digit1', ctrl: false, shift: false, alt: false }, EDIT)).toBe('select.points');
    expect(act({ code: 'Digit2', ctrl: false, shift: false, alt: false }, EDIT)).toBe('select.edges');
    expect(act({ code: 'Digit3', ctrl: false, shift: false, alt: false }, EDIT)).toBe('select.faces');
    expect(act({ code: 'Digit1', ctrl: false, shift: false, alt: false }, OBJECT)).toBe('view.front');
    expect(act({ code: 'Digit3', ctrl: false, shift: false, alt: false }, OBJECT)).toBe('view.right');
    expect(act({ code: 'Numpad1', ctrl: false, shift: false, alt: false }, EDIT)).toBe('view.front');
    expect(act({ code: 'Numpad3', ctrl: false, shift: false, alt: false }, EDIT)).toBe('view.right');
    expect(act({ code: 'Digit7', ctrl: false, shift: false, alt: false }, EDIT)).toBe('view.top');
    expect(act({ code: 'KeyA', ctrl: false, shift: false, alt: true }, EDIT)).toBe('select.none');
    expect(act({ code: 'KeyG', ctrl: false, shift: false, alt: true }, EDIT)).toBeNull();
    expect(act({ code: 'KeyA', ctrl: false, shift: false, alt: false }, EDIT)).toBe('select.all');
    expect(act({ code: 'KeyI', ctrl: true, shift: false, alt: false }, EDIT)).toBe('select.invert');
    expect(act({ code: 'Tab', ctrl: false, shift: false, alt: false }, OBJECT)).toBe('mode.toggle');
    expect(act({ code: 'Tab', ctrl: false, shift: false, alt: false }, EDIT)).toBe('mode.toggle');
    expect(act({ code: 'KeyB', ctrl: false, shift: false, alt: false }, EDIT)).toBe('select.box');
    expect(act({ code: 'KeyB', ctrl: false, shift: true, alt: false }, EDIT)).toBe('select.boxRemove');
    // Digits still type while a transform runs, in either mode.
    expect(act({ code: 'Digit1', ctrl: false, shift: false, alt: false }, TRANSFORM)).toBe('transform.typed');
    expect(KEYMAP.find((b) => b.action === 'mode.toggle')).toMatchObject({ group: 'Edit mode' });
  });

  it('Shift+G is Select Similar in edit mode and Group in object mode (alongside Ctrl+G); Shift+L is Select Linked in object mode', () => {
    expect(act({ code: 'KeyG', ctrl: false, shift: true, alt: false }, EDIT)).toBe('select.similar');
    expect(act({ code: 'KeyG', ctrl: false, shift: true, alt: false }, OBJECT)).toBe('object.group');
    expect(act({ code: 'KeyG', ctrl: true, shift: false, alt: false }, OBJECT)).toBe('object.group');
    expect(menuAccelerator(KEYMAP.find((b) => b.action === 'object.group')!)).toBe('CmdOrCtrl+G');
    expect(clashes(KEYMAP)).toEqual([]);
    expect(act({ code: 'KeyL', ctrl: false, shift: true, alt: false }, OBJECT)).toBe('select.linked');
    expect(act({ code: 'KeyL', ctrl: false, shift: true, alt: false }, EDIT)).toBeNull();
    expect(act({ code: 'KeyG', ctrl: false, shift: false, alt: false }, EDIT)).toBe('transform.move');
  });

  it("Shift+A opens the Add menu in object mode, as Blender's does, and is nothing in edit mode", () => {
    expect(act(k('KeyA', { shift: true }), OBJECT)).toBe('add.menu');
    expect(act(k('KeyA', { shift: true }), EDIT)).toBeNull();
    expect(act(k('KeyA'), OBJECT)).toBe('select.all');
    expect(KEYMAP.find((b) => b.action === 'tool.loft')?.way).toContain(TEXT.loft.tool);
  });

  it('every binding says what it does in plain words', () => {
    for (const b of KEYMAP) {
      expect(b.what.trim(), b.action).not.toBe('');
      expect(b.what, b.action).not.toMatch(/\b(silently|actually|really)\b/i);
      expect(shownOf(b), b.action).not.toMatch(/\b(silently|actually|really)\b/i);
    }
  });

  it('the menu shows accelerators without registering them, and every item sends a command', () => {
    const sent: string[] = [];
    // Built in each mode, so the Object and Mesh menus' keys are counted too.
    const template = (['object', 'edit'] as const).flatMap((mode) =>
      menuTemplate({ ...MENU_OPTS, command: (a) => sent.push(a), model: { mode, parts: 1, picked: 1, linked: false } }),
    );
    const items = template.flatMap(function all(i): typeof template {
      const sub = Array.isArray(i.submenu) ? i.submenu.flatMap(all) : [];
      return [i, ...sub];
    });
    const withAccel = items.filter((i) => i.accelerator !== undefined);
    expect(withAccel.length).toBeGreaterThan(10);
    for (const i of withAccel) expect(i.registerAccelerator, String(i.label)).toBe(false);
    // Each item that sends an action shows the first key of that action's first row that a menu can show.
    for (const i of items.filter((x) => typeof x.click === 'function' && x.role === undefined && x.type === undefined)) {
      sent.length = 0;
      (i.click as () => void)();
      const row = KEYMAP.find((b) => b.action === sent[0]);
      // "Align, Flip and Turn…" opens the UV editor's menu, where W aligns at once: it shows no key for that.
      if (sent[0] === 'uv.align') expect(i.accelerator).toBeUndefined();
      else if (row) expect(i.accelerator, sent[0]).toBe(menuAccelerator(row));
    }
    sent.length = 0;
    const save = items.find((i) => i.accelerator === 'CmdOrCtrl+S');
    (save?.click as (() => void) | undefined)?.();
    expect(sent).toEqual(['file.save']);
  });

  it('the Add menu lists the shapes, Loft and Kit Piece in object mode and is grayed whole in edit mode', () => {
    const sent: string[] = [];
    const tops = (mode: 'object' | 'edit' | null) =>
      menuTemplate({ ...MENU_OPTS, command: (a) => sent.push(a), model: mode === null ? null : { mode, parts: 0, picked: 0, linked: false } });
    const object = tops('object');
    const labels = object.map((i) => i.label);
    // The whole bar, in order.
    const m = TEXT.menu;
    expect(labels).toEqual([m.file, m.edit, m.select, m.view, m.add, m.object, m.tools, m.movingParts, m.interior, m.uv, m.help]);
    // The submenu has a line before "As Mesh (detail)", the tick under the shapes; the line is no entry.
    const addAll = object.find((i) => i.label === TEXT.menu.add)!.submenu as MenuItemConstructorOptions[];
    expect(addAll.filter((i) => i.type === 'separator').length).toBe(1);
    const add = addAll.filter((i) => i.type !== 'separator');
    expect(add.map((i) => i.label)).toEqual(ADD_ENTRIES.map((e) => TEXT.actions[e.action]));
    for (const i of add) (i.click as () => void)();
    expect(sent).toEqual(['add.box', 'add.wedge', 'add.cylinder', 'add.cone', 'add.sphere', 'add.capsule', 'add.torus', 'tool.loft', 'add.kitPiece', 'add.prop', 'add.furniture', 'add.asMesh']);
    // The tick is a checkbox that follows the state the page sends.
    const mesh = (asMesh: boolean) => (menuTemplate({ ...MENU_OPTS, command: () => undefined, model: { mode: 'object', parts: 0, picked: 0, linked: false, ...(asMesh ? { asMesh } : {}) } }).find((i) => i.label === TEXT.menu.add)!.submenu as MenuItemConstructorOptions[]).find((i) => i.label === TEXT.actions['add.asMesh'])!;
    expect(mesh(false)).toMatchObject({ type: 'checkbox', checked: false });
    expect(mesh(true)).toMatchObject({ type: 'checkbox', checked: true });
    const inEdit = (tops('edit').find((i) => i.label === TEXT.menu.add)!.submenu as MenuItemConstructorOptions[]).filter((i) => i.type !== 'separator');
    expect(inEdit.map((i) => [i.label, i.enabled])).toEqual(add.map((i) => [i.label, false]));
    expect(tops(null).map((i) => i.label)).not.toContain(TEXT.menu.add);
    // F1 names the Add menu as the way to each entry.
    for (const e of ADD_ENTRIES.filter((x) => x.action.startsWith('add.'))) expect(KEYMAP.find((b) => b.action === e.action)!.way).toContain(`${TEXT.menu.add} › `);
    expect(shownOf(KEYMAP.find((b) => b.action === 'add.menu')!)).toContain(TEXT.menu.add);
  });

  it('File › Import… sits after Open Folder, sends file.import, and F1 names it as the way', () => {
    const sent: string[] = [];
    const file = menuTemplate({ ...MENU_OPTS, command: (a) => sent.push(a) }).find((i) => i.label === TEXT.menu.file)!.submenu as MenuItemConstructorOptions[];
    const labels = file.map((i) => i.label);
    expect(labels.indexOf(TEXT.menu.import)).toBe(labels.indexOf(TEXT.menu.openFolder) + 1);
    (file.find((i) => i.label === TEXT.menu.import)!.click as () => void)();
    expect(sent).toEqual(['file.import']);
    const row = KEYMAP.find((b) => b.action === 'file.import')!;
    expect(row).toMatchObject({ group: 'File', context: 'window', chords: [], input: 'key' });
    expect(row.way).toBe(`${TEXT.menu.file} › ${TEXT.menu.import}`);
    expect(TEXT.actions['file.import']).not.toContain('…');
  });

  it('Finalize and Save to Library have menu items and words, and no default key, numpad or other', () => {
    for (const [action, label] of [['file.finalize', TEXT.menu.finalize], ['file.saveToLibrary', TEXT.menu.saveToLibrary]] as const) {
      const row = KEYMAP.find((b) => b.action === action)!;
      expect(row.chords).toEqual([]);
      expect(row.way).toBe(`${TEXT.menu.file} › ${label}`);
      expect(row.what.length).toBeGreaterThan(0);
      expect(TEXT.actions[action]).not.toContain('…');
      expect(label.endsWith('…')).toBe(true);
    }
  });

  it('File › Prop Library › Open Prop Library sits after Export, sends library.open, and F1 names it as the way', () => {
    const sent: string[] = [];
    const file = menuTemplate({ ...MENU_OPTS, command: (a) => sent.push(a) }).find((i) => i.label === TEXT.menu.file)!.submenu as MenuItemConstructorOptions[];
    const labels = file.map((i) => i.label);
    expect(labels.indexOf(TEXT.menu.propLibrary)).toBe(labels.indexOf(TEXT.menu.export) + 1);
    const sub = file.find((i) => i.label === TEXT.menu.propLibrary)!.submenu as MenuItemConstructorOptions[];
    expect(sub.map((i) => i.label)).toEqual([TEXT.actions['library.open'], TEXT.actions['library.reload'], TEXT.menu.relocateLibrary]);
    for (const i of sub) (i.click as () => void)();
    expect(sent).toEqual(['library.open', 'library.reload', 'library.relocate']);
    const row = KEYMAP.find((b) => b.action === 'library.open')!;
    expect(row).toMatchObject({ group: 'File', context: 'window', chords: [], input: 'key' });
    expect(row.way).toBe(`${TEXT.menu.file} › ${TEXT.menu.propLibrary} › ${TEXT.actions['library.open']}`);
    // F1 lists the File rows in the menu's order: Open Prop Library after Export.
    const fileRows = KEYMAP.filter((b) => b.group === 'File').map((b) => b.action);
    expect(fileRows.indexOf('library.open')).toBe(fileRows.indexOf('file.export') + 1);
    // Reload Library and Relocate Library… after it, keyless, in the window, each named by its menu way (prop library
    // plan, Task 13); Relocate's label has no ellipsis, its menu entry has one, as it asks for a file.
    expect(fileRows.slice(fileRows.indexOf('library.open') + 1, fileRows.indexOf('library.open') + 3)).toEqual(['library.reload', 'library.relocate']);
    for (const [a, shown] of [['library.reload', TEXT.actions['library.reload']], ['library.relocate', TEXT.menu.relocateLibrary]] as const) {
      expect(KEYMAP.find((b) => b.action === a), a).toMatchObject({ group: 'File', context: 'window', chords: [], input: 'key' });
      expect(KEYMAP.find((b) => b.action === a)!.way, a).toBe(`${TEXT.menu.file} › ${TEXT.menu.propLibrary} › ${shown}`);
    }
    expect(TEXT.actions['library.relocate']).not.toContain('…');
    expect(TEXT.menu.relocateLibrary).toBe(`${TEXT.actions['library.relocate']}…`);
    // Object › Prop's five, object mode's, keyless, reached by the Object menu.
    for (const a of ['prop.make', 'prop.update', 'prop.dissolve', 'prop.makeLocal', 'prop.revert'] as const) {
      expect(KEYMAP.find((b) => b.action === a), a).toMatchObject({ group: 'Edit', context: 'object', chords: [], input: 'key' });
      expect(KEYMAP.find((b) => b.action === a)!.way, a).toBe(`${TEXT.menu.object} › ${TEXT.menu.prop} › ${TEXT.actions[a]}`);
    }
  });

  it('File › Export… sits after Import, sends file.export, and F1 names it as the way', () => {
    const sent: string[] = [];
    const file = menuTemplate({ ...MENU_OPTS, command: (a) => sent.push(a) }).find((i) => i.label === TEXT.menu.file)!.submenu as MenuItemConstructorOptions[];
    const labels = file.map((i) => i.label);
    expect(labels.indexOf(TEXT.menu.export)).toBe(labels.indexOf(TEXT.menu.import) + 1);
    (file.find((i) => i.label === TEXT.menu.export)!.click as () => void)();
    expect(sent).toEqual(['file.export']);
    const row = KEYMAP.find((b) => b.action === 'file.export')!;
    expect(row).toMatchObject({ group: 'File', context: 'window', chords: [], input: 'key' });
    expect(row.way).toBe(`${TEXT.menu.file} › ${TEXT.menu.export}`);
    expect(TEXT.actions['file.export']).not.toContain('…');
  });

  // Import and Export (final review M3): the page opens them on every
  // tab, and main grays them only before the page has said its mode.
  it('File › Import… and Export… are enabled in either mode, and grayed before the page said one', () => {
    const fileOf = (model: Parameters<typeof menuTemplate>[0]['model']) =>
      menuTemplate({ ...MENU_OPTS, model }).find((i) => i.label === TEXT.menu.file)!.submenu as MenuItemConstructorOptions[];
    const enabled = (file: MenuItemConstructorOptions[]) => [TEXT.menu.import, TEXT.menu.export].map((l) => file.find((i) => i.label === l)!.enabled);
    for (const mode of ['object', 'edit'] as const) expect(enabled(fileOf({ mode, parts: 0, picked: 0, linked: false })), mode).toEqual([true, true]);
    expect(enabled(fileOf({ mode: null, parts: 0, picked: 0, linked: false }))).toEqual([false, false]);
    expect(enabled(fileOf(null))).toEqual([false, false]);
    expect(enabled(fileOf(undefined))).toEqual([false, false]);
  });

  it("the app menu shows Object or Mesh by the window's mode, and each item sends its action", () => {
    const sent: string[] = [];
    const tops = (model: Parameters<typeof menuTemplate>[0]['model']) =>
      menuTemplate({ ...MENU_OPTS, command: (a) => sent.push(a), model });
    const labels = (t: MenuItemConstructorOptions[]) => t.map((i) => i.label);
    const sub = (t: MenuItemConstructorOptions[], label: string) => t.find((i) => i.label === label)!.submenu as MenuItemConstructorOptions[];
    const none = tops({ mode: 'edit', parts: 1, picked: 0, linked: false });
    expect(labels(none).indexOf(TEXT.menu.mesh)).toBe(labels(none).indexOf(TEXT.menu.add) + 1);
    expect(labels(none)).not.toContain(TEXT.menu.object);
    const greyed = sub(none, TEXT.menu.mesh).find((i) => i.label === TEXT.menu.meshDelete)!;
    expect(greyed.enabled).toBe(false);
    expect(greyed.accelerator).toBe('X'); // its key hint stays; a native item can't show the reason
    const two = sub(tops({ mode: 'edit', parts: 1, picked: 2, linked: false }), TEXT.menu.mesh);
    // The mesh actions (Join Faces, Join Flat Faces and Show Triangles after Dissolve, Separate…, Extrude, Slide and Select More and Less from plan E2), then a separator, Show/Hide, Lines and Areas, Shading, a separator, Snap (plan E2), a separator and the Hull tools that work in edit mode
    expect(two.map((i) => i.label)).toEqual([TEXT.menu.meshDelete, TEXT.menu.meshMerge, TEXT.menu.meshDissolve, TEXT.menu.joinFaces, TEXT.menu.joinFlatFaces, TEXT.actions['mesh.showTriangles'], TEXT.menu.meshSeparate, TEXT.menu.meshExtrude, TEXT.actions['mesh.slide'], undefined, TEXT.menu.showHide, TEXT.menu.bodyShape, TEXT.menu.shading, undefined, TEXT.cursor.snap]);
    expect(two[9]!.type).toBe('separator');
    expect(two[3]!.accelerator).toBe('F');
    expect(two[6]!.accelerator).toBe('P');
    expect(two[7]!.accelerator).toBe('E');
    expect(two[8]!.accelerator).toBe('Shift+V');
    // Select More and Less are in the Select menu.
    const picking = sub(tops({ mode: 'edit', parts: 1, picked: 2, linked: false }), TEXT.menu.select);
    const moreLess = [TEXT.menu.selectMore, TEXT.menu.selectLess].map((l) => picking.find((i) => i.label === l)!);
    expect(moreLess.map((i) => i.accelerator)).toEqual(['CmdOrCtrl+numadd', 'CmdOrCtrl+numsub']);
    for (const i of [...two.slice(0, 9), ...moreLess]) {
      expect(i.enabled, String(i.label)).toBe(true);
      (i.click as () => void)();
    }
    const tools = sub(tops({ mode: 'edit', parts: 1, picked: 2, linked: false }), TEXT.menu.tools);
    const slice = tools.map((i) => i.label);
    const H = TEXT.hullTools;
    expect(slice).toEqual([H.knifeCut, H.slicePart, H.loopCut, H.pushPull, H.inset, H.bevelEdges, H.bridge, H.conformToSurface]);
    // Each tool with a key of its own shows it, as the other items do
    const keys = tools.map((i) => i.accelerator);
    expect(keys).toEqual(['K', undefined, 'CmdOrCtrl+R', undefined, 'I', 'CmdOrCtrl+B', undefined, undefined]);
    expect(tools.every((i) => i.registerAccelerator !== true)).toBe(true);
    expect(sent).toEqual(['mesh.delete', 'mesh.merge', 'mesh.dissolve', 'mesh.joinFaces', 'mesh.joinFlat', 'mesh.showTriangles', 'mesh.separate', 'mesh.extrude', 'mesh.slide', 'select.more', 'select.less']);
    const object = tops({ mode: 'object', parts: 1, picked: 0, linked: false });
    expect(labels(object)).not.toContain(TEXT.menu.mesh);
    (sub(object, TEXT.menu.object).find((i) => i.label === TEXT.menu.objectDelete)!.click as () => void)();
    expect(sent.at(-1)).toBe('object.delete');
    for (const model of [null, undefined, { mode: null, parts: 3, picked: 3, linked: false } as const]) {
      expect(labels(tops(model))).not.toContain(TEXT.menu.object);
      expect(labels(tops(model))).not.toContain(TEXT.menu.mesh);
    }
  });

  it('X and Delete delete the selected parts in object mode and open the Delete menu in edit mode; a right click opens the menu', () => {
    for (const code of ['KeyX', 'Delete']) {
      expect(act(k(code), OBJECT)).toBe('object.delete');
      expect(act(k(code), EDIT)).toBe('mesh.delete');
    }
    const row = KEYMAP.find((b) => b.action === 'view.contextMenu')!;
    expect(row).toMatchObject({ group: 'View', what: TEXT.menu.contextRow.what, chords: [{ code: 'Mouse2', gesture: 'click' }], input: 'button' });
    expect(shownOf(row)).toBe(chordText({ code: 'Mouse2', gesture: 'click' }));
    // Its words name the orbit and pan buttons through the keymap.
    for (const a of ['nav.orbit', 'nav.pan'] as const) expect(withKeys(row.what, KEYMAP)).toContain(keysText(KEYMAP.find((b) => b.action === a)!));
    for (const a of ['mesh.delete', 'mesh.merge', 'mesh.dissolve'] as const) {
      expect(shownOf(KEYMAP.find((b) => b.action === a)!), a).toContain(TEXT.menu.mesh);
    }
  });

  it('Help › Connect AI Assistant… is a command', () => {
    const sent: string[] = [];
    const help = menuTemplate({ ...MENU_OPTS, platform: 'linux', command: (a) => sent.push(a) }).find((m) => m.label === TEXT.menu.help)!.submenu as MenuItemConstructorOptions[];
    const connect = help.find((i) => i.label === TEXT.menu.connectClaude)!;
    expect(connect.accelerator).toBeUndefined();
    (connect.click as () => void)();
    expect(sent).toEqual(['help.connectClaude']);
    expect(KEYMAP.find((b) => b.action === 'help.connectClaude')).toMatchObject({ group: 'Help' });
    expect(KEYMAP.find((b) => b.action === 'help.connectClaude')!.chords).toEqual([]);
  });

  it('Edit › Preferences… comes last in the Edit menu with Ctrl+Comma, a window key the page runs; a rebinding moves it', () => {
    const sent: string[] = [];
    const preferences = (km = KEYMAP) => (menuTemplate({ ...MENU_OPTS, keymap: km, command: (a) => sent.push(a) }).find((m) => m.label === TEXT.menu.edit)!.submenu as MenuItemConstructorOptions[]).at(-1)!;
    const last = preferences();
    expect(last).toMatchObject({ label: TEXT.menu.preferences, accelerator: 'CmdOrCtrl+,', registerAccelerator: false });
    (last.click as () => void)();
    expect(sent).toEqual(['app.preferences']);
    expect(KEYMAP.find((b) => b.action === 'app.preferences')).toMatchObject({ context: 'window', chords: [{ code: 'Comma', ctrl: true }], input: 'key' });
    expect(shownOf(KEYMAP.find((b) => b.action === 'app.preferences')!)).toBe(`${TEXT.keymap['app.preferences'].way}${TEXT.keys.orWay}${chordText({ code: 'Comma', ctrl: true })}`);
    expect(actionFor({ code: 'Comma', ctrl: true, shift: false, alt: false }, ['object', 'window'], KEYMAP)).toBe('app.preferences');
    expect(preferences(effectiveKeymap([{ action: 'app.preferences', context: 'window', chords: [{ code: 'F12' }] }])).accelerator).toBe('F12');
    // Main leaves it to the page, which asks main to open the window
    expect(keyForMain({ type: 'keyDown', code: 'Comma', control: true, meta: false, shift: false, alt: false, isAutoRepeat: false }, 'win32', KEYMAP)).toBeNull();
  });

  it('Edit › Search… opens F3, a window key the page runs; a rebinding moves it (plan E1 Task 7)', () => {
    const sent: string[] = [];
    const edit = (km = KEYMAP) => menuTemplate({ ...MENU_OPTS, keymap: km, command: (a) => sent.push(a) }).find((m) => m.label === TEXT.menu.edit)!.submenu as MenuItemConstructorOptions[];
    const search = edit().find((i) => i.label === TEXT.menu.search)!;
    expect(search).toMatchObject({ accelerator: 'F3', registerAccelerator: false });
    // After Undo and Redo, set apart from them
    expect(edit().map((i) => i.type === 'separator' ? '-' : i.label).slice(-4)).toEqual(['-', TEXT.menu.search, '-', TEXT.menu.preferences]);
    (search.click as () => void)();
    expect(sent).toEqual(['search.menu']);
    const row = KEYMAP.find((b) => b.action === 'search.menu')!;
    expect(row).toMatchObject({ group: 'Edit', context: 'window', chords: [{ code: 'F3' }], input: 'key' });
    expect(KEYMAP.filter((b) => b.action === 'search.menu')).toHaveLength(1);
    expect(shownOf(row)).toBe(`${TEXT.keymap['search.menu'].way}${TEXT.keys.orWay}F3`);
    expect(actionFor(k('F3'), OBJECT, KEYMAP)).toBe('search.menu');
    expect(actionFor(k('F3'), EDIT, KEYMAP)).toBe('search.menu');
    expect(edit(effectiveKeymap([{ action: 'search.menu', context: 'window', chords: [{ code: 'KeyF', ctrl: true }] }])).find((i) => i.label === TEXT.menu.search)!.accelerator).toBe('CmdOrCtrl+F');
    // Main leaves F3 to the page
    expect(keyForMain({ ...KEY_DOWN, code: 'F3' }, 'win32', KEYMAP)).toBeNull();
  });

  it("Ctrl+C and Ctrl+V are object mode's, so a text field keeps them", () => {
    expect(actionFor({ code: 'KeyC', ctrl: true, shift: false, alt: false }, ['object', 'window'], KEYMAP)).toBe('object.copy');
    expect(actionFor({ code: 'KeyC', ctrl: true, shift: false, alt: false }, ['window'], KEYMAP)).toBeNull();
    expect(actionFor({ code: 'KeyV', ctrl: true, shift: false, alt: false }, ['object', 'window'], KEYMAP)).toBe('object.paste');
    expect(actionFor({ code: 'KeyV', ctrl: true, shift: false, alt: false }, ['window'], KEYMAP)).toBeNull();
    // Edit mode has neither (Blender's copy buffer is object mode's).
    expect(actionFor({ code: 'KeyC', ctrl: true, shift: false, alt: false }, EDIT, KEYMAP)).toBeNull();
    expect(actionFor({ code: 'KeyV', ctrl: true, shift: false, alt: false }, EDIT, KEYMAP)).toBeNull();
    for (const [a, label] of [['object.copy', TEXT.menu.copy], ['object.paste', TEXT.menu.paste]] as const) {
      expect(KEYMAP.filter((b) => b.action === a)).toHaveLength(1);
      expect(KEYMAP.find((b) => b.action === a)).toMatchObject({ group: 'Edit', context: 'object', input: 'key' });
      expect(TEXT.keymap[a].way).toBe(`${TEXT.menu.edit} › ${label}`);
    }
    // Edit › Copy and Paste come after Redo, each with its key, sending its action.
    const sent: string[] = [];
    const edit = menuTemplate({ ...MENU_OPTS, clip: true, command: (a) => void sent.push(a) }).find((m) => m.label === TEXT.menu.edit)!.submenu as MenuItemConstructorOptions[];
    const labels = edit.map((i) => (i.type === 'separator' ? '-' : i.label));
    expect(labels.indexOf(TEXT.menu.copy)).toBeGreaterThan(labels.indexOf(TEXT.menu.redo));
    expect(labels.indexOf(TEXT.menu.paste)).toBe(labels.indexOf(TEXT.menu.copy) + 1);
    const copy = edit.find((i) => i.label === TEXT.menu.copy)!;
    const paste = edit.find((i) => i.label === TEXT.menu.paste)!;
    expect(copy).toMatchObject({ accelerator: 'CmdOrCtrl+C', registerAccelerator: false });
    expect(paste).toMatchObject({ accelerator: 'CmdOrCtrl+V', registerAccelerator: false });
    (copy.click as () => void)();
    (paste.click as () => void)();
    expect(sent).toEqual(['object.copy', 'object.paste']);
    // Main leaves both to the page, which knows whether a field has the focus.
    for (const code of ['KeyC', 'KeyV']) expect(keyForMain({ ...KEY_DOWN, code, control: true }, 'win32', KEYMAP)).toBeNull();
  });

  it("Ctrl+Shift+V is object mode's Paste as Plain Copy, after Paste in the Edit menu, so a text field keeps it", () => {
    const v = { code: 'KeyV', ctrl: true, shift: true, alt: false };
    expect(actionFor(v, ['object', 'window'], KEYMAP)).toBe('object.pastePlain');
    expect(actionFor(v, ['window'], KEYMAP)).toBeNull();
    expect(actionFor(v, EDIT, KEYMAP)).toBeNull();
    expect(KEYMAP.filter((b) => b.action === 'object.pastePlain')).toHaveLength(1);
    expect(KEYMAP.find((b) => b.action === 'object.pastePlain')).toMatchObject({ group: 'Edit', context: 'object', input: 'key' });
    const sent: string[] = [];
    const edit = menuTemplate({ ...MENU_OPTS, clip: true, command: (a) => void sent.push(a) }).find((m) => m.label === TEXT.menu.edit)!.submenu as MenuItemConstructorOptions[];
    const labels = edit.map((i) => (i.type === 'separator' ? '-' : i.label));
    expect(labels.indexOf(TEXT.menu.pastePlain)).toBe(labels.indexOf(TEXT.menu.paste) + 1);
    const item = edit.find((i) => i.label === TEXT.menu.pastePlain)!;
    expect(item).toMatchObject({ accelerator: 'CmdOrCtrl+Shift+V', registerAccelerator: false });
    (item.click as () => void)();
    expect(sent).toEqual(['object.pastePlain']);
    expect(keyForMain({ ...KEY_DOWN, code: 'KeyV', control: true, shift: true }, 'win32', KEYMAP)).toBeNull();
  });

  it("Ctrl+J is object mode's Join and P edit mode's Separate, each in the Edit group with its menu way; nothing clashes", () => {
    // Red before the rows (pre-flight F12): the keys reach their actions, then the clash check holds with them in.
    expect(act(k('KeyJ', { ctrl: true }))).toBe('object.join');
    expect(act(k('KeyP'), EDIT)).toBe('mesh.separate');
    expect(act(k('KeyP'))).toBeNull();
    expect(act(k('KeyJ', { ctrl: true }), EDIT)).toBeNull();
    expect(clashes(KEYMAP)).toEqual([]);
    const row = (a: ActionId) => KEYMAP.find((b) => b.action === a)!;
    expect(row('object.join')).toMatchObject({ group: 'Edit', context: 'object', input: 'key' });
    expect(row('object.separateLoose')).toMatchObject({ group: 'Edit', context: 'object', chords: [], input: 'key' });
    expect(row('mesh.separate')).toMatchObject({ group: 'Edit', context: 'edit', input: 'key' });
    expect(TEXT.keymap['object.join'].way).toBe(`${TEXT.menu.object} › ${TEXT.menu.objectJoin}`);
    expect(TEXT.keymap['object.separateLoose'].way).toBe(`${TEXT.menu.object} › ${TEXT.menu.objectSeparateLoose}`);
    expect(TEXT.keymap['mesh.separate'].way).toBe(`${TEXT.menu.mesh} › ${TEXT.menu.meshSeparate}`);
    for (const a of ['object.join', 'object.separateLoose', 'mesh.separate'] as const) expect(TEXT.actions[a]).not.toContain('…');
    // Object › Join shows its key; main leaves Ctrl+J to the page.
    const object = menuTemplate({ ...MENU_OPTS, model: { mode: 'object', parts: 2, picked: 0, linked: false } }).find((m) => m.label === TEXT.menu.object)!.submenu as MenuItemConstructorOptions[];
    expect(object.find((i) => i.label === TEXT.menu.objectJoin)).toMatchObject({ accelerator: 'CmdOrCtrl+J', enabled: true });
    expect(keyForMain({ ...KEY_DOWN, code: 'KeyJ', control: true }, 'win32', KEYMAP)).toBeNull();
  });

  it('E is mesh.extrude in edit mode; Push-pull keeps a row with no key, and F1 shows its way alone', () => {
    expect(actionFor({ code: 'KeyE', ctrl: false, shift: false, alt: false }, ['edit', 'window'], KEYMAP)).toBe('mesh.extrude');
    expect(actionFor({ code: 'KeyE', ctrl: false, shift: false, alt: false }, ['object', 'window'], KEYMAP)).toBeNull();
    const pushPull = KEYMAP.find((b) => b.action === 'tool.pushPull')!;
    expect(pushPull).toMatchObject({ group: 'Edit mode', context: 'edit', chords: [], input: 'key' });
    expect(shownOf(pushPull)).toBe(withKeys(pushPull.way!, KEYMAP));
    expect(KEYMAP.find((b) => b.action === 'mesh.extrude')).toMatchObject({ group: 'Edit mode', context: 'edit', input: 'key' });
    expect(TEXT.keymap['mesh.extrude'].way).toBe(`${TEXT.menu.mesh} › ${TEXT.menu.meshExtrude}`);
    expect(TEXT.keymap['tool.pushPull'].what).not.toMatch(/\bE\b/);
    expect(TEXT.actions['mesh.extrude']).not.toContain('…');
    expect(clashes(KEYMAP)).toEqual([]);
    // A user who binds E back to Push-pull in edit mode gets a clash with Extrude (the pair to the assert above).
    expect(clashes(effectiveKeymap([{ action: 'tool.pushPull', context: 'edit', chords: [{ code: 'KeyE' }] }])).length).toBeGreaterThan(0);
    // Mesh › Extrude shows E; the hull tools' Push-pull shows no key.
    expect(menuEntries({ mode: 'edit', parts: 1, picked: 1, linked: false }, KEYMAP)!.entries.find((e) => e.kind === 'action' && e.action === 'mesh.extrude')).toMatchObject({ label: TEXT.menu.meshExtrude, enabled: true });
    expect(hullToolKey('pushPull', KEYMAP)).toBeNull();
  });

  it('Ctrl+Numpad + and - grow and shrink the pick in edit mode only, as rebindable rows with a menu route', () => {
    const grow = { code: 'NumpadAdd', ctrl: true, shift: false, alt: false };
    const shrink = { code: 'NumpadSubtract', ctrl: true, shift: false, alt: false };
    expect(actionFor(grow, ['edit', 'window'], KEYMAP)).toBe('select.more');
    expect(actionFor(shrink, ['edit', 'window'], KEYMAP)).toBe('select.less');
    expect(actionFor(grow, ['object', 'window'], KEYMAP)).toBeNull();
    // A move in progress still types its minus sign (transform.typed's own context).
    expect(actionFor(shrink, ['transform', 'window'], KEYMAP)).not.toBe('select.less');
    for (const a of ['select.more', 'select.less'] as const) {
      expect(KEYMAP.find((b) => b.action === a)).toMatchObject({ group: 'Selection', context: 'edit', input: 'key' });
      expect(TEXT.actions[a]).not.toContain('…');
    }
    expect(TEXT.keymap['select.more'].way).toBe(`${TEXT.menu.mesh} › ${TEXT.menu.selectMore}`);
    expect(TEXT.keymap['select.less'].way).toBe(`${TEXT.menu.mesh} › ${TEXT.menu.selectLess}`);
    expect(clashes(KEYMAP)).toEqual([]);
    // The pair to the assert above: a user who binds Ctrl+Numpad + to Merge in edit mode gets a clash.
    expect(clashes(effectiveKeymap([{ action: 'mesh.merge', context: 'edit', chords: [{ code: 'NumpadAdd', ctrl: true }] }])).length).toBeGreaterThan(0);
    // The Mesh menu shows each with its key, grayed with nothing picked and on with a pick.
    const entry = (picked: number, a: string) => menuEntries({ mode: 'edit', parts: 1, picked, linked: false }, KEYMAP)!.entries.find((e) => e.kind === 'action' && e.action === a);
    expect(entry(0, 'select.more')).toMatchObject({ label: TEXT.menu.selectMore, enabled: false, why: TEXT.edit.nothingPicked });
    expect(entry(2, 'select.less')).toMatchObject({ label: TEXT.menu.selectLess, enabled: true });
  });

  it("main takes only its own keys (Close Tab, New, Next and Previous Tab), and the page gets the rest", () => {
    const input = (code: string, m: { control?: boolean; meta?: boolean; shift?: boolean } = {}, more = {}) => ({
      type: 'keyDown', code, control: m.control ?? false, meta: m.meta ?? false, shift: m.shift ?? false, alt: false,
      isAutoRepeat: false, ...more,
    });
    expect(keyForMain(input('KeyN', { control: true }), 'win32', KEYMAP)).toBe('file.new');
    expect(keyForMain(input('KeyN', { meta: true }), 'darwin', KEYMAP)).toBe('file.new');
    expect(keyForMain(input('KeyN', { control: true }), 'darwin', KEYMAP)).toBeNull();
    expect(keyForMain(input('KeyN', { control: true }, { isAutoRepeat: true }), 'win32', KEYMAP)).toBeNull();
    expect(keyForMain(input('KeyN', { control: true }, { type: 'keyUp' }), 'win32', KEYMAP)).toBeNull();
    expect(keyForMain(input('KeyN', { control: true, shift: true }), 'win32', KEYMAP)).toBeNull();
    // Ctrl+W is main's too: the page has no call that asks before closing.
    expect(keyForMain(input('KeyW', { control: true }), 'win32', KEYMAP)).toBe('file.close');
    expect(keyForMain(input('KeyW', { meta: true }), 'darwin', KEYMAP)).toBe('file.close');
    expect(keyForMain(input('KeyW', { control: true }), 'darwin', KEYMAP)).toBeNull();
    expect(keyForMain(input('KeyS', { control: true }), 'win32', KEYMAP)).toBeNull();
    // File › New opens a tab now, which is main's to do.
    expect(keyForMain(input('KeyN', { control: true }), 'win32', KEYMAP)).toBe('file.new');
    expect(keyForMain(input('KeyO', { control: true }), 'win32', KEYMAP)).toBeNull();
  });

  it('Ctrl+Tab and Ctrl+Shift+Tab are Next and Previous Tab, clash with nothing, and main takes them', () => {
    const ctrlTab = { code: 'Tab', ctrl: true, shift: false, alt: false };
    expect(act(ctrlTab)).toBe('tab.next');
    expect(act(ctrlTab, EDIT)).toBe('tab.next');
    expect(act({ ...ctrlTab, shift: true })).toBe('tab.previous');
    // Plain Tab stays edit mode's switch.
    expect(act({ ...ctrlTab, ctrl: false })).toBe('mode.toggle');
    expect(clashes(KEYMAP)).toEqual([]);
    // The pair to the assert above: Ctrl+Tab bound to Save too clashes.
    expect(clashes(effectiveKeymap([{ action: 'file.save', context: 'window', chords: [{ code: 'Tab', ctrl: true }] }])).length).toBeGreaterThan(0);
    expect(keyForMain({ ...KEY_DOWN, code: 'Tab', control: true }, 'win32', KEYMAP)).toBe('tab.next');
    expect(keyForMain({ ...KEY_DOWN, code: 'Tab', control: true, shift: true }, 'win32', KEYMAP)).toBe('tab.previous');
    expect(keyForMain({ ...KEY_DOWN, code: 'Tab', meta: true }, 'darwin', KEYMAP)).toBe('tab.next');
    expect(keyForMain({ ...KEY_DOWN, code: 'Tab' }, 'win32', KEYMAP)).toBeNull();
    // Rebound, main follows the user's keys.
    const km = effectiveKeymap([{ action: 'tab.next', context: 'window', chords: [{ code: 'PageDown', ctrl: true }] }]);
    expect(keyForMain({ ...KEY_DOWN, code: 'PageDown', control: true }, 'win32', km)).toBe('tab.next');
    expect(keyForMain({ ...KEY_DOWN, code: 'Tab', control: true }, 'win32', km)).toBeNull();
  });

  it('the tab rows name the strip as their way, and File › Close reads Close Tab', () => {
    for (const a of ['tab.next', 'tab.previous'] as const) {
      const rows = KEYMAP.filter((b) => b.action === a);
      expect(rows.map((b) => [b.group, b.context, b.input]), a).toEqual([['File', 'window', 'key']]);
      expect(rows[0]!.way, a).toBe(TEXT.keymap[a].way);
      expect(shownOf(rows[0]!, undefined, KEYMAP), a).toContain(withKeys(TEXT.keymap[a].way!, KEYMAP));
      expect(TEXT.actions[a].length, a).toBeGreaterThan(0);
    }
    expect(TEXT.actions['tab.next']).not.toBe(TEXT.actions['tab.previous']);
    expect(TEXT.keymap['tab.next'].what).not.toBe(TEXT.keymap['tab.previous'].what);
    const file = menuTemplate(MENU_OPTS).find((m) => m.label === TEXT.menu.file)!;
    const close = (file.submenu as MenuItemConstructorOptions[]).find((i) => i.label === TEXT.menu.close);
    expect(close?.accelerator).toBe('CmdOrCtrl+W');
    expect(TEXT.menu.close).toBe(TEXT.actions['file.close']);
  });

  it('the tabs pass: every action design tabs adds or renames is reachable without a key (id, label, F1 line, F3 entry, main, menu)', () => {
    const rows = [
      { action: 'file.new', menuLabel: TEXT.menu.new },
      { action: 'file.close', menuLabel: TEXT.menu.close },
      { action: 'tab.next', menuLabel: null },
      { action: 'tab.previous', menuLabel: null },
    ] as const;
    const fileMenu = (menuTemplate(MENU_OPTS).find((m) => m.label === TEXT.menu.file)!.submenu as MenuItemConstructorOptions[]).map((i) => i.label);
    const objectF3 = searchEntries(registryFor({ mode: 'object', parts: 1, picked: 0, linked: false }), KEYMAP, 'object');
    const editF3 = searchEntries(registryFor({ mode: 'edit', parts: 1, picked: 1, linked: false }), KEYMAP, 'edit');
    for (const { action, menuLabel } of rows) {
      expect(ACTION_IDS, action).toContain(action);
      expect(TEXT.actions[action].length, action).toBeGreaterThan(0);
      expect(TEXT.keymap[action].what.length, action).toBeGreaterThan(0);
      // An F1 line: a row whose shown text is not empty.
      const row = KEYMAP.find((b) => b.action === action);
      expect(row, action).toBeDefined();
      expect(shownOf(row!, undefined, KEYMAP), action).not.toBe('');
      // An F3 entry in both modes, with its label.
      for (const list of [objectF3, editF3]) expect(list.find((e) => e.id === action)?.label, action).toBe(TEXT.actions[action]);
      // Main does it, and takes its default chord.
      expect(MAIN_ACTIONS, action).toContain(action);
      expect(MAIN_KEYS_OF(action), action).toBe(true);
      if (menuLabel !== null) expect(fileMenu, action).toContain(menuLabel);
    }
  });

  it("main takes New and Close by the user's keys", () => {
    const km = effectiveKeymap([{ action: 'file.close', context: 'window', chords: [{ code: 'F4' }] }]);
    expect(keyForMain({ ...KEY_DOWN, code: 'F4' }, 'win32', km)).toBe('file.close');
    expect(keyForMain({ ...KEY_DOWN, code: 'KeyW', control: true }, 'win32', km)).toBeNull();
    // New moved onto Ctrl+W, where Close was: main takes Ctrl+W for New, and the old Ctrl+N is the page's.
    const moved = effectiveKeymap([
      { action: 'file.close', context: 'window', chords: [] },
      { action: 'file.new', context: 'window', chords: [{ code: 'KeyW', ctrl: true }] },
    ]);
    expect(keyForMain({ ...KEY_DOWN, code: 'KeyW', control: true }, 'win32', moved)).toBe('file.new');
    expect(keyForMain({ ...KEY_DOWN, code: 'KeyN', control: true }, 'win32', moved)).toBeNull();
    // A key another action took from Close is that action's, which main leaves to the page.
    const taken = effectiveKeymap([{ action: 'file.save', context: 'window', chords: [{ code: 'KeyW', ctrl: true }] }, { action: 'file.close', context: 'window', chords: [] }]);
    expect(keyForMain({ ...KEY_DOWN, code: 'KeyW', control: true }, 'win32', taken)).toBeNull();
  });

  it('main leaves a rebound New or Close key that types or edits text to the page, so a field still gets it', () => {
    const plain = effectiveKeymap([
      { action: 'file.new', context: 'window', chords: [{ code: 'KeyN' }, { code: 'KeyM', shift: true }, { code: 'Space' }, { code: 'F7' }] },
      { action: 'file.close', context: 'window', chords: [{ code: 'Delete' }, { code: 'Backspace' }, { code: 'ArrowLeft' }, { code: 'Enter' }, { code: 'Digit4' }, { code: 'KeyQ', alt: true }] },
    ]);
    for (const k of [{ code: 'KeyN' }, { code: 'KeyM', shift: true }, { code: 'Space' }, { code: 'Delete' }, { code: 'Backspace' }, { code: 'ArrowLeft' }, { code: 'Enter' }, { code: 'Digit4' }]) {
      expect(keyForMain({ ...KEY_DOWN, ...k }, 'win32', plain), k.code).toBeNull();
    }
    // The page runs them outside a field (its keydown, through mainAction); in a field the letter is typed.
    expect(actionFor({ code: 'KeyN', ctrl: false, shift: false, alt: false }, OBJECT, plain)).toBe('file.new');
    expect(actionFor({ code: 'Backspace', ctrl: false, shift: false, alt: false }, OBJECT, plain)).toBe('file.close');
    // A function key types nothing, and a chord with Ctrl, Alt or Cmd is no text: main still takes those.
    expect(keyForMain({ ...KEY_DOWN, code: 'F7' }, 'win32', plain)).toBe('file.new');
    expect(keyForMain({ ...KEY_DOWN, code: 'KeyQ', alt: true }, 'win32', plain)).toBe('file.close');
    // The defaults are unchanged.
    expect(keyForMain({ ...KEY_DOWN, code: 'KeyN', control: true }, 'win32', KEYMAP)).toBe('file.new');
    expect(keyForMain({ ...KEY_DOWN, code: 'KeyW', control: true }, 'win32', KEYMAP)).toBe('file.close');
    expect(keyForMain({ ...KEY_DOWN, code: 'KeyW', meta: true }, 'darwin', KEYMAP)).toBe('file.close');
  });
});

describe('File › New Window is gone (a second launch of Drydock opens a new window instead)', () => {
  it('file.newWindow is not an action, not in MAIN_ACTIONS or MAIN_KEYS, and Ctrl+Shift+N runs nothing', () => {
    expect((ACTION_IDS as readonly string[]).includes('file.newWindow')).toBe(false);
    expect(KEYMAP.some((b) => (b.action as string) === 'file.newWindow')).toBe(false);
    expect((MAIN_ACTIONS as readonly string[]).includes('file.newWindow')).toBe(false);
    expect((MAIN_KEYS as readonly string[]).includes('file.newWindow')).toBe(false);
    expect('file.newWindow' in TEXT.actions).toBe(false);
    expect('file.newWindow' in TEXT.keymap).toBe(false);
    expect('newWindow' in TEXT.menu).toBe(false);
    expect(menuActions().has('file.newWindow')).toBe(false);
    const ctrlShiftN = { code: 'KeyN', ctrl: true, shift: true, alt: false };
    for (const ctx of [OBJECT, EDIT]) expect(actionFor(ctrlShiftN, ctx, KEYMAP)).toBeNull();
    expect(keyForMain({ ...KEY_DOWN, code: 'KeyN', control: true, shift: true }, 'win32', KEYMAP)).toBeNull();
    expect(keyForMain({ ...KEY_DOWN, code: 'KeyN', meta: true, shift: true }, 'darwin', KEYMAP)).toBeNull();
  });
});

/** Every action the app menu's items send, built in object and in edit mode with everything selected and picked. */
function menuActions(): Set<string> {
  const sent = new Set<string>();
  for (const mode of ['object', 'edit'] as const) {
    const all = menuTemplate({ ...MENU_OPTS, command: (a) => sent.add(a), setGameParts: () => sent.add('view.gameParts'), model: { mode, parts: 2, picked: 2, linked: true } }).flatMap(function walk(i): MenuItemConstructorOptions[] {
      return [i, ...(Array.isArray(i.submenu) ? i.submenu.flatMap(walk) : [])];
    });
    for (const i of all) if (i.role === undefined && typeof i.click === 'function' && ((i.type !== 'checkbox' && i.type !== 'radio') || ([TEXT.actions['add.asMesh'], TEXT.menu.gameParts, TEXT.actions['interior.snap'], TEXT.actions['interior.keepTurn']] as unknown[]).includes(i.label))) (i.click as () => void)();
  }
  return sent;
}

/** Whether an action has a key of its own: a binding of it with a chord, the tool menu's letters left out (they work only once Shift+Space has opened it). */
const keyed = (a: ActionId): boolean => KEYMAP.some((b) => b.action === a && b.chords.length > 0 && b.context !== 'toolMenu');

/**
 * The way to an action with no key, by its kind: a menu item; a button on the tool shelf; the header strip; a button in
 * a panel; or a mouse action, which is its own way.
 */
const KEYLESS: Readonly<Record<string, 'menu' | 'shelf' | 'header' | 'panel' | 'mouse' | 'editor' | 'modern'>> = {
  // The UV editor's menu only (Surface B Task 4), as Blender's UV › Mirror and Rotate.
  'uv.flip': 'editor', 'uv.rotate90': 'editor', 'uv.saveLayout': 'editor',
  // The turret builder's menu, Mirror Twin, and the sheets, strips and tools of the Surface tab.
  'turret.make': 'menu', 'turret.edit': 'menu', 'turret.takeOutBase': 'menu', 'turret.takeOutGun': 'menu', 'turret.useAsBase': 'menu', 'turret.useAsGun': 'menu', 'object.mirrorTwin': 'menu',
  'sheet.newTrim': 'panel', 'sheet.newScreen': 'panel', 'sheet.newText': 'panel', 'sheet.mapStrip': 'editor', 'sheet.trimPicture': 'panel', 'sheet.mapBest': 'editor', 'sheet.tryAnother': 'editor', 'sheet.pickRun': 'editor', 'surface.linesFromEdges': 'panel', 'surface.makeLens': 'shelf', 'surface.mark': 'shelf', 'surface.lines': 'shelf', 'surface.selectBy': 'header',
  // The game's Classic set has no key for these at the helm; its Modern set does.
  'preview.helm.ahead': 'modern', 'preview.helm.back': 'modern', 'preview.helm.ftlEngage': 'modern', 'preview.helm.ftlSelect': 'modern', 'preview.helm.lookRound': 'modern', 'preview.helm.getUp': 'modern',
  // View › Show Game Parts and the Interior menu, which is on every tab (Interior I1).
  'view.gameParts': 'menu',
  'interior.block': 'menu', 'interior.outline': 'menu', 'interior.useShape': 'menu', 'interior.platformBox': 'menu', 'interior.platformCorners': 'menu', 'interior.wholeFloor': 'menu', 'interior.markEntrance': 'menu', 'interior.door': 'menu', 'interior.opening': 'menu', 'interior.window': 'menu', 'interior.corridor': 'menu', 'interior.steps': 'menu', 'interior.lift': 'menu',
  'interior.joinRooms': 'menu', 'interior.mergeRooms': 'menu', 'interior.splitRoom': 'menu', 'interior.tryShip': 'menu', 'interior.viewFromFloor': 'menu', 'interior.bakeLight': 'menu', 'interior.clearLight': 'menu', 'interior.deleteRoom': 'menu', 'interior.layPaths': 'menu', 'interior.route': 'menu', 'interior.snap': 'menu',
  // What arranges a room's contents and keeps saved rooms (I2), and landing gear.
  'interior.putOnFloor': 'menu', 'interior.putOnWall': 'menu', 'interior.hang': 'menu', 'interior.row': 'menu', 'interior.ring': 'menu', 'interior.mirror': 'menu', 'interior.align': 'menu', 'interior.space': 'menu', 'interior.finishInSurface': 'menu', 'interior.saveRoom': 'menu', 'interior.revertRoom': 'menu', 'interior.keepTurn': 'menu', 
  'gear.make': 'menu', 'gear.editMotion': 'menu', 'gear.play': 'menu', 'gear.takeOut': 'menu', 'gear.putBack': 'menu', 'gear.addPieces': 'menu', 'gear.mirror': 'menu',
  'view.asInGame': 'menu', 'view.form': 'menu', 'view.shipState': 'menu', 'file.bringBackNotes': 'menu', 'mesh.showTriangles': 'menu',
  // Layered textures (Surface C Task 18B): the header's buttons and the Layers panel's.
  'paint.viewSource': 'header', 'paint.viewGame': 'header', 'paint.commitNow': 'header',
  'paint.startLayers': 'panel', 'paint.addLayer': 'panel', 'paint.addFillLayer': 'panel', 'paint.addImageLayer': 'panel', 'paint.duplicateLayer': 'panel', 'paint.deleteLayer': 'panel', 'paint.layerUp': 'panel', 'paint.layerDown': 'panel',
  'file.openInNewWindow': 'menu', 'object.unlink': 'menu', 'mesh.dissolve': 'menu', 'mesh.joinFlat': 'menu', 'object.joinFlat': 'menu', 'mesh.shadeSmooth': 'menu', 'mesh.shadeFlat': 'menu', 'mesh.markSharp': 'menu', 'mesh.clearSharp': 'menu', 'help.connectClaude': 'menu',
  'body.runsOn': 'menu', 'body.corner': 'menu', 'body.straight': 'menu', 'body.curved': 'menu', 'body.soft': 'menu', 'body.hard': 'menu', 'body.flat': 'menu', 'body.oneWay': 'menu', 'body.smooth': 'menu', 'body.turnDiagonal': 'menu',
  'help.about': 'menu',
  'help.welcome': 'menu', 'help.guide': 'menu', 'help.wiki': 'menu', 'help.diagnostics': 'menu', 'help.logFolder': 'menu', 'help.checkUpdates': 'menu',
  'object.lock': 'menu', 'object.unlockAll': 'menu', 'view.faceOrientation': 'menu',
  'view.floorView': 'menu', 'view.heightCut': 'menu',
  'tool.select': 'shelf', 'tool.move': 'shelf', 'tool.rotate': 'shelf', 'tool.scale': 'shelf', 'tool.measure': 'shelf',
  'tool.annotate': 'shelf', 'tool.eraser': 'shelf', 'tool.loft': 'shelf', 'tool.hull': 'shelf',
  'mesh.correctUvs': 'header', 'view.animateEffects': 'header',
  'select.add': 'mouse', 'select.behind': 'mouse', 'select.hover': 'mouse', 'select.drag': 'mouse',
  'select.tweak': 'mouse', 'loft.drag': 'mouse', 'transform.fine': 'mouse', 'transform.handle': 'mouse',
  'measure.angle': 'mouse',
  // Panel lines on their own (view/things.ts): the Object menu's submenu, and the double click that goes inside a thing.
  'select.panelLines': 'menu', 'object.detachLines': 'menu', 'object.attachLines': 'menu', 'select.inside': 'mouse',
  'cursor.toSelected': 'menu', 'cursor.toOrigin': 'menu', 'cursor.toGrid': 'menu', 'selection.toCursor': 'menu',
  'pivot.median': 'header', 'pivot.individual': 'header', 'pivot.cursor': 'header', 'pivot.active': 'header',
  'orientation.global': 'header', 'orientation.local': 'header', 'orientation.normal': 'header',
  'snapping.grid': 'header', 'snapping.point': 'header', 'snapping.edge': 'header', 'snapping.face': 'header', 'snapping.closest': 'header', 'snapping.pivot': 'header',
  'proportional.smooth': 'header', 'proportional.sphere': 'header', 'proportional.root': 'header', 'proportional.sharp': 'header', 'proportional.linear': 'header', 'proportional.constant': 'header',
  'add.box': 'menu', 'add.wedge': 'menu', 'add.cylinder': 'menu', 'add.cone': 'menu', 'add.sphere': 'menu', 'add.capsule': 'menu',
  'add.torus': 'menu', 'add.kitPiece': 'menu', 'add.prop': 'menu', 'add.furniture': 'menu', 'add.asMesh': 'menu', 'door.make': 'menu', 'door.editMotion': 'menu', 'door.play': 'menu', 'prop.make': 'menu', 'prop.update': 'menu', 'prop.dissolve': 'menu', 'prop.makeLocal': 'menu', 'prop.revert': 'menu', 'library.open': 'menu', 'library.reload': 'menu', 'library.relocate': 'menu', 'file.import': 'menu', 'file.export': 'menu', 'file.shipProperties': 'menu', 'file.finalize': 'menu', 'file.saveToLibrary': 'menu', 'view.saveImage': 'menu', 'history.list': 'menu', 'object.separateLoose': 'menu',
  // E went to Extrude (plan E2 Task 13): Push-pull keeps its row, reached on the tool shelf and in the menus.
  'tool.pushPull': 'shelf',
};

describe('every action can be reached, and F1 says how (plan 1b-2b)', () => {
  it('every action but the hull tools has a line in F1; each hull tool is in the Object or Mesh menu', () => {
    for (const a of ACTION_IDS.filter(offered)) expect(KEYMAP.some((b) => b.action === a), a).toBe(true);
    for (const b of KEYMAP) expect((ACTION_IDS as readonly string[]).includes(b.action), b.action).toBe(true);
    const menu = menuActions();
    for (const t of HULL_TOOL_LIST) expect(menu.has(`hull.${t.op}`), t.op).toBe(true);
  });

  it('an action with no key has a menu item, a shelf or header button, a panel button, or is a mouse action itself', () => {
    const keyless = ACTION_IDS.filter((a) => offered(a) && !keyed(a));
    expect([...keyless].sort()).toEqual(Object.keys(KEYLESS).sort());
    const menu = menuActions();
    const shelfNames: readonly string[] = [TEXT.tools.select, TEXT.tools.move, TEXT.tools.rotate, TEXT.tools.scale];
    for (const a of keyless) {
      const shown = withKeys(KEYMAP.find((b) => b.action === a)!.way ?? '', KEYMAP);
      const kind = KEYLESS[a];
      if (kind === 'menu') expect(menu.has(a), a).toBe(true);
      else if (kind === 'modern') expect(keymapOf('modern').some((b) => b.action === a && b.chords.length > 0), a).toBe(true);
      // The rest is read off the English of the way.
      else if (OTHER_WORDS) expect(shown.length, a).toBeGreaterThan(0);
      else if (kind === 'shelf') expect(shown.includes('tool shelf') || shelfNames.includes(shown), `${a}: ${shown}`).toBe(true);
      else if (kind === 'header') expect(shown, a).toMatch(/in the header/);
      else if (kind === 'panel') expect(shown, a).toMatch(/row|table|panel|list of textures|Panel Lines tool/);
      else if (kind === 'editor') expect(shown, a).toMatch(/in the UV editor/);
      else expect(shown, a).toMatch(/click|drag|wheel|hover|hold/i);
    }
  });

  it('the hull tools with a key are on the shelf and in the menus too; an Object or Mesh menu item\'s key is shown in the menu', () => {
    const menu = menuActions();
    for (const [op, action] of Object.entries(HULL_TOOL_KEYS)) {
      expect(menu.has(`hull.${op}`), op).toBe(true);
      // Push-pull's row has no default key since E went to Extrude; a user can bind one.
      expect(keyed(action as ActionId), action).toBe(action !== 'tool.pushPull');
    }
    for (const a of ['object.delete', 'object.duplicate', 'object.duplicateLinked', 'mesh.delete', 'mesh.merge', 'object.hide', 'object.hideUnselected', 'object.showHidden', 'view.localView', 'mesh.hide', 'mesh.hideUnpicked', 'mesh.showHidden'] as const) expect(menu.has(a), a).toBe(true);
    // The right-click menu holds the same entries as the app menu
    const right = (['object', 'edit'] as const).flatMap((mode) => menuEntries({ mode, parts: 2, picked: 2, linked: true }, KEYMAP)!.entries.flatMap((e) => (e.kind === 'action' ? [e.action] : [])));
    for (const a of right) expect(menu.has(a), a).toBe(true);
  });

  it("F1 lists each new action with a key by its menu or shelf way first and the key after", () => {
    const NEW: ActionId[] = ['object.delete', 'object.duplicate', 'object.duplicateLinked', 'mesh.delete', 'mesh.merge', 'mesh.extrude', 'tool.loopCut', 'tool.inset', 'tool.bevel'];
    for (const a of NEW) {
      const b = KEYMAP.find((x) => x.action === a)!;
      expect(keyed(a), a).toBe(true);
      const [way, key] = shownOf(b).split(TEXT.keys.orWay);
      if (!OTHER_WORDS) expect(way, a).toMatch(/›|tool shelf/);
      expect(key, a).toBeDefined();
      expect(key, a).not.toMatch(/›|tool shelf/);
    }
    expect(shownOf(KEYMAP.find((b) => b.action === 'object.delete')!)).toBe(`${TEXT.keymap['object.delete'].way}${TEXT.keys.orWay}X${TEXT.keys.or}${TEXT.keys.named.delete}${TEXT.keys.context.object}`);
    expect(shownOf(KEYMAP.find((b) => b.action === 'tool.loopCut')!)).toBe(`${TEXT.keymap['tool.loopCut'].way}${TEXT.keys.orWay}${chordText({ code: 'KeyR', ctrl: true })}${TEXT.keys.context.edit}`);
  });

  it('F1 says that the Classic set has no key for six things at the helm, and names the key alone where there is one', () => {
    const shown = (km: readonly Binding[]): string => shownOf(km.find((b) => b.action === 'preview.helm.getUp')!, undefined, km);
    expect(shown(KEYMAP)).toBe(TEXT.keys.noClassic);
    expect(shown(keymapOf('modern'))).toBe(`Y${TEXT.keys.context.helm}`);
    expect(shown(effectiveKeymap([{ action: 'preview.helm.getUp', context: 'helm', chords: [{ code: 'KeyU' }] }]))).toBe(`U${TEXT.keys.context.helm}`);
  });

  it("F1's words for Shift+D and Alt+D name the cancel key through the keymap: Esc by default, the rebound key after", () => {
    for (const a of ['object.duplicate', 'object.duplicateLinked'] as const) {
      const what = KEYMAP.find((b) => b.action === a)!.what;
      expect(withKeys(what, KEYMAP), a).toContain(esc());
      const q = withKeys(what, effectiveKeymap([{ action: 'transform.cancel', context: 'transform', chords: [{ code: 'KeyQ' }] }]));
      expect(q, a).toMatch(/\bQ\b/);
      expect(q, a).not.toContain(esc());
    }
  });
});

describe('mouse buttons, the wheel and the modal keys are keymap rows (plan E1 Task 3)', () => {
  const row = (a: string, km: readonly Binding[] = KEYMAP) => km.find((b) => b.action === a)!;

  it('the mouse rows: the select button, the loop, the menu, orbit, pan and the two zoom rows', () => {
    expect(row('select.click')).toMatchObject({ context: 'window', chords: [{ code: 'Mouse0', gesture: 'click' }], input: 'button' });
    expect(row('select.loop')).toMatchObject({ context: 'edit', chords: [{ code: 'Mouse0', alt: true, gesture: 'click' }], input: 'button' });
    expect(row('nav.orbit').chords).toEqual([{ code: 'Mouse1', gesture: 'drag' }, { code: 'Mouse2', gesture: 'drag' }]);
    expect(row('nav.pan').chords).toEqual([{ code: 'Mouse1', shift: true, gesture: 'drag' }, { code: 'Mouse2', shift: true, gesture: 'drag' }]);
    expect(row('nav.zoomIn')).toMatchObject({ context: 'window', chords: [{ code: 'WheelUp' }], input: 'keyOrWheel' });
    expect(row('nav.zoomOut')).toMatchObject({ context: 'window', chords: [{ code: 'WheelDown' }], input: 'keyOrWheel' });
    for (const gone of ['nav.zoom', 'nav.orbitNoMiddle', 'transform.axis', 'transform.offAxis']) {
      expect(KEYMAP.some((b) => b.action === gone), gone).toBe(false);
      expect((ACTION_IDS as readonly string[]).includes(gone), gone).toBe(false);
    }
    expect(shownOf(row('select.loop'))).toBe(`${chordText({ code: 'Mouse0', alt: true, gesture: 'click' })}${TEXT.keys.context.edit}`);
    // Blender's extend item: its own row, so the loop's words stay one chord (review I1).
    expect(row('select.loopAdd')).toMatchObject({ context: 'edit', chords: [{ code: 'Mouse0', alt: true, shift: true, gesture: 'click' }], input: 'button' });
    expect(shownOf(row('select.loopAdd'))).toBe(`${chordText({ code: 'Mouse0', alt: true, shift: true, gesture: 'click' })}${TEXT.keys.context.edit}`);
    expect(row('select.loop').what).not.toMatch(/Shift/);
    expect(shownOf(row('nav.orbit'))).toBe([chordText({ code: 'Mouse1', gesture: 'drag' }), chordText({ code: 'Mouse2', gesture: 'drag' })].join(TEXT.keys.or));
  });

  it("the gestures riding on the select button are fixed and name it through the keymap; F1 follows a rebinding", () => {
    for (const a of ['select.add', 'select.behind', 'select.drag', 'select.tweak', 'transform.handle', 'loft.drag', 'measure.angle']) {
      expect(row(a).fixed, a).toBe(TEXT.keys.fixed.selectButton);
      expect(row(a).way, a).toMatch(/\{(?:key|drag):select\.click\}/);
    }
    expect(row('select.hover').fixed).toBe(TEXT.keys.fixed.hover);
    expect(row('file.openInNewWindow')).toMatchObject({ fixed: TEXT.keys.fixed.projectList, way: expect.stringContaining(`${TEXT.keys.ctrl}+`) });
    expect(shownOf(row('select.add'))).toBe(chordText({ code: 'Mouse0', shift: true, gesture: 'click' }));
    expect(shownOf(row('select.drag'))).toMatch(new RegExp(`^${chordText({ code: 'Mouse0', gesture: 'drag' })} `));
    const right = effectiveKeymap([{ action: 'select.click', context: 'window', chords: [{ code: 'Mouse2', gesture: 'click' }] }]);
    expect(shownOf(row('select.drag', right), undefined, right)).toBe(shownOf(row('select.drag')).replace(chordText({ code: 'Mouse0', gesture: 'drag' }), chordText({ code: 'Mouse2', gesture: 'drag' })));
    expect(shownOf(row('select.add', right), undefined, right)).toBe(chordText({ code: 'Mouse2', shift: true, gesture: 'click' }));
    expect(withKeys('{drag:select.click}', effectiveKeymap([{ action: 'select.click', context: 'window', chords: [] }]))).toBe(TEXT.keys.none);
    for (const w of [TEXT.sketch.eraser, TEXT.sketch.tool, chordText({ code: 'Mouse0', ctrl: true, gesture: 'drag' })]) expect(shownOf(row('tool.eraser'))).toContain(w);
  });

  it('the modal rows: axis and plane locks, confirm and cancel are rebindable; the typed keys, snap and fine steps are fixed', () => {
    const t = (code: string, m?: { ctrl?: boolean; shift?: boolean; alt?: boolean }, km = KEYMAP) => actionFor(k(code, m), TRANSFORM, km);
    expect(['KeyX', 'KeyY', 'KeyZ'].map((c) => t(c))).toEqual(['transform.axisX', 'transform.axisY', 'transform.axisZ']);
    expect(['KeyX', 'KeyY', 'KeyZ'].map((c) => t(c, { shift: true }))).toEqual(['transform.planeX', 'transform.planeY', 'transform.planeZ']);
    expect(t('Escape', { ctrl: true })).toBe('transform.cancel');
    expect(t('Enter', { shift: true })).toBe('transform.confirm');
    for (const a of ['transform.axisX', 'transform.planeZ', 'transform.confirm', 'transform.cancel']) expect(row(a).fixed, a).toBeUndefined();
    for (const a of ['transform.typed', 'transform.snap', 'transform.fine']) expect(row(a).fixed, a).toBeDefined();
    const k2 = effectiveKeymap([{ action: 'transform.axisX', context: 'transform', chords: [{ code: 'KeyK' }] }]);
    expect(t('KeyK', {}, k2)).toBe('transform.axisX');
    expect(t('KeyX', {}, k2)).toBeNull();
    expect(typedOf('Digit7')).toBe('7');
    expect(typedOf('Numpad0')).toBe('0');
    expect([typedOf('Minus'), typedOf('NumpadSubtract'), typedOf('Period'), typedOf('NumpadDecimal'), typedOf('Backspace')]).toEqual(['-', '-', '.', '.', 'Backspace']);
    expect(typedOf('KeyX')).toBeNull();
  });

  it('the typed keys are a fixed row: an override of transform.typed changes nothing', () => {
    expect(effectiveKeymap([{ action: 'transform.typed', context: 'transform', chords: [{ code: 'KeyQ' }] }])).toEqual(KEYMAP);
  });

  it('X and Delete over a loft ring are loft.remove in the loft layer, and its words follow them', () => {
    expect(actionFor(k('KeyX'), ['loft', 'object', 'window'], KEYMAP)).toBe('loft.remove');
    expect(actionFor(k('Delete'), ['loft', 'object', 'window'], KEYMAP)).toBe('loft.remove');
    expect(actionFor(k('KeyX'), OBJECT, KEYMAP)).toBe('object.delete');
    expect(shownOf(row('loft.remove')).endsWith(`${TEXT.keys.orWay}X${TEXT.keys.or}${TEXT.keys.named.delete}${TEXT.keys.context.loft}`)).toBe(true);
    const q = effectiveKeymap([{ action: 'loft.remove', context: 'loft', chords: [{ code: 'KeyQ' }] }]);
    for (const t of [row('loft.remove', q).what, TEXT.model.form.view.takingTip]) {
      expect(withKeys(t, q)).toMatch(/\bQ\b/);
      expect(withKeys(t, q)).not.toContain(`X${TEXT.keys.or}${TEXT.keys.named.delete}`);
    }
  });

  it('Enter applies an open hull tool; the knife, a walk, Play and a text field keep their own Enter', () => {
    const enter = { code: 'Enter', ctrl: false, shift: false, alt: false };
    const act = (s: Partial<Parameters<typeof keyContexts>[0]>) => actionFor(enter, keyContexts({ transforming: false, toolMenu: false, loft: false, mode: 'edit', ...s }), KEYMAP);
    expect(act({})).toBe('tool.apply');
    expect(act({ mode: 'object' })).toBe('tool.apply');
    expect(act({ tool: 'knife' })).toBe('knife.cut');
    expect(act({ transforming: true })).toBe('transform.confirm');
    expect(act({ walking: true })).toBe('walk.keep');
    expect(act({ previewing: true })).toBe('preview.cursor');
    expect(runsFromField('tool.apply')).toBe(false);
  });

  it("tool.cancel is a rebindable row (Esc by default): the measure's, Set scale's and the hull tools' words follow it (controller ruling)", () => {
    expect(row('tool.cancel')).toMatchObject({ context: 'window', chords: [{ code: 'Escape' }], input: 'key' });
    expect(row('tool.cancel').fixed).toBeUndefined();
    expect(actionFor(k('Escape'), OBJECT, KEYMAP)).toBe('tool.cancel');
    expect(actionFor(k('Escape'), EDIT, KEYMAP)).toBe('tool.cancel');
    expect(actionFor(k('Escape'), TRANSFORM, KEYMAP)).toBe('transform.cancel');
    const q = effectiveKeymap([{ action: 'tool.cancel', context: 'window', chords: [{ code: 'KeyQ' }] }]);
    expect(actionFor(k('KeyQ'), OBJECT, q)).toBe('tool.cancel');
    expect(actionFor(k('Escape'), OBJECT, q)).toBeNull();
    for (const t of [TEXT.measure.tip, TEXT.reference.scalePrompt, row('tool.hull').what]) {
      expect(withKeys(t, KEYMAP), t).toContain(esc());
      expect(withKeys(t, q), t).toMatch(/\bQ\b/);
      expect(withKeys(t, q), t).not.toContain(esc());
    }
  });

  it('a text field keeps its editing chords: a fixed list with its reason, kept in the keymap', () => {
    expect(FIELD_CHORDS.chords.map((c) => c.code)).toEqual(['KeyZ', 'KeyY', 'KeyA', 'KeyC', 'KeyX', 'KeyV']);
    expect(FIELD_CHORDS.chords.every((c) => c.ctrl === true)).toBe(true);
    expect(FIELD_CHORDS.fixed).toBe(TEXT.keys.fixed.field);
  });

  it('clashes(KEYMAP) is empty with the mouse rows in, Right-drag beside Right-click', () => {
    expect(clashes(KEYMAP)).toEqual([]);
    expect(KEYMAP.filter((b) => b.chords.some((c) => c.code === 'Mouse2')).map((b) => b.action).sort()).toEqual(['cursor.place', 'nav.orbit', 'nav.pan', 'view.contextMenu']);
  });
});

// ------------------------------------------------------------- no key checked outside the keymap

const SRC = fileURLToPath(new URL('../src', import.meta.url));

/**
 * The letter, digit, function and Delete keys a source names, as KeyboardEvent codes: quoted ('KeyX', "Delete",
 * `F1`), as an object key (KeyX: 0), built from a letter (`Key${…}`), or in a pattern (/^(?:Digit|Numpad)/). Comments
 * are left out. Enter, Escape, Tab, the arrows and the numpad's Enter are not counted: fields and floating menus use them.
 */
function keyCodesIn(source: string): string[] {
  const code = source.replace(/\/\*[\s\S]*?\*\//g, '').replace(/(^|[^:'"`\\])\/\/.*$/gm, '$1');
  const found: string[] = [];
  for (const m of code.matchAll(/['"`](Key[A-Z]|Digit[0-9]|Numpad(?:[0-9]|Decimal|Subtract|Add|Multiply|Divide)|F(?:1[0-2]|[1-9])|Delete)['"`]/g)) found.push(m[1]!);
  for (const m of code.matchAll(/\b(Key[A-Z])\s*:/g)) found.push(m[1]!);
  for (const m of code.matchAll(/Key\$\{/g)) found.push(m[0]);
  for (const m of code.matchAll(/\(\?:Digit\|Numpad\)|\^Digit|\^Numpad|\^Key|\^F\[/g)) found.push(m[0]);
  return found;
}

function sources(dir: string): string[] {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = join(dir, e.name);
    return e.isDirectory() ? sources(p) : e.name.endsWith('.ts') ? [p] : [];
  });
}

/**
 * Spots that check such a key outside shared/keys.ts. None of our own since plan E1 Task 3: the loft's X and Delete are loft.remove,
 * the transform's axis and digit keys its modal rows, and a text field's editing chords FIELD_CHORDS. Preview lets Windows' Alt+F4 through.
 */
const KNOWN_KEY_SPOTS: Readonly<Record<string, readonly string[]>> = { 'renderer/preview/preview-mode.ts': ['F4'] };

describe('keys in a window with no tab (main/empty-window.ts)', () => {
  const press = (code: string, m: { control?: boolean; meta?: boolean; shift?: boolean; alt?: boolean } = {}) => ({
    ...KEY_DOWN, code, control: m.control ?? false, meta: m.meta ?? false, shift: m.shift ?? false, alt: m.alt ?? false,
  });

  it('emptyWindowKey takes Ctrl+N, Ctrl+O and Ctrl+Comma by the keymap, and nothing else (Ctrl+W, Ctrl+Tab, Ctrl+Page Up and Down, F1, plain letters)', () => {
    expect([...EMPTY_WINDOW_ACTIONS]).toEqual(['file.new', 'file.open', 'app.preferences', 'help.claudePane', 'help.checkUpdates', 'help.about']);
    expect(emptyWindowKey(press('KeyN', { control: true }), 'win32', KEYMAP)).toBe('file.new');
    expect(emptyWindowKey(press('KeyO', { control: true }), 'win32', KEYMAP)).toBe('file.open');
    expect(emptyWindowKey(press('Comma', { control: true }), 'win32', KEYMAP)).toBe('app.preferences');
    expect(emptyWindowKey(press('KeyO', { meta: true }), 'darwin', KEYMAP)).toBe('file.open');
    for (const p of [press('KeyW', { control: true }), press('Tab', { control: true }), press('PageUp', { control: true }), press('PageDown', { control: true }), press('F1'), press('KeyN'), press('KeyO'), press('KeyS', { control: true }), press('KeyN', { control: true, shift: true })]) {
      expect(emptyWindowKey(p, 'win32', KEYMAP), p.code).toBeNull();
    }
    // A held key's repeat and its release are not presses.
    expect(emptyWindowKey({ ...press('KeyN', { control: true }), isAutoRepeat: true }, 'win32', KEYMAP)).toBeNull();
    expect(emptyWindowKey({ ...press('KeyN', { control: true }), type: 'keyUp' }, 'win32', KEYMAP)).toBeNull();
    // keyForMain's own list is unchanged: with a tab, Ctrl+O and Ctrl+Comma still go to the page.
    expect(keyForMain(press('KeyO', { control: true }), 'win32', KEYMAP)).toBeNull();
    expect(keyForMain(press('Comma', { control: true }), 'win32', KEYMAP)).toBeNull();
  });

  it('emptyWindowKey follows a rebinding of File › Open to Ctrl+Alt+O', () => {
    const km = effectiveKeymap([{ action: 'file.open', context: 'window', chords: [{ code: 'KeyO', ctrl: true, alt: true }] }]);
    expect(emptyWindowKey(press('KeyO', { control: true, alt: true }), 'win32', km)).toBe('file.open');
    expect(emptyWindowKey(press('KeyO', { control: true }), 'win32', km)).toBeNull();
  });
});

describe('keys are matched in the keymap only', () => {
  it('finds a key code however a source names it, and leaves out comments and the field keys', () => {
    expect(keyCodesIn("if (e.code === 'KeyQ') go();")).toEqual(['KeyQ']);
    expect(keyCodesIn('const k = { KeyW: 1 };')).toEqual(['KeyW']);
    expect(keyCodesIn('if (e.code === "F2" || e.code === `Delete`) x();')).toEqual(['F2', 'Delete']);
    expect(keyCodesIn('const c = `Key${letter}`;')).toEqual(['Key${']);
    expect(keyCodesIn('const m = /^(?:Digit|Numpad)([0-9])$/;')).toEqual(['(?:Digit|Numpad)']);
    expect(keyCodesIn("// 'KeyX' in a comment\n/* 'F1' */ const a = 'Enter', b = 'Escape', c = 'ArrowUp', d = 'NumpadEnter';")).toEqual([]);
    expect(keyCodesIn("const label = 'Delete it';")).toEqual([]);
  });

  it('KNOWN_KEY_SPOTS has none of our own keys and the scan, which now reads src/prefs and src/shell too, passes', () => {
    // A folder that isn't there yet (src/prefs before Task 5) has no sources (pre-flight F20).
    expect(sources(join(SRC, 'no-such-folder'))).toEqual([]);
    const seen: Record<string, string[]> = {};
    // The tab strip's page (src/shell) too: its keys are main's, by the keymap (pre-flight F7).
    expect(sources(join(SRC, 'shell')).length).toBeGreaterThan(0);
    for (const file of [...sources(join(SRC, 'renderer')), ...sources(join(SRC, 'main')), ...sources(join(SRC, 'prefs')), ...sources(join(SRC, 'shell'))]) {
      const codes = keyCodesIn(readFileSync(file, 'utf8'));
      if (codes.length) seen[relative(SRC, file).replaceAll('\\', '/')] = codes;
    }
    for (const [file, codes] of Object.entries(seen)) {
      const known = KNOWN_KEY_SPOTS[file] ?? [];
      expect(codes.filter((c) => !known.includes(c)), `${file} checks a key outside the keymap`).toEqual([]);
    }
    // A known spot that no longer checks a key comes off the list
    for (const file of Object.keys(KNOWN_KEY_SPOTS)) expect(seen[file], `${file} no longer checks a key: take it off KNOWN_KEY_SPOTS`).toBeDefined();
  });
});

describe('plan E1: every action F3 lists has a label, each new action a way without a key, and F1 a line for each row (Task 14)', () => {
  /** Every app menu item's label path and the action it sends, built in object and in edit mode with everything selected and picked. */
  function menuPaths(): { path: string[]; action: string }[] {
    const out: { path: string[]; action: string }[] = [];
    for (const mode of ['object', 'edit'] as const) {
      let sent: string | null = null;
      const walk = (items: MenuItemConstructorOptions[], above: string[]): void => {
        for (const i of items) {
          const path = [...above, String(i.label ?? '')];
          if (Array.isArray(i.submenu)) walk(i.submenu, path);
          else if (i.role === undefined && typeof i.click === 'function' && ((i.type !== 'checkbox' && i.type !== 'radio') || i.label === TEXT.actions['add.asMesh'])) {
            sent = null;
            (i.click as () => void)();
            if (sent !== null) out.push({ path, action: sent });
          }
        }
      };
      walk(menuTemplate({ ...MENU_OPTS, command: (a) => void (sent = a), model: { mode, parts: 2, picked: 2, linked: true } }), []);
    }
    return out;
  }

  it('every action F3 can list in either mode has a short label, so none is dropped from the list for want of one', () => {
    const labelled = (id: string): boolean =>
      id.startsWith('hull.') ? typeof (TEXT.hullTools as Readonly<Record<string, string>>)[id.slice('hull.'.length)] === 'string' : typeof (TEXT.actions as Readonly<Record<string, string>>)[id] === 'string';
    const keyActions = new Set<string>(Object.values(HULL_TOOL_KEYS));
    for (const mode of ['object', 'edit'] as const) {
      const r = registryFor({ mode, parts: 1, picked: 1, linked: false });
      const candidates = new Set<string>([
        ...KEYMAP.filter((b) => b.input !== 'button').map((b) => b.action),
        ...HULL_TOOL_LIST.map((t) => `hull.${t.op}`),
        ...r.registered(),
      ]);
      const listable = [...candidates].filter((id) => id !== 'search.menu' && !keyActions.has(id) && r.available(id as ActionId, mode) !== null);
      expect(listable.length, mode).toBeGreaterThan(30);
      for (const id of listable) expect(labelled(id), `${mode}: ${id} has no label in TEXT.actions or TEXT.hullTools`).toBe(true);
      const entries = searchEntries(r, KEYMAP, mode);
      for (const e of entries) expect(e.label.length, e.id).toBeGreaterThan(0);
      // Every listable action without a mouse row is in the list (the mouse rows' actions are F1's, not F3's).
      const mouse = new Set<string>(KEYMAP.filter((b) => b.input === 'button').map((b) => b.action));
      const shown = new Set<string>(entries.map((e) => e.id));
      const onlyOtherContexts = (id: string): boolean => {
        const rows = KEYMAP.filter((b) => b.action === id);
        return rows.length > 0 && rows.every((b) => b.context !== 'window' && b.context !== mode && b.context !== 'toolMenu');
      };
      for (const id of listable) if (!mouse.has(id) && !onlyOtherContexts(id)) expect(shown.has(id), `${mode}: ${id} is missing from F3`).toBe(true);
    }
  });

  it("each action plan E1 adds is reached without a key by the way its table names, and F1 has its line", () => {
    const { menu } = TEXT;
    const MENU: Readonly<Record<string, readonly string[]>> = {
      'app.preferences': [menu.edit, menu.preferences],
      'search.menu': [menu.edit, menu.search],
      'object.hide': [menu.object, menu.showHide, menu.hideSelected],
      'object.hideUnselected': [menu.object, menu.showHide, menu.hideUnselected],
      'object.showHidden': [menu.object, menu.showHide, menu.showHidden],
      'object.lock': [menu.object, menu.showHide, menu.lockSelected],
      'object.unlockAll': [menu.object, menu.showHide, menu.unlockAll],
      'mesh.hide': [menu.mesh, menu.showHide, menu.hideSelected],
      'mesh.hideUnpicked': [menu.mesh, menu.showHide, menu.hideUnselected],
      'mesh.showHidden': [menu.mesh, menu.showHide, menu.showHidden],
      'view.localView': [menu.view, menu.localView],
      'view.asInGame': [menu.view, menu.asInGame],
      'view.shipState': [menu.view, menu.shipState],
      'view.form': [menu.view, menu.form],
      'view.wireframe': [menu.view, menu.wireframe],
      'view.xray': [menu.view, menu.xray],
      'view.faceOrientation': [menu.view, menu.faceOrientation],
    };
    const HEADER = ['view.asInGame', 'view.form', 'view.wireframe', 'view.xray', 'view.faceOrientation'];
    const WHEEL: Readonly<Record<string, string>> = { 'nav.zoomIn': 'WheelUp', 'nav.zoomOut': 'WheelDown' };
    const paths = menuPaths();
    for (const [action, path] of Object.entries(MENU)) {
      expect(paths.some((p) => p.action === action && p.path.join(' › ') === path.join(' › ')), `${action} at ${path.join(' › ')}`).toBe(true);
    }
    expect(DISPLAY_TOGGLES.map((t) => t[0])).toEqual(HEADER);
    for (const [action, code] of Object.entries(WHEEL)) {
      expect(KEYMAP.filter((b) => b.action === action).map((b) => [b.input, b.chords.map((c) => c.code)]), action).toEqual([['keyOrWheel', [code]]]);
    }
    // F1 has a line for each, and for every row: what F1 shows is the row's way and keys, and what it does.
    const f1 = keyGroups(KEYMAP).flatMap((g) => g.rows);
    expect(f1).toHaveLength(KEYMAP.length);
    for (const b of KEYMAP) {
      const line = { shown: shownOf(b, undefined, KEYMAP), what: withKeys(b.what, KEYMAP) };
      expect(line.shown.length, b.action).toBeGreaterThan(0);
      expect(line.what.length, b.action).toBeGreaterThan(0);
      expect(f1, b.action).toContainEqual(line);
    }
    for (const a of [...Object.keys(MENU), ...Object.keys(WHEEL)]) expect(KEYMAP.some((b) => b.action === a), a).toBe(true);
  });
});

describe('plan E2: each action it adds is reached without a key by the way its table names, listed in F1, and in F3 when it has a key row (Task 14)', () => {
  /** Every app menu item's label path and the action it sends, in either mode (as the E1 table above reads them). */
  function menuPaths(): { path: string[]; action: string }[] {
    const out: { path: string[]; action: string }[] = [];
    for (const mode of ['object', 'edit'] as const) {
      let sent: string | null = null;
      const walk = (items: MenuItemConstructorOptions[], above: string[]): void => {
        for (const i of items) {
          const path = [...above, String(i.label ?? '')];
          if (Array.isArray(i.submenu)) walk(i.submenu, path);
          else if (i.role === undefined && typeof i.click === 'function' && ((i.type !== 'checkbox' && i.type !== 'radio') || i.label === TEXT.actions['add.asMesh'])) {
            sent = null;
            (i.click as () => void)();
            if (sent !== null) out.push({ path, action: sent });
          }
        }
      };
      walk(menuTemplate({ ...MENU_OPTS, command: (a) => void (sent = a), model: { mode, parts: 2, picked: 2, linked: true } }), []);
    }
    return out;
  }

  const { menu, cursor } = TEXT;
  const snap = (mode: string, label: string): string[] => [mode, cursor.snap, label];
  /** The menu route of each E2 action (its path, as the app menu lists it), or the header or mouse way. */
  const MENU: Readonly<Record<string, readonly string[][]>> = {
    'cursor.toSelected': [snap(menu.object, cursor.toSelected), snap(menu.mesh, cursor.toSelected)],
    'cursor.toOrigin': [snap(menu.object, cursor.toOrigin), snap(menu.mesh, cursor.toOrigin)],
    'cursor.toGrid': [snap(menu.object, cursor.toGrid), snap(menu.mesh, cursor.toGrid)],
    'selection.toCursor': [snap(menu.object, cursor.selectionToCursor), snap(menu.mesh, cursor.selectionToCursor)],
    'view.cursorCenterFrame': [[menu.view, cursor.centerFrame]],
    'view.saveImage': [[menu.view, menu.saveImage]],
    'file.import': [[menu.file, menu.import]],
    'file.export': [[menu.file, menu.export]],
    'object.copy': [[menu.edit, menu.copy]],
    'object.paste': [[menu.edit, menu.paste]],
    'object.pastePlain': [[menu.edit, menu.pastePlain]],
    'object.join': [[menu.object, menu.objectJoin]],
    'object.separateLoose': [[menu.object, menu.objectSeparateLoose]],
    'object.joinFlat': [[menu.object, menu.joinFlatFaces]],
    'mesh.joinFaces': [[menu.mesh, menu.joinFaces]],
    'mesh.joinFlat': [[menu.mesh, menu.joinFlatFaces]],
    'mesh.separate': [[menu.mesh, menu.meshSeparate]],
    'mesh.extrude': [[menu.mesh, menu.meshExtrude]],
    'repeat.last': [[menu.edit, menu.repeatLast]],
    'history.list': [[menu.edit, menu.undoHistory]],
    'select.more': [[menu.select, menu.selectMore]],
    'select.less': [[menu.select, menu.selectLess]],
    ...Object.fromEntries(ADD_ENTRIES.filter((e) => e.action.startsWith('add.')).map((e) => [e.action, [[menu.add, TEXT.actions[e.action]]]])),
  };
  const HEADER = ['pivot.median', 'pivot.individual', 'pivot.cursor', 'pivot.active', 'orientation.global', 'orientation.local', 'orientation.normal'];
  /** The actions plan E2 adds (Loft's tool.loft is E1's and sits in the Add menu too). */
  const E2: ActionId[] = [...Object.keys(MENU), ...HEADER, 'snap.menu', 'cursor.place'] as ActionId[];

  it('the table names every action E2 adds, and each is in ACTION_IDS with a label and a TEXT.keymap entry', () => {
    // The seven shapes and Kit Piece, Add › Prop (prop library plan, Task 10), Furniture and the "as Mesh" tick (Systems S2 Task 3).
    expect(ADD_ENTRIES.filter((e) => e.action.startsWith('add.')).map((e) => e.action)).toHaveLength(11);
    for (const a of E2) {
      expect((ACTION_IDS as readonly string[]).includes(a), a).toBe(true);
      expect((TEXT.actions as Readonly<Record<string, string>>)[a]?.length, `${a} has no label`).toBeGreaterThan(0);
      const words = (TEXT.keymap as Readonly<Record<string, { what: string }>>)[a];
      expect(words?.what.length, `${a} has no keymap words`).toBeGreaterThan(0);
    }
    // No E2 id is left out of the table (add.menu, Shift+A's own, is E1's).
    const NEW_PREFIXES = ['add.', 'pivot.', 'orientation.', 'cursor.'];
    for (const a of ACTION_IDS) if (a !== 'add.menu' && NEW_PREFIXES.some((p) => a.startsWith(p))) expect(E2, a).toContain(a);
  });

  it('each menu action is at its menu path and sends its own id', () => {
    const paths = menuPaths();
    for (const [action, routes] of Object.entries(MENU)) {
      for (const path of routes) {
        expect(paths.some((p) => p.action === action && p.path.join(' › ') === path.join(' › ')), `${action} at ${path.join(' › ')}`).toBe(true);
      }
    }
  });

  it("Shift+S's menu is the 3D Cursor submenu of Object and Mesh, and the pivot and orientation choices are the header's", () => {
    const row = (a: string): Binding => KEYMAP.find((b) => b.action === a)!;
    const snapNames = [cursor.toSelected, cursor.toOrigin, cursor.toGrid, cursor.selectionToCursor, TEXT.frame.placeCursor];
    for (const [mode, parts] of [['object', 'parts'], ['edit', 'picked']] as const) {
      const entries = menuEntries({ mode, parts: 2, picked: 2, linked: false }, KEYMAP)!.entries;
      const inSnap = entries.flatMap((e) => (e.kind === 'action' && e.submenu === cursor.snap ? [e.label] : []));
      expect(inSnap, `${mode} ${parts}`).toEqual(snapNames);
    }
    expect(row('snap.menu').chords).toEqual([{ code: 'KeyS', shift: true }]);
    const snapWay = withKeys(row('snap.menu').way ?? '', KEYMAP);
    expect([cursor.snap, chordText({ code: 'KeyS', shift: true })].some((w) => snapWay.includes(w)), snapWay).toBe(true);
    if (!OTHER_WORDS) for (const a of HEADER) expect(withKeys(row(a).way ?? '', KEYMAP), a).toMatch(/in the header/);
    for (const a of HEADER) expect(row(a), a).toMatchObject({ chords: [], input: 'key' });
  });

  it("the cursor's place row is a mouse row: F1 only, never in F3", () => {
    const b = KEYMAP.find((x) => x.action === 'cursor.place')!;
    expect(b.input).toBe('button');
    expect(withKeys(b.way ?? '', KEYMAP)).toContain(cursor.snap);
    for (const mode of ['object', 'edit'] as const) {
      expect(searchEntries(registryFor({ mode, parts: 1, picked: 1, linked: false }), KEYMAP, mode).some((e) => e.id === 'cursor.place'), mode).toBe(false);
    }
  });

  it('F1 has a line for each, the way first, the keys after when it has any', () => {
    const f1 = keyGroups(KEYMAP).flatMap((g) => g.rows);
    for (const a of E2) {
      const b = KEYMAP.find((x) => x.action === a)!;
      const line = { shown: shownOf(b, undefined, KEYMAP), what: withKeys(b.what, KEYMAP) };
      expect(line.shown.length, a).toBeGreaterThan(0);
      expect(f1, a).toContainEqual(line);
      if (b.chords.length > 0 && b.input === 'key') expect(line.shown, a).toContain(TEXT.keys.orWay);
    }
  });

  it('F3 lists each action with a key row in the mode it works in, grayed or not', () => {
    const keyRows = E2.filter((a) => KEYMAP.find((b) => b.action === a)!.input === 'key');
    const inMode = { object: new Set<string>(), edit: new Set<string>() };
    for (const mode of ['object', 'edit'] as const) {
      for (const e of searchEntries(registryFor({ mode, parts: 1, picked: 1, linked: false }), KEYMAP, mode)) inMode[mode].add(e.id);
    }
    for (const a of keyRows) {
      const rows = KEYMAP.filter((b) => b.action === a);
      for (const mode of ['object', 'edit'] as const) {
        const works = rows.some((b) => b.context === 'window' || b.context === mode);
        // The edit-only and object-only rows are listed in their own mode; a window row, in both.
        if (works) expect(inMode[mode].has(a), `${a} is missing from F3 in ${mode} mode`).toBe(true);
      }
    }
  });
});

describe("the UV editor's keys (Surface B Task 4)", () => {
  const UV: KeyContext[] = ['uv', 'window'];
  it("the UV editor's keys are bound in the uv context", () => {
    // Blender's UV editor keys, each in the editor's own layer over the window's.
    const want: [string, { ctrl?: boolean; shift?: boolean; alt?: boolean }, ActionId][] = [
      ['KeyU', {}, 'uv.unwrapMenu'], ['KeyP', {}, 'uv.pin'], ['KeyP', { alt: true }, 'uv.unpin'], ['KeyP', { ctrl: true }, 'uv.pack'],
      ['KeyV', {}, 'uv.stitch'], ['KeyM', {}, 'uv.weldMenu'], ['KeyW', {}, 'uv.align'], ['KeyS', { shift: true }, 'uv.snapMenu'],
      ['KeyL', {}, 'uv.pickIsland'], ['Space', {}, 'uv.pan'], ['Space', { shift: true }, 'tool.menu'], ['Digit1', {}, 'uv.modeCorners'], ['Digit2', {}, 'uv.modeEdges'], ['Digit3', {}, 'uv.modeIslands'],
      // The window's G, R, S, A, Alt+A and B reach the editor through its layer, and Alt+U opens it from anywhere.
      ['KeyG', {}, 'transform.move'], ['KeyR', {}, 'transform.rotate'], ['KeyS', {}, 'transform.scale'], ['KeyA', {}, 'select.all'],
      ['KeyA', { alt: true }, 'select.none'], ['KeyB', {}, 'select.box'], ['KeyU', { alt: true }, 'uv.editor'],
    ];
    for (const [code, mods, a] of want) expect(actionFor(k(code, mods), UV, KEYMAP), `${code} ${JSON.stringify(mods)}`).toBe(a);
    for (const b of KEYMAP.filter((x) => x.action.startsWith('uv.') && x.action !== 'uv.editor' && x.action !== 'uv.unwrapMenu')) expect(b.context, b.action).toBe('uv');
    // In the view the editor's keys do what they did: P is Separate in edit mode, 1 a view in object mode, M Merge.
    expect(actionFor(k('KeyP'), EDIT, KEYMAP)).toBe('mesh.separate');
    expect(actionFor(k('Digit1'), OBJECT, KEYMAP)).toBe('view.front');
    expect(actionFor(k('KeyM'), EDIT, KEYMAP)).toBe('mesh.merge');
    // U is the Unwrap menu in the view's two modes too (R24); Alt+U opens the editor from both.
    expect(actionFor(k('KeyU'), EDIT, KEYMAP)).toBe('uv.unwrapMenu');
    expect(actionFor(k('KeyU'), OBJECT, KEYMAP)).toBe('uv.unwrapMenu');
    expect(actionFor(k('KeyU', { alt: true }), OBJECT, KEYMAP)).toBe('uv.editor');
    // None on the numpad, and no clash anywhere.
    for (const b of KEYMAP.filter((x) => x.action.startsWith('uv.'))) for (const c of b.chords) expect(c.code.startsWith('Numpad'), b.action).toBe(false);
    expect(clashes(KEYMAP)).toEqual([]);
    expect(TEXT.keyGroups['UV editor'].length).toBeGreaterThan(0);
  });
});

describe('the Seams menu key (Surface B Task 5)', () => {
  it('Ctrl+E opens the seam menu in edit mode', () => {
    // Blender's Edge menu key in edit mode, where Mark Seam lives; unbound before (E alone is Extrude).
    expect(actionFor(k('KeyE', { ctrl: true }), EDIT, KEYMAP)).toBe('mesh.seamMenu');
    expect(actionFor(k('KeyE'), EDIT, KEYMAP)).toBe('mesh.extrude');
    expect(KEYMAP.filter((b) => b.action === 'mesh.seamMenu').map((b) => b.context)).toEqual(['edit']);
    expect(actionFor(k('KeyE', { ctrl: true }), OBJECT, KEYMAP)).not.toBe('mesh.seamMenu');
    expect(clashes(KEYMAP)).toEqual([]);
  });
});

describe('the default keys work on a keyboard without a numpad', () => {
  /** The ways a key is asked for: object or edit mode over the window's keys, and each layer on its own. */
  const ASKED: readonly (readonly KeyContext[])[] = [OBJECT, EDIT, ['loft'], TRANSFORM, ['toolMenu'], ['walk'], ['preview'], ['uv', 'window']];
  const onNumpad = (c: Chord): boolean => c.code.startsWith('Numpad');
  /** Whether a chord of `a`'s rows in `km` live in `asked` that `pass` lets through runs `a` there (not taken by another row first). */
  const runs = (km: readonly Binding[], a: ActionId, asked: readonly KeyContext[], pass: (c: Chord) => boolean): boolean =>
    km.some((b) => b.action === a && asked.includes(b.context) && b.chords.some((c) => chordKind(c) === 'key' && pass(c) && actionFor(k(c.code, c), asked, km) === a));

  /**
   * The actions `km` runs from a numpad key with no key off the numpad where that key works (`missing`), and those whose
   * way there is the View pie (`piePassed`): in edit mode 1 and 3 pick points and faces, as Blender's do, so Front and
   * Right have no key of their own off the numpad there. The pie is their way: its key, then the entry's number or the
   * pointer. That is the one exception.
   */
  const numpadOnly = (km: readonly Binding[]): { missing: string[]; piePassed: string[] } => {
    const missing: string[] = [];
    const piePassed: string[] = [];
    for (const asked of ASKED) {
      const numpadActions = new Set(km.filter((b) => asked.includes(b.context) && b.chords.some(onNumpad)).map((b) => b.action));
      for (const a of numpadActions) {
        if (!runs(km, a, asked, onNumpad)) continue; // its numpad key is another row's here
        if (runs(km, a, asked, (c) => !onNumpad(c))) continue;
        const pie = (VIEW_PIE as readonly string[]).includes(a) && runs(km, 'view.pie', asked, (c) => !onNumpad(c));
        (pie ? piePassed : missing).push(`${a} (${asked[0]})`);
      }
    }
    return { missing, piePassed };
  };

  it('every action a numpad key runs by default also has a key off the numpad wherever the numpad key works, or is in the View pie', () => {
    const { missing, piePassed } = numpadOnly(KEYMAP);
    expect(missing).toEqual([]);
    // The pie covers only edit mode's Front and Right, and the UV editor's, where 1 and 3 pick too; everything else has
    // a key of its own.
    expect(piePassed).toEqual(['view.front (edit)', 'view.right (edit)', 'view.front (uv)', 'view.right (uv)']);
  });

  it('the guard names an action left with numpad keys alone, and Front and Right in edit mode once the pie has no key', () => {
    // Local view with Numpad / only, as before this change: named in both modes.
    expect(numpadOnly(effectiveKeymap([{ action: 'view.localView', context: 'window', chords: [{ code: 'NumpadDivide' }] }])).missing).toEqual(['view.localView (object)', 'view.localView (edit)', 'view.localView (uv)']);
    expect(numpadOnly(effectiveKeymap([{ action: 'view.pie', context: 'window', chords: [] }])).missing).toEqual(['view.front (edit)', 'view.right (edit)', 'view.front (uv)', 'view.right (uv)']);
  });

  it('/ is local view in both modes, beside Numpad /, and the menu still shows the numpad key', () => {
    expect(act(k('Slash'), OBJECT)).toBe('view.localView');
    expect(act(k('Slash'), EDIT)).toBe('view.localView');
    expect(KEYMAP.find((b) => b.action === 'view.localView')!.chords).toEqual([{ code: 'NumpadDivide' }, { code: 'Slash' }]);
    expect(keysText(KEYMAP.find((b) => b.action === 'view.localView')!)).toBe(`${TEXT.keys.numpad('/')}${TEXT.keys.or}/`);
    expect(clashes(KEYMAP)).toEqual([]);
    // The pair: / bound to Select All too clashes.
    expect(clashes(effectiveKeymap([{ action: 'select.all', context: 'window', chords: [{ code: 'Slash' }] }])).length).toBeGreaterThan(0);
  });

  it('Ctrl+= and Ctrl+- grow and shrink the pick in edit mode, beside Ctrl+Numpad + and -; plain - still types while moving', () => {
    expect(actionFor(k('Equal', { ctrl: true }), EDIT, KEYMAP)).toBe('select.more');
    expect(actionFor(k('Minus', { ctrl: true }), EDIT, KEYMAP)).toBe('select.less');
    expect(actionFor(k('Equal', { ctrl: true }), OBJECT, KEYMAP)).toBeNull();
    expect(actionFor(k('Minus', { ctrl: true }), OBJECT, KEYMAP)).toBeNull();
    expect(actionFor(k('Minus'), TRANSFORM, KEYMAP)).toBe('transform.typed');
    expect(keysText(KEYMAP.find((b) => b.action === 'select.more')!)).toBe(`${TEXT.keys.ctrl}+${TEXT.keys.numpad('+')}${TEXT.keys.or}${TEXT.keys.ctrl}+=`);
    expect(keysText(KEYMAP.find((b) => b.action === 'select.less')!)).toBe(`${TEXT.keys.ctrl}+${TEXT.keys.numpad('-')}${TEXT.keys.or}${TEXT.keys.ctrl}+-`);
    expect(clashes(KEYMAP)).toEqual([]);
    // The pair: Ctrl+- bound to Merge in edit mode clashes with Select Less.
    expect(clashes(effectiveKeymap([{ action: 'mesh.merge', context: 'edit', chords: [{ code: 'Minus', ctrl: true }] }])).length).toBeGreaterThan(0);
  });

  it('` opens the View pie in both modes; it lists the six views, ortho and Frame Selected in Blender\'s order, and the menu shows it', () => {
    expect(act(k('Backquote'), OBJECT)).toBe('view.pie');
    expect(act(k('Backquote'), EDIT)).toBe('view.pie');
    expect(act(k('Backquote'), TRANSFORM)).toBeNull();
    expect(KEYMAP.find((b) => b.action === 'view.pie')).toMatchObject({ group: 'View', context: 'window', chords: [{ code: 'Backquote' }], input: 'key' });
    expect(menuAccelerator(KEYMAP.find((b) => b.action === 'view.pie')!)).toBe('`');
    expect(shownOf(KEYMAP.find((b) => b.action === 'view.pie')!)).toBe(`${TEXT.menu.view} › ${TEXT.menu.viewPie}${TEXT.keys.orWay}\``);
    expect([...VIEW_PIE]).toEqual(['view.left', 'view.right', 'view.bottom', 'view.top', 'view.front', 'view.back', 'view.ortho', 'view.frameSelected', 'view.walk']);
    expect(clashes(KEYMAP)).toEqual([]);
    // The pair: ` bound to Frame All too clashes.
    expect(clashes(effectiveKeymap([{ action: 'view.frameAll', context: 'window', chords: [{ code: 'Backquote' }] }])).length).toBeGreaterThan(0);
    // View › View Pie… sends it, with its key.
    const sent: string[] = [];
    const view = menuTemplate({ ...MENU_OPTS, command: (a) => void sent.push(a) }).find((m) => m.label === TEXT.menu.view)!.submenu as MenuItemConstructorOptions[];
    const item = (view.find((i) => i.label === TEXT.menu.viewFrom)!.submenu as MenuItemConstructorOptions[]).find((i) => i.label === TEXT.menu.viewPie)!;
    expect(item.accelerator).toBe('`');
    (item.click as () => void)();
    expect(sent).toEqual(['view.pie']);
    // F3 lists it in both modes, with its key.
    for (const mode of ['object', 'edit'] as const) {
      expect(searchEntries(registryFor({ mode, parts: 1, picked: 1, linked: false }), KEYMAP, mode).find((e) => e.id === 'view.pie'), mode).toMatchObject({ label: TEXT.actions['view.pie'], keys: '`', available: true });
    }
  });
});

describe("the keymap's words live in text.ts (controller ruling, Task 14 fix round 1)", () => {
  it("every row's way and what are its action's TEXT.keymap entry, and keys.ts writes none of its own", () => {
    expect(Object.keys(TEXT.keymap).sort()).toEqual([...ACTION_IDS].sort());
    for (const b of KEYMAP) {
      const words: { readonly way?: string; readonly what: string } = TEXT.keymap[b.action as keyof typeof TEXT.keymap];
      expect(b.what, b.action).toBe(words.what);
      expect(b.way, b.action).toBe(words.way);
    }
    // The rows in keys.ts carry ids, contexts and chords: no way or what written there.
    const source = readFileSync(fileURLToPath(new URL('../src/shared/keys.ts', import.meta.url)), 'utf8');
    const rows = source.slice(source.indexOf('const ROWS'), source.indexOf('export const KEYMAP'));
    expect(rows.length).toBeGreaterThan(1000);
    expect(rows).not.toMatch(/\b(?:way|what): /);
  });

  it("F1's group headings are TEXT.keyGroups', one for each group the keymap names", () => {
    expect(Object.keys(TEXT.keyGroups).sort()).toEqual([...new Set(KEYMAP.map((b) => b.group))].sort());
    for (const label of Object.values(TEXT.keyGroups)) expect(label.length).toBeGreaterThan(0);
    // key-list.ts draws the heading from the map, not the group id
    const app = readFileSync(fileURLToPath(new URL('../src/renderer/key-list.ts', import.meta.url)), 'utf8');
    expect(app).toContain('TEXT.keyGroups[g.group]');
    expect(app).not.toMatch(/textContent = g\.group\b/);
  });
});

describe('door builder Task 8: the cuts are reached through the View menu, listed in F1 and F3, with no numpad key', () => {
  it('Floor View, Floor Up, Floor Down, Height Cut and Clipping Box: View menu items, F3 entries in both modes, F1 lines; Page Up, Page Down and Alt+B', () => {
    const { menu } = TEXT;
    const MENU: Readonly<Record<string, string>> = {
      'view.floorView': menu.floorView,
      'floor.up': menu.floorUp,
      'floor.down': menu.floorDown,
      'view.heightCut': menu.heightCut,
      'view.clipBox': menu.clipBox,
    };
    const view = menuTemplate({ ...MENU_OPTS, command: () => undefined, model: { mode: 'object', parts: 0, picked: 0, linked: false } }).find((m) => m.label === menu.view)!.submenu as MenuItemConstructorOptions[];
    const f1 = keyGroups(KEYMAP).flatMap((g) => g.rows);
    for (const [action, label] of Object.entries(MENU)) {
      const item = view.find((i) => i.label === label);
      expect(item, action).toBeDefined();
      // A plain item: the page keeps the state, its status bar and strip show it (pre-flight F7).
      expect(item!.type, action).toBeUndefined();
      let sent: string | null = null;
      (menuTemplate({ ...MENU_OPTS, command: (a) => void (sent = a) }).find((m) => m.label === menu.view)!.submenu as MenuItemConstructorOptions[]).find((i) => i.label === label)!.click!({} as never, undefined, {} as never);
      expect(sent, action).toBe(action);
      for (const mode of ['object', 'edit'] as const) {
        expect(searchEntries(registryFor({ mode, parts: 1, picked: 1, linked: false }), KEYMAP, mode).find((e) => e.id === action)?.label, `${mode}: ${action}`).toBe(TEXT.actions[action as keyof typeof TEXT.actions]);
      }
      const row = KEYMAP.find((b) => b.action === action)!;
      expect(row.context, action).toBe('window');
      expect(row.group, action).toBe('View');
      expect(f1.some((l) => l.shown === shownOf(row, undefined, KEYMAP) && l.shown.includes(label)), action).toBe(true);
    }
    const chords = (a: string): readonly Chord[] => KEYMAP.filter((b) => b.action === a).flatMap((b) => b.chords);
    expect(chords('floor.up')).toEqual([{ code: 'PageUp' }]);
    expect(chords('floor.down')).toEqual([{ code: 'PageDown' }]);
    expect(chords('view.clipBox')).toEqual([{ code: 'KeyB', alt: true }]);
    expect(chords('view.floorView')).toEqual([]);
    expect(chords('view.heightCut')).toEqual([]);
    for (const a of Object.keys(MENU)) for (const c of chords(a)) expect(c.code, a).not.toMatch(/^Numpad/);
    // Alt+B, Page Up and Page Down clash with no other window, object or edit row.
    for (const a of ['floor.up', 'floor.down', 'view.clipBox']) {
      const c = chords(a)[0]!;
      const same = KEYMAP.filter((b) => b.action !== a && ['window', 'object', 'edit'].includes(b.context) && b.chords.some((x) => x.code === c.code && !!x.alt === !!c.alt && !!x.ctrl === !!c.ctrl && !!x.shift === !!c.shift));
      expect(same.map((b) => b.action), a).toEqual([]);
    }
  });
});

describe("door builder Task 8, fix round 1: F1's words follow core and the window's unit", () => {
  it("F1's Floor View line gives the floor view's cut height from core, in the window's unit", () => {
    const line = (u: 'm' | 'ft'): string => keyGroups(KEYMAP, u).flatMap((g) => g.rows).find((r) => r.shown.includes(TEXT.menu.floorView))!.what;
    const ft = api.FLOOR_CUT_ABOVE_FT;
    expect(line('ft')).toContain(`${Number(ft.toFixed(2))} ft`);
    expect(line('m')).toContain(`${Number((ft / FEET_PER_METER).toFixed(2))} m`);
    expect(line('m')).not.toMatch(/\bft\b/);
    // The words in text.ts hold no figure of their own.
    expect(TEXT.keymap['view.floorView'].what).not.toMatch(/\d/);
  });
});

describe('door builder Task 9: Stand here and walk navigation are keymap rows, reached through the View menu and listed in F1', () => {
  const rows = (a: string): Binding[] => KEYMAP.filter((b) => b.action === a);
  const WALK = ['walk.forward', 'walk.back', 'walk.left', 'walk.right', 'walk.up', 'walk.down', 'walk.fast', 'walk.keep', 'walk.cancel'] as const;

  it('Stand Here is Alt+double-click with the left button in object mode; First-Person View is Shift+`; both are View menu items and F3 entries', () => {
    expect(rows('view.standHere')).toEqual([expect.objectContaining({ group: 'View', context: 'object', input: 'button', chords: [{ code: 'Mouse0', alt: true, gesture: 'double' }] })]);
    expect(rows('view.walk')).toEqual([expect.objectContaining({ group: 'View', context: 'window', input: 'key', chords: [{ code: 'Backquote', shift: true }] })]);
    expect(chordText({ code: 'Mouse0', alt: true, gesture: 'double' })).toBe(`${TEXT.keys.alt}+${TEXT.keys.mouse.buttons[0]}-${TEXT.keys.mouse.double}`);
    expect(actionFor(k('Backquote', { shift: true }), OBJECT, KEYMAP)).toBe('view.walk');
    expect(actionFor(k('Backquote', { shift: true }), EDIT, KEYMAP)).toBe('view.walk');
    expect(actionFor(k('Backquote'), OBJECT, KEYMAP)).toBe('view.pie');
    const view = menuTemplate({ ...MENU_OPTS }).find((m) => m.label === TEXT.menu.view)!.submenu as MenuItemConstructorOptions[];
    for (const [action, label] of [['view.standHere', TEXT.menu.standHere], ['view.walk', TEXT.menu.walk]] as const) {
      let sent: string | null = null;
      (menuTemplate({ ...MENU_OPTS, command: (a) => void (sent = a) }).find((m) => m.label === TEXT.menu.view)!.submenu as MenuItemConstructorOptions[]).find((i) => i.label === label)!.click!({} as never, undefined, {} as never);
      expect(sent, action).toBe(action);
      expect(view.some((i) => i.label === label), action).toBe(true);
      const f3 = searchEntries(registryFor({ mode: 'object', parts: 0, picked: 0, linked: false }), KEYMAP, 'object').find((e) => e.id === action);
      expect(f3?.label, action).toBe(TEXT.actions[action]);
      expect(f3?.keys, action).toBe(keysText(rows(action)[0]!));
      const line = keyGroups(KEYMAP).flatMap((g) => g.rows).find((l) => l.shown === shownOf(rows(action)[0]!, undefined, KEYMAP));
      expect(line?.shown, action).toContain(label);
    }
    expect(menuTemplate({ ...MENU_OPTS }).find((m) => m.label === TEXT.menu.view)!.submenu).toEqual(expect.arrayContaining([expect.objectContaining({ label: TEXT.menu.walk, accelerator: 'Shift+`' })]));
  });

  it("the walk rows: WASD, E and Q, either Shift held, Enter and Esc, matched with any modifier held; keep and cancel's buttons are fixed", () => {
    const want: Record<(typeof WALK)[number], string[]> = {
      'walk.forward': ['KeyW'], 'walk.back': ['KeyS'], 'walk.left': ['KeyA'], 'walk.right': ['KeyD'], 'walk.up': ['KeyE'], 'walk.down': ['KeyQ'],
      'walk.fast': ['ShiftLeft', 'ShiftRight'], 'walk.keep': ['Enter', 'NumpadEnter'], 'walk.cancel': ['Escape'],
    };
    for (const a of WALK) {
      expect(rows(a), a).toEqual([expect.objectContaining({ group: 'View', context: 'walk', input: 'key', anyModifiers: true })]);
      expect(rows(a)[0]!.chords.map((c) => c.code), a).toEqual(want[a]);
      expect(actionFor(k(want[a][0]!, { shift: true }), ['walk'], KEYMAP), a).toBe(a);
      // The walk's keys are its own layer: object mode's W is no walk.
      expect(actionFor(k(want[a][0]!), OBJECT, KEYMAP), a).not.toBe(a);
    }
    // Every walk row is rebindable, keep and cancel too, as a transform's confirm and cancel: their mouse buttons are
    // fixed behavior, named in their way.
    for (const a of WALK) expect(rows(a)[0]!.fixed, a).toBeUndefined();
    if (!OTHER_WORDS) {
      expect(TEXT.keymap['walk.keep'].way).toMatch(/left click/i);
      expect(TEXT.keymap['walk.cancel'].way).toMatch(/right click/i);
    }
    expect(shownOf(rows('walk.keep')[0]!)).toBe(`${TEXT.keymap['walk.keep'].way}${TEXT.keys.orWay}${TEXT.keys.named.enter}${TEXT.keys.or}${TEXT.keys.numpad(TEXT.keys.named.enter)}${TEXT.keys.context.walk}`);
    const q = effectiveKeymap([{ action: 'walk.cancel', context: 'walk', chords: [{ code: 'KeyX' }] }]);
    expect(actionFor(k('KeyX'), ['walk'], q)).toBe('walk.cancel');
    expect(actionFor(k('Escape'), ['walk'], q)).toBeNull();
    expect(shownOf(rows('walk.forward')[0]!)).toBe(`W${TEXT.keys.context.walk}`);
    expect(shownOf(rows('walk.fast')[0]!)).toBe(`${TEXT.keys.shift}${TEXT.keys.context.walk}`);
    // F1 lists every walk row; F3 leaves them out, as a running move's keys.
    const f1 = keyGroups(KEYMAP).flatMap((g) => g.rows);
    for (const a of WALK) expect(f1.some((l) => l.shown === shownOf(rows(a)[0]!, undefined, KEYMAP)), a).toBe(true);
    const f3 = searchEntries(registryFor({ mode: 'object', parts: 1, picked: 1, linked: false }), KEYMAP, 'object').map((e) => e.id);
    for (const a of WALK) expect(f3, a).not.toContain(a);
  });

  it('a double and a click on the same button and modifiers do not clash; two doubles do', () => {
    const base = KEYMAP.find((b) => b.action === 'view.standHere')!;
    const click: Binding = { ...base, action: 'select.click', context: 'window', chords: [{ code: 'Mouse0', alt: true, gesture: 'click' }] };
    expect(clashes([base, click])).toEqual([]);
    const twice: Binding = { ...base, action: 'cursor.place', context: 'window', chords: [{ code: 'Mouse0', alt: true, gesture: 'double' }] };
    expect(clashes([base, twice])).toHaveLength(1);
    expect(clashes(KEYMAP)).toEqual([]);
  });
});

describe('the Door menu (door builder plan, Task 11)', () => {
  /** A Mesh, a Room, a door and a lift door, by id. */
  const d = api.applyEdits(api.newDesign('spacecraft', 'Doors'), [
    api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.5, 3, 6]) }),
    api.addRoom({ box: [[40, 0, 0], [60, 16, 12]] }, { name: 'Bridge' }),
    api.addDoor(api.box([20, 0, 0], [20.5, 3, 6])),
    api.addDoor(api.box([30, 0, 0], [30.5, 3, 6]), { access: 2 }),
  ]).design;
  const ofType = (t: string): number[] => d.parts.filter((p) => api.partTypeName(p.type) === t).map((p) => p.id);
  const [mesh] = ofType('Mesh') as [number];
  const [room] = ofType('Room') as [number];
  const [door, lift] = ofType('Door') as [number, number];

  it('door.make: the menu item, F3 and available agree for none, one Mesh, one Room, one door, one lift door, a door and a Mesh', () => {
    const cases: [number[], boolean][] = [[[], false], [[mesh], true], [[room], false], [[door], false], [[lift], false], [[door, mesh], false]];
    for (const [ids, can] of cases) {
      const sel = doorSelection(d, api.EMPTY_COMPANION, ids);
      const r = new ActionRegistry({ status: () => undefined, busy: () => false });
      registerDoorActions(r, { selection: () => doorSelection(d, api.EMPTY_COMPANION, ids), make: () => undefined, editMotion: () => undefined, play: () => undefined });
      const available = r.available('door.make', 'object');
      const f3 = searchEntries(r, KEYMAP, 'object').find((e) => e.id === 'door.make');
      const model = { mode: 'object', parts: ids.length, picked: 0, linked: false, door: sel.kind } as const;
      const menu = menuTemplate({ ...MENU_OPTS, model }).find((m) => m.label === TEXT.menu.movingParts)!.submenu as MenuItemConstructorOptions[];
      const item = menu.find((i) => i.label === TEXT.actions['door.make'])!;
      const what = JSON.stringify(ids);
      expect(available, what).toBe(can ? true : sel.why);
      expect(typeof available === 'string' && available.length > 0, what).toBe(!can);
      expect(f3?.available, what).toBe(available);
      expect(f3?.label, what).toBe(TEXT.actions['door.make']);
      expect(item.enabled, what).toBe(can);
      expect(DOOR_ENTRIES.find((e) => e.action === 'door.make')!.enabledFor.includes(sel.kind), what).toBe(can);
    }
    // On every tab it answers by the selection, and no edit-mode entry runs it.
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    registerDoorActions(r, { selection: () => doorSelection(d, api.EMPTY_COMPANION, [mesh]), make: () => undefined, editMotion: () => undefined, play: () => undefined });
    expect(r.available('door.make', 'object')).toBe(true);
    expect(r.available('door.make', 'edit')).toBeNull();
  });

  it('door.play: the menu item, F3 and available agree for the same selections as door.make, the lift door enabled', () => {
    const cases: [number[], boolean][] = [[[], false], [[mesh], false], [[room], false], [[door], true], [[lift], true], [[door, mesh], false]];
    for (const [ids, can] of cases) {
      const sel = doorSelection(d, api.EMPTY_COMPANION, ids);
      const r = new ActionRegistry({ status: () => undefined, busy: () => false });
      let played = 0;
      registerDoorActions(r, { selection: () => doorSelection(d, api.EMPTY_COMPANION, ids), make: () => undefined, editMotion: () => undefined, play: () => void played++ });
      const available = r.available('door.play', 'object');
      const f3 = searchEntries(r, KEYMAP, 'object').find((e) => e.id === 'door.play');
      const model = { mode: 'object', parts: ids.length, picked: 0, linked: false, door: sel.kind } as const;
      const menu = menuTemplate({ ...MENU_OPTS, model }).find((m) => m.label === TEXT.menu.movingParts)!.submenu as MenuItemConstructorOptions[];
      const item = menu.find((i) => i.label === TEXT.actions['door.play'])!;
      const what = JSON.stringify(ids);
      expect(available, what).toBe(can ? true : TEXT.door.playNeedsDoor);
      expect(f3?.available, what).toBe(available);
      expect(f3?.label, what).toBe(TEXT.actions['door.play']);
      expect(item.enabled, what).toBe(can);
      expect(DOOR_ENTRIES.find((e) => e.action === 'door.play')!.enabledFor.includes(sel.kind), what).toBe(can);
      if (can) {
        r.run('door.play', 'object');
        expect(played, what).toBe(1);
      }
    }
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    registerDoorActions(r, { selection: () => doorSelection(d, api.EMPTY_COMPANION, [door]), make: () => undefined, editMotion: () => undefined, play: () => undefined });
    expect(r.available('door.play', 'object')).toBe(true);
    expect(r.available('door.play', 'edit')).toBeNull();
    const row = KEYMAP.find((b) => b.action === 'door.play')!;
    expect(row).toMatchObject({ context: 'object', chords: [], input: 'key' });
    expect(shownOf(row)).toBe(`${TEXT.menu.movingParts} › ${TEXT.menu.headDoor} › ${TEXT.actions['door.play']}`);
  });

  it('door.editMotion: the menu item, F3 and available agree for the same selections, a lift door unavailable with the lift reason', () => {
    const cases: [number[], true | string][] = [
      [[], TEXT.door.editNeedsDoor],
      [[mesh], TEXT.door.editNeedsDoor],
      [[room], TEXT.door.editNeedsDoor],
      [[door], true],
      [[lift], TEXT.door.isLiftDoor],
      [[door, mesh], TEXT.door.editNeedsDoor],
    ];
    for (const [ids, can] of cases) {
      const sel = doorSelection(d, api.EMPTY_COMPANION, ids);
      const r = new ActionRegistry({ status: () => undefined, busy: () => false });
      let edited = 0;
      registerDoorActions(r, { selection: () => doorSelection(d, api.EMPTY_COMPANION, ids), make: () => undefined, editMotion: () => void edited++, play: () => undefined });
      const available = r.available('door.editMotion', 'object');
      const f3 = searchEntries(r, KEYMAP, 'object').find((e) => e.id === 'door.editMotion');
      const model = { mode: 'object', parts: ids.length, picked: 0, linked: false, door: sel.kind } as const;
      const menu = menuTemplate({ ...MENU_OPTS, model }).find((m) => m.label === TEXT.menu.movingParts)!.submenu as MenuItemConstructorOptions[];
      const item = menu.find((i) => i.label === TEXT.menu.editMotion)!;
      const what = JSON.stringify(ids);
      expect(available, what).toBe(can);
      expect(f3?.available, what).toBe(available);
      expect(f3?.label, what).toBe(TEXT.actions['door.editMotion']);
      expect(item.enabled, what).toBe(can === true);
      expect(DOOR_ENTRIES.find((e) => e.action === 'door.editMotion')!.enabledFor.includes(sel.kind), what).toBe(can === true);
      r.run('door.editMotion', 'object');
      expect(edited, what).toBe(can === true ? 1 : 0);
    }
    // The lift door: the same reason Make Door gives it, from doorSelection.
    expect(doorSelection(d, api.EMPTY_COMPANION, [lift])).toEqual({ kind: 'liftDoor', why: TEXT.door.isLiftDoor });
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    registerDoorActions(r, { selection: () => doorSelection(d, api.EMPTY_COMPANION, [door]), make: () => undefined, editMotion: () => undefined, play: () => undefined });
    expect(r.available('door.editMotion', 'object')).toBe(true);
    expect(r.available('door.editMotion', 'edit')).toBeNull();
    const row = KEYMAP.find((b) => b.action === 'door.editMotion')!;
    expect(row).toMatchObject({ context: 'object', chords: [], input: 'key' });
    expect(shownOf(row)).toBe(`${TEXT.menu.movingParts} › ${TEXT.menu.headDoor} › ${TEXT.menu.editMotion}`);
  });

  it('the Door menu holds Make Door from Selection, with no default key, and F1 names the menu as its way', () => {
    const tops = (mode: 'object' | 'edit' | null) => menuTemplate({ ...MENU_OPTS, model: mode === null ? null : { mode, parts: 1, picked: 0, linked: false, door: 'leaves' } });
    const moving = tops('object').find((m) => m.label === TEXT.menu.movingParts)!.submenu as MenuItemConstructorOptions[];
    // Under its heading, a grayed item.
    expect(moving[0]).toMatchObject({ label: TEXT.menu.headDoor, enabled: false });
    const door = moving.slice(1, 1 + DOOR_ENTRIES.length);
    expect(door.map((i) => i.label)).toEqual(DOOR_ENTRIES.map((e) => e.label));
    // Each reads as its action; Edit Motion… opens a panel, so its menu item ends in … and its action's label doesn't.
    expect(DOOR_ENTRIES.map((e) => e.label)).toEqual(DOOR_ENTRIES.map((e) => (e.action === 'door.editMotion' ? TEXT.menu.editMotion : TEXT.actions[e.action])));
    expect(TEXT.menu.editMotion).toBe(`${TEXT.actions['door.editMotion']}…`);
    expect(door.map((i) => i.accelerator)).toEqual(DOOR_ENTRIES.map(() => undefined));
    expect(door[0]!.accelerator).toBeUndefined();
    const inEdit = tops('edit').find((m) => m.label === TEXT.menu.movingParts)!.submenu as MenuItemConstructorOptions[];
    expect(inEdit.every((i) => i.enabled === false)).toBe(true);
    expect(tops(null).map((m) => m.label)).not.toContain(TEXT.menu.movingParts);
    // A door state the page left out reads as none: Make is grayed.
    const unsaid = menuTemplate({ ...MENU_OPTS, model: { mode: 'object', parts: 1, picked: 0, linked: false } }).find((m) => m.label === TEXT.menu.movingParts)!.submenu as MenuItemConstructorOptions[];
    expect(unsaid[1]!.enabled).toBe(false);
    const row = KEYMAP.find((b) => b.action === 'door.make')!;
    expect(row).toMatchObject({ context: 'object', chords: [], input: 'key' });
    expect(shownOf(row)).toBe(`${TEXT.menu.movingParts} › ${TEXT.menu.headDoor} › ${TEXT.actions['door.make']}`);
  });
});

describe('door builder Task 16: the view actions and the Door menu agree in every state the window can be in', () => {
  const VIEW = ['view.floorView', 'floor.up', 'floor.down', 'view.heightCut', 'view.clipBox', 'view.standHere', 'view.walk'] as const;
  const WALK = ['walk.forward', 'walk.back', 'walk.left', 'walk.right', 'walk.up', 'walk.down', 'walk.fast', 'walk.keep', 'walk.cancel'] as const;
  /** No design open or off the Model tab (mode null), edit mode and object mode. */
  const STATES = [null, 'edit', 'object'] as const;
  const state = (mode: (typeof STATES)[number]) => ({ mode, parts: mode === null ? 0 : 1, picked: mode === null ? 0 : 1, linked: false }) as never;

  it('each view action has a way in TEXT.keymap that names the View menu or its key, an F1 line and an F3 entry; the menu, F3 and available agree', () => {
    const f1 = keyGroups(KEYMAP).flatMap((g) => g.rows);
    for (const action of VIEW) {
      const way = TEXT.keymap[action].way;
      const rows = KEYMAP.filter((b) => b.action === action);
      expect(rows.length, action).toBeGreaterThan(0);
      // The way is a key, or the View menu when no key is set.
      const keyed = rows.some((b) => b.chords.length > 0);
      if (!keyed) expect(way ?? '', action).toMatch(new RegExp(TEXT.menu.view));
      expect(f1.some((l) => l.shown === shownOf(rows[0]!, undefined, KEYMAP)), `${action}: F1`).toBe(true);
      for (const mode of STATES) {
        const menu = menuTemplate({ ...MENU_OPTS, model: mode === null ? null : { mode, parts: 1, picked: 1, linked: false } }).find((m) => m.label === TEXT.menu.view)!.submenu as MenuItemConstructorOptions[];
        const item = menu.find((i) => i.label === TEXT.menu[MENU_KEY[action]]);
        expect(item, `${mode}: ${action} menu item`).toBeDefined();
        const r = registryFor(state(mode));
        const asked = mode === 'edit' ? 'edit' : 'object';
        const available = r.available(action, asked);
        const f3 = searchEntries(r, KEYMAP, asked).find((e) => e.id === action);
        // Stand Here is object mode's: edit mode has no F3 entry and no handler, and the menu item is grayed there.
        const objectOnly = action === 'view.standHere' && mode === 'edit';
        expect(f3 !== undefined, `${mode}: ${action} F3`).toBe(!objectOnly);
        if (f3) expect(f3.available, `${mode}: ${action}`).toBe(available);
        // The menu item is enabled exactly where the action can run.
        expect(item!.enabled !== false, `${mode}: ${action} menu vs available`).toBe(available === true);
      }
    }
    // Floor view and the others work with no design open: nothing says "no".
    expect(registryFor(state(null)).available('view.floorView', 'object')).toBe(true);
  });

  it('the walk rows are in F1 with their own way and stay out of F3, in every state', () => {
    const f1 = keyGroups(KEYMAP).flatMap((g) => g.rows);
    for (const a of WALK) {
      const row = KEYMAP.find((b) => b.action === a)!;
      expect(row.context, a).toBe('walk');
      expect(TEXT.keymap[a].what.length, a).toBeGreaterThan(0);
      expect(f1.some((l) => l.shown === shownOf(row, undefined, KEYMAP)), `${a}: F1`).toBe(true);
      for (const mode of ['object', 'edit'] as const) {
        expect(searchEntries(registryFor(state(mode)), KEYMAP, mode).map((e) => e.id), `${mode}: ${a}`).not.toContain(a);
      }
    }
  });

  it('Moving Parts is grayed whole in edit mode and gone with no design open; in object mode the doors lead it', () => {
    const edit = menuTemplate({ ...MENU_OPTS, model: { mode: 'edit', parts: 1, picked: 1, linked: false, door: 'leaves' } }).find((m) => m.label === TEXT.menu.movingParts)!.submenu as MenuItemConstructorOptions[];
    expect(edit.every((i) => i.enabled === false)).toBe(true);
    expect(menuTemplate({ ...MENU_OPTS, model: null }).map((m) => m.label)).not.toContain(TEXT.menu.movingParts);
    const moving = menuTemplate({ ...MENU_OPTS, model: { mode: 'object', parts: 1, picked: 0, linked: false, door: 'leaves' } }).find((m) => m.label === TEXT.menu.movingParts)!.submenu as MenuItemConstructorOptions[];
    expect(moving.slice(1, 1 + DOOR_ENTRIES.length).map((i) => i.label)).toEqual(DOOR_ENTRIES.map((e) => e.label));
    // The actions answer by the selection on every tab, and edit mode has none of them.
    const page = new ActionRegistry({ status: () => undefined, busy: () => false });
    registerDoorActions(page, { selection: () => ({ kind: 'leaves', why: null }), make: () => undefined, editMotion: () => undefined, play: () => undefined });
    expect(page.available('door.make', 'object')).toBe(true);
    expect(page.available('door.editMotion', 'object')).toBe(TEXT.door.editNeedsDoor);
    expect(page.available('door.play', 'object')).toBe(TEXT.door.playNeedsDoor);
    for (const a of ['door.make', 'door.editMotion', 'door.play'] as const) expect(page.available(a, 'edit'), a).toBeNull();
  });
});

/** The View menu's label key for each view action. */
const MENU_KEY = {
  'view.floorView': 'floorView', 'floor.up': 'floorUp', 'floor.down': 'floorDown', 'view.heightCut': 'heightCut',
  'view.clipBox': 'clipBox', 'view.standHere': 'standHere', 'view.walk': 'walk',
} as const;

describe('the prop pass: each prop action is reachable, listed, and enabled the same way everywhere (prop library plan, Task 16)', () => {
  const PROP_ACTIONS = ['add.prop', 'object.pastePlain', 'prop.make', 'prop.update', 'prop.dissolve', 'prop.makeLocal', 'prop.revert', 'library.open', 'library.reload', 'library.relocate'] as const;
  type PropAction = (typeof PROP_ACTIONS)[number];

  /** This file's own copy of the plan's fixture: a library of one prop (a table: top and leg) beside a free part, and a ship with the table placed. */
  function fixture() {
    let lib = api.newDesign('spacecraft', 'Props');
    lib = api.applyEdits(lib, [
      api.addPartOfType('Mesh', { faces: api.box([0, 0, 2.5], [4, 2, 3]) }),
      api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.3, 0.3, 2.5]) }),
      api.addPartOfType('Mesh', { faces: api.box([10, 0, 0], [11, 1, 3]) }),
    ]).design;
    const libDoc = new api.DesignDocument(lib as never, { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-test', next: 1, props: {} } } } as never);
    const [top, leg, free] = lib.parts.map((p) => p.id) as [number, number, number];
    libDoc.apply(api.commandOfCompanionEdit(api.makeProp('Table', [top, leg])) as never);
    const input: api.LibraryInput = { design: libDoc.design as unknown as api.Design, companion: libDoc.companion as unknown as api.Companion, path: 'Props.SoH' };
    const ship = new api.DesignDocument(api.applyEdit(api.newDesign('spacecraft', 'Ship'), api.addPartOfType('Hull', { faces: api.box([30, 30, 0], [32, 32, 2]) })).design as never);
    const plain = (ship.design as unknown as api.Design).parts[0]!.id;
    ship.apply(api.commandOf(api.placeProps(input, [{ prop: 'prop-1', matrix: api.translation([0, 10, 0]), roomGroup: null }])) as never);
    const placedD = ship.design as unknown as api.Design;
    const placedParts = placedD.parts.map((p) => p.id).filter((id) => id !== plain);
    const bare = api.applyEdit(api.newDesign('spacecraft', 'Bare'), api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [1, 1, 1]) })).design;
    return {
      lib: { d: input.design, c: input.companion, top, leg, free },
      placed: { d: placedD, c: ship.companion as unknown as api.Companion, parts: placedParts, plain },
      bare: { d: bare, c: api.EMPTY_COMPANION, plain: bare.parts[0]!.id },
    };
  }
  const F = fixture();

  interface Scene {
    readonly mode: 'object' | 'edit' | null;
    readonly d: api.Design;
    readonly c: api.Companion;
    readonly ids: readonly number[];
    readonly libs: { project: boolean; relocatable: boolean };
    readonly clip: boolean;
    /** The actions that can run here. */
    readonly runs: readonly PropAction[];
  }
  const OPEN = { project: true, relocatable: false };
  const SCENES: Record<string, Scene> = {
    // The menu of a window with no design. (Every other scene holds on every tab: nothing refuses by a tab.)
    'no design open': { mode: null, d: F.bare.d, c: F.bare.c, ids: [], libs: OPEN, clip: false, runs: ['library.open'] },
    'no project folder': { mode: 'object', d: F.bare.d, c: F.bare.c, ids: [], libs: { project: false, relocatable: false }, clip: true, runs: ['add.prop', 'object.pastePlain'] },
    'a plain design': { mode: 'object', d: F.bare.d, c: F.bare.c, ids: [F.bare.plain], libs: OPEN, clip: true, runs: ['add.prop', 'object.pastePlain', 'library.open'] },
    'a library, a free part': { mode: 'object', d: F.lib.d, c: F.lib.c, ids: [F.lib.free], libs: OPEN, clip: true, runs: ['add.prop', 'object.pastePlain', 'prop.make', 'library.open'] },
    'a library, a part of a prop': { mode: 'object', d: F.lib.d, c: F.lib.c, ids: [F.lib.leg], libs: OPEN, clip: true, runs: ['add.prop', 'object.pastePlain', 'prop.update', 'prop.dissolve', 'library.open'] },
    'a library, a part of a prop and a free part': { mode: 'object', d: F.lib.d, c: F.lib.c, ids: [F.lib.leg, F.lib.free], libs: OPEN, clip: true, runs: ['add.prop', 'object.pastePlain', 'prop.update', 'library.open'] },
    'a library, nothing selected': { mode: 'object', d: F.lib.d, c: F.lib.c, ids: [], libs: OPEN, clip: true, runs: ['add.prop', 'object.pastePlain', 'library.open'] },
    'a placed prop, a part': { mode: 'object', d: F.placed.d, c: F.placed.c, ids: [F.placed.parts[0]!], libs: OPEN, clip: true, runs: ['add.prop', 'object.pastePlain', 'prop.makeLocal', 'library.open', 'library.reload'] },
    'a missing library': { mode: 'object', d: F.placed.d, c: F.placed.c, ids: [F.placed.plain], libs: { project: true, relocatable: true }, clip: true, runs: ['add.prop', 'object.pastePlain', 'library.open', 'library.reload', 'library.relocate'] },
    'edit mode': { mode: 'edit', d: F.placed.d, c: F.placed.c, ids: [F.placed.parts[0]!], libs: OPEN, clip: true, runs: ['library.open', 'library.reload'] },
  };

  /** Everything one scene answers: the app menu's entry, the action's availability and F3's, for each prop action. */
  function ask(s: Scene) {
    const props = s.mode === 'object' ? propMenuState(s.d, s.c, s.ids, s.libs) : { ...NO_PROPS, ...s.libs, anyPlaced: Object.keys(api.placedPropsOf(s.c).placed).length > 0 };
    const state = { mode: s.mode, parts: s.ids.length, picked: 0, linked: false, props };
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    const ready = s.mode !== null;
    registerPropActions(r, { design: () => s.d, companion: () => s.c, ids: () => s.ids, make: () => undefined, update: () => undefined, dissolve: () => undefined, makeLocal: () => undefined, revert: () => undefined });
    registerLibraryActions(r, { project: () => s.libs.project, open: () => undefined, anyPlaced: () => props.anyPlaced, relocatable: () => s.libs.relocatable, reload: () => undefined, relocate: () => undefined });
    registerAddActions(r, () => undefined, () => api.libraryOf(s.c) !== null);
    registerClipActions(r, { host: () => ({}), selected: () => s.ids, name: () => 'x', dirty: () => false, copy: async () => true, paste: async () => null, hasClip: () => s.clip, modelTab: () => ready, select: () => undefined, status: () => undefined } as never);
    const walk = (items: MenuItemConstructorOptions[], label: string): MenuItemConstructorOptions[] => (items.find((i) => i.label === label)?.submenu ?? []) as MenuItemConstructorOptions[];
    const bar = menuTemplate({ ...MENU_OPTS, clip: s.clip, model: state });
    const top = (label: string): MenuItemConstructorOptions[] => walk(bar, label);
    const objectEntries = s.mode === 'object' ? menuEntries(state, KEYMAP)?.entries ?? [] : [];
    const inMenu = (a: PropAction): { on: boolean; why: string | null } | null => {
      let item: MenuItemConstructorOptions | undefined;
      if (a === 'add.prop') item = top(TEXT.menu.add).find((i) => i.label === TEXT.actions[a]);
      else if (a === 'object.pastePlain') item = top(TEXT.menu.edit).find((i) => i.label === TEXT.menu.pastePlain);
      else if (a.startsWith('library.')) item = walk(top(TEXT.menu.file), TEXT.menu.propLibrary).find((i) => i.label === (a === 'library.relocate' ? TEXT.menu.relocateLibrary : TEXT.actions[a]));
      else {
        const e = objectEntries.find((x) => x.kind === 'action' && x.action === a);
        if (e === undefined || e.kind !== 'action') return null;
        // The native Object › Prop entry grays as the right-click menu's entry does (both from menuEntries).
        const native = walk(top(TEXT.menu.object), TEXT.menu.prop).find((i) => i.label === TEXT.actions[a]);
        expect(native?.enabled !== false, `${a}: native and right-click menus`).toBe(e.enabled);
        return { on: e.enabled, why: e.enabled ? null : (e.why ?? null) };
      }
      return item === undefined ? null : { on: item.enabled !== false, why: null };
    };
    const f3 = (mode: 'object' | 'edit', a: PropAction) => searchEntries(r, KEYMAP, mode).find((e) => e.id === a);
    return { r, inMenu, f3 };
  }

  it('each action has an id, a label, a way naming its menu or key, an F1 line and an F3 entry', () => {
    const f1 = keyGroups(KEYMAP).flatMap((g) => g.rows);
    const { r } = ask(SCENES['a placed prop, a part']!);
    for (const a of PROP_ACTIONS) {
      expect(ACTION_IDS, a).toContain(a);
      expect(TEXT.actions[a].length, a).toBeGreaterThan(0);
      expect(TEXT.keymap[a].what.length, a).toBeGreaterThan(0);
      const row = KEYMAP.find((b) => b.action === a)!;
      expect(row, a).toBeDefined();
      expect(row.way ?? '', `${a}: way`).toMatch(/›/);
      expect(f1, a).toContainEqual({ shown: shownOf(row, undefined, KEYMAP), what: withKeys(row.what, KEYMAP) });
      expect(searchEntries(r, KEYMAP, 'object').find((e) => e.id === a)?.label, `${a}: F3`).toBe(TEXT.actions[a]);
    }
    // Paste as Plain Copy is the only one with a key, and it names it after the way.
    expect(KEYMAP.filter((b) => PROP_ACTIONS.includes(b.action as PropAction) && b.chords.length > 0).map((b) => b.action)).toEqual(['object.pastePlain']);
    expect(shownOf(KEYMAP.find((b) => b.action === 'object.pastePlain')!, undefined, KEYMAP)).toContain(TEXT.keys.orWay);
  });

  it('no chord a prop action has is on the numpad', () => {
    for (const b of KEYMAP.filter((x) => PROP_ACTIONS.includes(x.action as PropAction))) {
      for (const c of b.chords) expect(c.code, b.action).not.toMatch(/Numpad/);
    }
  });

  it('F3 lists the object mode actions in object mode only and the library actions in both modes', () => {
    const scene = SCENES['a placed prop, a part']!;
    const { f3 } = ask(scene);
    for (const a of PROP_ACTIONS) {
      expect(f3('object', a), `object: ${a}`).toBeDefined();
      expect(f3('edit', a) !== undefined, `edit: ${a}`).toBe(a.startsWith('library.'));
    }
  });

  for (const [name, scene] of Object.entries(SCENES)) {
    it(`${name}: the menu, F3 and the action agree on each prop action, and say why not the same way`, () => {
      const { r, inMenu, f3 } = ask(scene);
      for (const a of PROP_ACTIONS) {
        const can = scene.runs.includes(a);
        const objectMode = scene.mode === 'object';
        const designOpen = scene.mode !== null;
        const got = r.available(a, scene.mode === 'edit' ? 'edit' : 'object');
        const edit = r.available(a, 'edit');
        const entry = f3(scene.mode === 'edit' ? 'edit' : 'object', a);
        const menu = inMenu(a);
        if (a.startsWith('library.')) {
          // Window actions: the same answer in either mode; the menu is in the File menu always.
          expect(edit, `${name}: ${a}`).toEqual(got);
          expect(menu, `${name}: ${a} menu`).not.toBeNull();
          expect(got === true, `${name}: ${a} runs`).toBe(can);
          expect(menu!.on, `${name}: ${a} menu`).toBe(can);
          expect(entry?.available, `${name}: ${a} F3`).toEqual(got);
        } else if (!designOpen) {
          // No design: no menu entry, and no page whose actions or F3 could answer.
          // (Paste as Plain Copy stays in the Edit menu, grayed.)
          if (a === 'object.pastePlain') expect(menu?.on, `${name}: ${a} menu`).toBe(false);
          else expect(menu, `${name}: ${a} menu`).toBeNull();
        } else if (!objectMode) {
          // Edit mode: no entry in the Mesh menu, nothing to run, and F3 doesn't list them. (The Add menu stays, grayed.)
          expect(got, `${name}: ${a}`).toBeNull();
          expect(edit, `${name}: ${a}`).toBeNull();
          expect(entry, `${name}: ${a} F3`).toBeUndefined();
          if (a === 'object.pastePlain' || a === 'add.prop') expect(menu?.on, `${name}: ${a} menu`).toBe(false);
          else expect(menu, `${name}: ${a} menu`).toBeNull();
        } else {
          expect(got === true, `${name}: ${a} runs`).toBe(can);
          expect(entry?.available, `${name}: ${a} F3`).toEqual(got);
          // The app menu, the right-click menu and F3 agree exactly with the action: on where it runs, grayed where it refuses.
          expect(menu, `${name}: ${a} menu`).not.toBeNull();
          expect(menu!.on, `${name}: ${a} menu`).toBe(can);
          // Not running says why in words, the same words in the action, F3 and (where the menu gives one) the menu.
          if (!can) {
            expect(typeof got, `${name}: ${a} says why`).toBe('string');
            expect((got as string).length, `${name}: ${a} says why`).toBeGreaterThan(0);
            if (menu!.why !== null) expect(menu!.why, `${name}: ${a} why`).toBe(got);
          }
        }
      }
    });
  }
});
