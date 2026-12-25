// SPDX-License-Identifier: MIT
// Preview's keys against the game's own two tables: each key as the game has it, pressed here, comes to the wish that is that control of the game's.
import { describe, expect, it } from 'vitest';
import { PREVIEW_HELD as H, type PreviewDoes, type PreviewPrompt } from '@drydock-soh/core-rs';
import { escape, eyesOf, leftBehind, lockLost, overWindow } from '../src/renderer/preview/leaving';
import { shiftStays, Wishes } from '../src/renderer/preview/wishes';
import { clashText, editorRows } from '../src/prefs/keymap-editor';
import { actionFor, clashes, KEYMAP, keymapOf, settingsKeymap, withKeys, type ActionId, type Chord, type KeyOverride, type KeySet } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';

type Key = readonly [code: string, modifier?: 'shift' | 'ctrl'];
/** What a control of the game's is here: keys held, one thing done, or an action of the page's own. */
type Means = { readonly held: number } | { readonly does: PreviewDoes } | { readonly action: ActionId };

const DOOR: PreviewPrompt = { kind: 'door', part: 4, open: false, locked: false, jammed: false, lift: null, byUse: true };

/**
 * The controls Preview has, by hand from the game: its name, its key in s_PersonDefaults (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:101-330)
 * or s_ViewDefaults (src/lib/designer/core/audesignerview.cpp:286-420), and in s_PersonModern (daperson.cpp:367-412) or s_ViewModern (audesignerview.cpp:648-659)
 * where that has another; null is Qt::Key_unknown.
 */
const GAME: readonly (readonly [control: string, means: Means, classic: Key | null, modern?: Key | null])[] = [
  ['CI_MoveForwardContinuously', { does: { kind: 'keep' } }, ['KeyQ']],
  ['CI_MoveForward', { held: H.forward }, ['KeyW']],
  ['CI_MoveBackward', { held: H.back }, ['KeyS']],
  ['CI_MoveLeft', { held: H.left }, ['KeyA']],
  ['CI_MoveRight', { held: H.right }, ['KeyD']],
  ['CI_MoveUp', { held: H.up }, ['KeyC'], ['Space']],
  ['CI_MoveDown', { held: H.down }, ['KeyZ'], ['KeyC']],
  ['CI_Run', { held: H.run }, ['ShiftLeft']],
  ['CI_BrakeOrJump', { held: H.brakeOrJump }, ['Space'], null],
  ['CI_Brake', { held: H.brake }, null, ['KeyX']],
  ['CI_Jump', { held: H.jump }, null, ['Space']],
  ['CI_Crouch', { held: H.crouch }, ['CapsLock'], ['KeyC']],
  ['CI_ProneStandToggle', { does: { kind: 'prone' } }, ['KeyX'], ['KeyZ']],
  ['CI_SitStandToggle', { does: { kind: 'sit' } }, ['KeyS', 'shift'], ['KeyX']],
  ['CI_EnterExit', { does: { kind: 'use' } }, ['KeyE']],
  ['CI_FireItem', { action: 'preview.fire' }, ['KeyF'], null],
  ['CI_UseItem', { does: { kind: 'light' } }, ['KeyU'], ['KeyF']],
  ['CI_DoorOpen', { does: { kind: 'door', part: 4 } }, ['KeyO']],
  ['CI_DoorLockToggle', { does: { kind: 'lock', part: 4 } }, ['KeyO', 'shift']],
  ['CI_RoomLightsBrighter', { does: { kind: 'lights', brighter: true } }, ['KeyL', 'shift']],
  ['CI_RoomLightsDarker', { does: { kind: 'lights', brighter: false } }, ['KeyK', 'shift']],
  ['CI_InputModeToggle', { action: 'preview.cursor' }, ['Enter']],
  ['CI_InputModeHandTemporary', { action: 'preview.hand' }, ['ControlLeft'], ['AltLeft']],
  ['CI_FirstThirdPersonViewToggle', { action: 'preview.view' }, ['Backspace', 'shift']],
  ['CI_TopDownViewToggle', { action: 'preview.above' }, ['Backspace']],
  ['CI_ViewDistanceDecrease', { action: 'preview.viewNearer' }, ['BracketLeft']],
  ['CI_ViewDistanceIncrease', { action: 'preview.viewFarther' }, ['BracketRight']],
  ['CI_ViewAngleDecrease', { action: 'preview.viewAngleDown' }, ['BracketLeft', 'ctrl']],
  ['CI_ViewAngleIncrease', { action: 'preview.viewAngleUp' }, ['BracketRight', 'ctrl']],
  ['CI_HudIntensityDecrease', { action: 'preview.hudDimmer' }, ['Comma']],
  ['CI_HudIntensityIncrease', { action: 'preview.hudBrighter' }, ['Period']],
  ['CI_MessageIntensity', { action: 'preview.chat' }, ['Slash']],
  ['CI_ScreenElementsToggle', { action: 'preview.screen' }, ['Escape', 'shift']],
];
const SETS: readonly KeySet[] = ['classic', 'modern'];

/** The key as the page reads it, and the wish it makes. */
function press(set: KeySet, [code, modifier]: Key, own: readonly KeyOverride[] = []): { action: ActionId | null; held: number; does: readonly PreviewDoes[] } {
  const shift = modifier === 'shift' || code.startsWith('Shift');
  const action = actionFor({ code, ctrl: modifier === 'ctrl' || code.startsWith('Control'), shift, alt: code.startsWith('Alt') }, ['preview'], settingsKeymap({ keymap: own, previewKeys: set }));
  const w = new Wishes(set);
  if (action) w.down(code, action, [DOOR]);
  return { action, ...w.take() };
}

describe("Preview's keys are the game's", () => {
  for (const set of SETS) {
    it(`${set}: each control on its key, and no key does more`, () => {
      const by = new Map<string, { key: Key; means: Means[] }>();
      for (const [, means, classic, modern] of GAME) {
        const key = set === 'classic' || modern === undefined ? classic : modern;
        if (key) by.set(key.join('+'), { key, means: [...(by.get(key.join('+'))?.means ?? []), means] });
      }
      for (const [name, { key, means }] of by) {
        const got = press(set, key);
        const held = means.reduce((all, m) => all | ('held' in m ? m.held : 0), 0);
        const does = means.flatMap((m) => ('does' in m ? [m.does] : []));
        expect([got.held, got.does], name).toEqual([held, does]);
        for (const m of means) if ('action' in m) expect(got.action, name).toBe(m.action);
      }
      expect(clashes(keymapOf(set))).toEqual([]);
      // What is left is Drydock's own, and the game's trigger key where its set has none.
      const games = new Set([...by.values()].map(({ key }) => press(set, key).action));
      const own = keymapOf(set).filter((b) => b.context === 'preview' && !games.has(b.action)).map((b) => b.action);
      expect(own.sort()).toEqual(['preview.again', 'preview.body', 'preview.crew', 'preview.crewDown', 'preview.crewUp', 'preview.fight', ...(set === 'modern' ? ['preview.fire'] : []), 'preview.gear', 'preview.keys', 'preview.leave', 'preview.leaveHere', 'preview.level', 'preview.mission', 'preview.power', 'preview.setting', 'preview.stop', 'preview.tune', 'preview.units', 'preview.windowLeft', 'preview.windowRight']);
    });
  }

  it('Shift held to run is no modifier, so S goes back and O works the door', () => {
    const w = new Wishes('classic');
    w.down('ShiftLeft', 'preview.run', []);
    expect(w.shiftRuns).toBe(false);
    w.down('KeyD', 'preview.right', []);
    expect(w.shiftRuns).toBe(true);
    w.up('KeyD');
    w.down('KeyS', 'preview.back', []);
    expect(w.shiftRuns).toBe(false);
  });

  it('another set changes the defaults only: a key the user gave stays theirs, and goes before a default on it', () => {
    const own: KeyOverride[] = [{ action: 'preview.prone', context: 'preview', chords: [{ code: 'KeyC' }] }, { action: 'file.save', context: 'window', chords: [{ code: 'F2' }] }];
    for (const set of SETS) {
      expect(press(set, ['KeyC'], own).action, set).toBe('preview.prone');
      const map = settingsKeymap({ keymap: own, previewKeys: set });
      expect(map.find((b) => b.action === 'file.save')!.chords).toEqual([{ code: 'F2' }]);
    }
    expect(press('classic', ['KeyX'], own).action).toBeNull();
    // Shift+S is the user's too, and with it S alone still goes back.
    const sit = (chords: Chord[]): KeyOverride[] => [{ action: 'preview.sit', context: 'preview', chords }];
    expect(press('modern', ['KeyS', 'shift'], sit([{ code: 'KeyS', shift: true }])).action).toBe('preview.sit');
    expect(press('modern', ['KeyS'], sit([{ code: 'KeyS', shift: true }])).action).toBe('preview.back');
  });

  it('the keymap editor names and lists the rows of the set in use', () => {
    const rows = (set: KeySet) => editorRows(keymapOf(set), [], '').find((g) => g.context === 'preview')!.rows;
    const label = (set: KeySet, a: ActionId) => rows(set).find((r) => r.action === a)?.label;
    expect([label('classic', 'preview.jump'), label('modern', 'preview.jump')]).toEqual([TEXT.actions['preview.jump'], TEXT.modernKeys['preview.jump'].label]);
    expect([label('classic', 'preview.up'), label('modern', 'preview.up')]).toEqual([TEXT.actions['preview.up'], undefined]);
    for (const set of SETS) for (const r of rows(set)) for (const c of r.chords) expect(clashText(keymapOf(set), r.action as ActionId, 'preview', c), `${set} ${r.action}`).toBeNull();
    expect(clashText(KEYMAP, 'preview.prone', 'preview', { code: 'KeyC' })).toBe(TEXT.prefs.alsoBound(TEXT.actions['preview.up'], TEXT.prefs.contexts.preview));
  });

});

describe('leaving Preview only when it is asked', () => {
  it('a pointer the browser took: Shift+Esc hides the screen, Esc only frees the mouse', () => {
    expect([lockLost(true, true), lockLost(true, false), lockLost(false, true)]).toEqual(['screen', 'free', 'pause']);
  });

  it('Esc frees the mouse, then closes a menu of the bar, then a window, and then leaves', () => {
    expect([escape(false, false, true), escape(true, true, true), escape(true, false, true), escape(true, false, false)]).toEqual(['free', 'closeMenu', 'closeWindow', 'leave']);
  });

  it('the screen has a key without Esc', () => {
    for (const set of SETS) expect(press(set, ['F7']).action, set).toBe('preview.screen');
  });

  it("the numpad's Enter is a window's Enter while one is over the view", () => {
    expect(overWindow('preview.leaveHere', 'NumpadEnter', true)).toBe('preview.cursor');
    expect(overWindow('preview.leaveHere', 'NumpadEnter', false)).toBe('preview.leaveHere');
    expect(overWindow('preview.leaveHere', 'Enter', true)).toBe('preview.leaveHere'); // Shift+Enter is meant
  });

  it('one who starts over stands where the body is, not where the camera behind it is', () => {
    // A body at (10, 20, 3) that faces along y, level.
    const { at } = eyesOf([1, 0, 0, 10, 0, 1, 0, 20, 0, 0, 1, 3, 0, 0, 0, 1], 1.5);
    const e = at.elements;
    expect([e[12], e[13], e[14]]).toEqual([10, 20, 5.5]);
    expect([-e[8]!, -e[9]!, -e[10]!].map((v) => v + 0)).toEqual([0, 1, 0]);
  });

  it('Shift held to run still counts for Shift+F5, Shift+Enter and Shift+Esc', () => {
    for (const code of ['F5', 'F3', 'Enter', 'Escape', 'Backspace']) expect(shiftStays(code), code).toBe(true);
    for (const code of ['KeyS', 'KeyO', 'KeyF', 'Space', 'BracketLeft']) expect(shiftStays(code), code).toBe(false);
  });

  it('one of the crew outside is left behind once the ship is gone from them, until they are aboard', () => {
    const at = new Float64Array(24);
    at[12 + 7] = -500;
    expect([...leftBehind(new Set(), [1, 1], at, 50)]).toEqual([1]);
    expect([...leftBehind(new Set(), [1, 1], at, 0)]).toEqual([]);
    expect([...leftBehind(new Set([1]), [0, 1], at, 0)]).toEqual([1]);
    expect([...leftBehind(new Set([1]), [0, 0], at, 0)]).toEqual([]);
  });
});
