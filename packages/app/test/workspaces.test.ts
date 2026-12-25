// SPDX-License-Identifier: MIT
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { actionFor, chordText, effectiveKeymap, KEYMAP, shownOf, withKeys } from '../src/shared/keys';
import { keyContexts } from '../src/renderer/actions/registry';
import { TEXT } from '../src/shared/text';
import { loopHost } from './helpers/loop-host';
import { TransformSession, type TransformStart } from '../src/renderer/view/transform';
import { snapToAxis } from '../src/renderer/view/viewport';
import {
  bareMessage,
  commitOrReport,
  keyGroups,
  namedAfter,
  postConfirmed,
  registerWorkspace,
  transformKeyRoute,
  workspaces,
  type Workspace,
} from '../src/renderer/workspaces';
import { sampleBytes } from './helpers/sample';
import { applyFrameTab, FRAME_GROUPS, hiddenOn, type FrameGroup } from '../src/renderer/model/frame-tabs';

function start(mode: TransformStart['mode']): TransformStart {
  return {
    mode,
    ids: [1],
    pivot: [0, 0, 0],
    viewRight: [1, 0, 0],
    viewUp: [0, 0, 1],
    viewToward: [0, -1, 0],
    ftPerPx: 0.1,
    pivotPx: [100, 100],
    startPx: [150, 100],
    units: 'm', snapFt: 1,
  };
}

const key = (code: string, mods: Partial<{ ctrl: boolean; shift: boolean; alt: boolean; meta: boolean }> = {}) => ({
  code,
  ctrl: false,
  shift: false,
  alt: false,
  meta: false,
  ...mods,
});

describe('workspaces', () => {
  it('nothing is registered but by app.ts, and a workspace mounts where it is told', () => {
    expect(workspaces()).toEqual([]);
    const mounted: unknown[] = [];
    const second: Workspace = {
      id: 'second',
      title: 'Second',
      mount: (el) => void mounted.push(el),
      unmount: () => undefined,
    };
    registerWorkspace(second);
    expect(workspaces().map((w) => w.id)).toEqual(['second']);
    const el = {} as HTMLElement;
    workspaces()[0]!.mount(el, {} as never);
    expect(mounted).toEqual([el]);
    // The same id twice is a mistake in the app, not a second tab.
    expect(() => registerWorkspace(second)).toThrow(/second/);
  });

  it('the tabs are Model, Surface, Interior, Systems, Launch', () => {
    // The page registers them in app.ts: read in the order it does.
    const app = readFileSync(fileURLToPath(new URL('../src/renderer/app.ts', import.meta.url)), 'utf8');
    const order = [...app.matchAll(/^registerWorkspace\((\w+)\);$/gm)].map((m) => m[1]);
    expect(order).toEqual(['modelWorkspace', 'surfaceWorkspace', 'interiorWorkspace', 'systemsWorkspace', 'launchWorkspace']);
  });

  it("a refused transform shows core's message, adds no undo entry and ends the session", async () => {
    const host = await loopHost(sampleBytes());
    const before = host.design;
    const s = new TransformSession(start('scale'));
    s.modal({ typed: '0' });
    const said: string[] = [];
    // It resolves rather than rejects, so the caller's end of the session always runs.
    await expect(commitOrReport(host, s, (t) => said.push(t))).resolves.toBeUndefined();
    expect(said).toHaveLength(1);
    expect(said[0]).toMatch(/flattens parts to nothing/);
    // Core's edit-list prefix ("edit 1 (transformParts): ") is its own bookkeeping, not text for the status bar.
    expect(said[0]).not.toMatch(/^edit [0-9]+/);
    expect(said[0]).toMatch(/^this transform flattens parts to nothing/);
    expect(host.design).toBe(before);
    expect(host.undoLabel).toBeNull();
  });

  it('a transform core accepts is one undo step and says nothing', async () => {
    const host = await loopHost(sampleBytes());
    const s = new TransformSession(start('move'));
    s.modal('axisX');
    s.modal({ typed: '2' });
    const said: string[] = [];
    await commitOrReport(host, s, (t) => said.push(t));
    expect(said).toEqual([]);
    expect(host.undoLabel).toBe(TEXT.transform.move);
  });

  it("a refusal is told without the names of core's edits, and keeps the user's own brackets", () => {
    expect(bareMessage("edit 2 (mergeRooms): one walked space can't be made of them. Let Drydock keep that part first (letDrydockKeep), then join the rooms to Bay")).toBe("one walked space can't be made of them. Let Drydock keep that part first, then join the rooms to Bay");
    expect(bareMessage("part 1 is in no room. Add it to one (setRoom's belongs), or keep track of it as a room of its own (adoptRoom)")).toBe('part 1 is in no room. Add it to one, or keep track of it as a room of its own');
    expect(bareMessage('edit 1 (moveRooms): Bay (port) is in the way (1.5 ft)')).toBe('Bay (port) is in the way (1.5 ft)');
  });

  it('the F1 list shows every binding, grouped', () => {
    const groups = keyGroups(KEYMAP);
    expect(groups.flatMap((g) => g.rows)).toHaveLength(KEYMAP.length);
    // Groups appear once each, in KEYMAP's order, and every row sits under its own group.
    const names = groups.map((g) => g.group);
    expect(new Set(names).size).toBe(names.length);
    expect(names).toEqual([...new Set(KEYMAP.map((b) => b.group))]);
    for (const g of groups) {
      for (const r of g.rows) expect(KEYMAP.find((b) => shownOf(b) === r.shown && withKeys(b.what, KEYMAP) === r.what)?.group).toBe(g.group);
    }
  });

  it('the F1 list reads the keymap it is given: an override shows there, and its words name the new key', () => {
    const km = effectiveKeymap([{ action: 'transform.scale', context: 'window', chords: [{ code: 'KeyK' }] }]);
    const rows = keyGroups(km).flatMap((g) => g.rows);
    /** F1's row for `action` in keymap `map`, found by its words as the list puts them. */
    const rowOf = (action: string, map = km) => keyGroups(map).flatMap((g) => g.rows).find((r) => r.what === withKeys(map.find((b) => b.action === action)!.what, map))!;
    expect(rowOf('transform.scale').shown).toBe('K');
    expect(rowOf('tool.scale').what).toMatch(/\bK\b/);
    expect(rowOf('tool.scale', KEYMAP).what).not.toMatch(/\bK\b/);
    expect(rows.some((r) => r.what.includes('{key:') || r.shown.includes('{key:'))).toBe(false);
    const menu = effectiveKeymap([{ action: 'tool.menu', context: 'window', chords: [{ code: 'Space', ctrl: true }] }]);
    expect(rowOf('tool.hull', menu).shown).toBe(withKeys(TEXT.keymap['tool.hull'].way, menu));
    expect(rowOf('tool.hull', menu).shown).toContain(chordText({ code: 'Space', ctrl: true }));
  });
});

/** The action a press does in the default keymap, asked as the page asks in the view's mode. */
/** The action a key press asks for with nothing running, through the page's own route (keyContexts). */
const idleAction = (e: { code: string; ctrl: boolean; shift: boolean; alt: boolean }, mode: 'object' | 'edit') =>
  actionFor(e, keyContexts({ transforming: false, toolMenu: false, loft: false, mode }), KEYMAP);

describe('keys in object mode and edit mode', () => {
  it("the page asks for the action in the view's mode", () => {
    const k = (code: string, shift = false) => ({ code, ctrl: false, shift, alt: false });
    expect(idleAction(k('Digit1'), 'object')).toBe('view.front');
    expect(idleAction(k('Digit1'), 'edit')).toBe('select.points');
    expect(idleAction(k('KeyG', true), 'edit')).toBe('select.similar');
    expect(idleAction(k('KeyL', true), 'object')).toBe('select.linked');
    expect(idleAction(k('Tab'), 'object')).toBe('mode.toggle');
  });

  it('F1 lists both lines of the front and right views, and the edit-mode keys', () => {
    const rows = keyGroups(KEYMAP).flatMap((g) => g.rows.map((r) => r.shown));
    const { object, edit } = TEXT.keys.context;
    for (const shown of [TEXT.keys.numpad('1'), `1${object}`, TEXT.keys.numpad('3'), `3${object}`, chordText({ code: 'Tab' }), `1${edit}`, `${chordText({ code: 'KeyG', shift: true })}${edit}`, `${chordText({ code: 'KeyL', shift: true })}${object}`, `${chordText({ code: 'Mouse0', alt: true, gesture: 'click' })}${edit}`]) expect(rows).toContain(shown);
    expect(keyGroups(KEYMAP).find((g) => g.group === 'Edit mode')!.rows.map((r) => r.shown)).toContain(`${chordText({ code: 'KeyG', shift: true })}${edit}`);
  });

  it('M opens Merge and X or Delete the Delete menu in edit mode, X or Delete deletes parts in object mode; Correct UVs is listed in F1 with no key, as in Blender', () => {
    const k = (code: string) => ({ code, ctrl: false, shift: false, alt: false });
    expect(idleAction(k('KeyM'), 'edit')).toBe('mesh.merge');
    expect(idleAction(k('KeyX'), 'edit')).toBe('mesh.delete');
    expect(idleAction(k('Delete'), 'edit')).toBe('mesh.delete');
    // Dissolve has no key of its own now: F1 lists it as an entry of the Delete menu.
    expect(KEYMAP.find((b) => b.action === 'mesh.dissolve')!.chords).toEqual([]);
    expect(idleAction(k('KeyM'), 'object')).toBeNull();
    for (const code of ['KeyX', 'Delete']) expect(idleAction(k(code), 'object')).toBe('object.delete');
    const rows = keyGroups(KEYMAP).find((g) => g.group === 'Edit mode')!.rows.map((r) => r.shown);
    const { orWay, context } = TEXT.keys;
    const row = (a: string) => KEYMAP.find((b) => b.action === a)!;
    expect(rows).toEqual(expect.arrayContaining([
      `${TEXT.keymap['mesh.merge'].way}${orWay}M${context.edit}`, `${TEXT.keymap['mesh.delete'].way}${orWay}X${TEXT.keys.or}${chordText({ code: 'Delete' })}${context.edit}`,
      shownOf(row('mesh.dissolve')), shownOf(row('mesh.correctUvs')),
    ]));
    expect(shownOf(row('mesh.dissolve'))).toContain(`${TEXT.menu.mesh} › ${TEXT.menu.meshDissolve}`);
    expect(KEYMAP.find((b) => b.action === 'mesh.correctUvs')!.chords).toEqual([]);
  });

  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('G, R and S say they act on the selection in edit mode too', () => {
    for (const a of ['transform.move', 'transform.rotate', 'transform.scale'] as const) expect(KEYMAP.find((b) => b.action === a)!.what).toMatch(/\bedit mode\b.*\bselected\b/);
  });

  it("F1 gives B, Shift+B and a drag their own lines, as Blender's box select (review I-3), in both modes", () => {
    const rows = keyGroups(KEYMAP).find((g) => g.group === 'Selection')!.rows;
    // Each has its own line: its keys or way, and its own words.
    const line = (a: 'select.box' | 'select.boxRemove' | 'select.drag' | 'select.tweak') => ({ shown: shownOf(KEYMAP.find((b) => b.action === a)!), what: withKeys(TEXT.keymap[a].what, KEYMAP) });
    expect(line('select.box').shown).toBe('B');
    expect(line('select.boxRemove').shown).toBe(chordText({ code: 'KeyB', shift: true }));
    for (const a of ['select.box', 'select.boxRemove', 'select.drag', 'select.tweak'] as const) expect(rows).toContainEqual(line(a));
    expect(new Set((['select.box', 'select.boxRemove', 'select.drag', 'select.tweak'] as const).map((a) => line(a).what)).size).toBe(4);
    for (const mode of ['object', 'edit'] as const) {
      expect(actionFor({ code: 'KeyB', ctrl: false, shift: false, alt: false }, [mode, 'window'], KEYMAP)).toBe('select.box');
      expect(actionFor({ code: 'KeyB', ctrl: false, shift: true, alt: false }, [mode, 'window'], KEYMAP)).toBe('select.boxRemove');
    }
    const fine = KEYMAP.find((b) => b.action === 'transform.fine')!;
    expect(fine).toMatchObject({ context: 'transform', way: TEXT.keymap['transform.fine'].way, fixed: TEXT.keys.fixed.held });
    // Each tool's tooltip and the status bar on picking it say what a drag does.
    for (const t of ['select', 'move', 'rotate', 'scale'] as const) {
      expect(KEYMAP.find((b) => b.action === `tool.${t}`)!.what).toContain(TEXT.tools.drag[t]);
    }
  });

  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)("each tool's drag words name the box select on empty space", () => {
    for (const t of ['select', 'move', 'rotate', 'scale'] as const) expect(TEXT.tools.drag[t]).toMatch(/drag empty space to box select/);
  });
});

describe('keys while a transform runs', () => {
  it('Ctrl+Z neither locks Z nor undoes', () => {
    const s = new TransformSession(start('move'));
    expect(transformKeyRoute(key('KeyZ', { ctrl: true }), s, KEYMAP)).toBe('ignore');
    expect(s.lock).toEqual({ kind: 'free' });
  });

  it('Alt and Meta keys are not the session\'s either', () => {
    const s = new TransformSession(start('move'));
    expect(transformKeyRoute(key('KeyX', { alt: true }), s, KEYMAP)).toBe('ignore');
    expect(transformKeyRoute(key('Digit2', { meta: true }), s, KEYMAP)).toBe('ignore');
    expect(s.lock).toEqual({ kind: 'free' });
    expect(s.typed).toBe('');
  });

  it('Enter and Esc confirm and cancel with any modifier held', () => {
    const s = new TransformSession(start('move'));
    for (const mods of [{ ctrl: true }, { shift: true }, { alt: true }, { meta: true }, { ctrl: true, shift: true }]) {
      expect(transformKeyRoute(key('Enter', mods), s, KEYMAP)).toBe('confirm');
      expect(transformKeyRoute(key('NumpadEnter', mods), s, KEYMAP)).toBe('confirm');
      expect(transformKeyRoute(key('Escape', mods), s, KEYMAP)).toBe('cancel');
    }
    // Other keys with Ctrl, Alt or Meta still never reach the session.
    expect(transformKeyRoute(key('KeyX', { ctrl: true }), s, KEYMAP)).toBe('ignore');
    expect(s.lock).toEqual({ kind: 'free' });
  });

  it('the session takes its keys; Enter, Esc and Ctrl are the view\'s; the rest are ignored', () => {
    const s = new TransformSession(start('move'));
    expect(transformKeyRoute(key('KeyX'), s, KEYMAP)).toBe('session');
    expect(s.lock).toEqual({ kind: 'axis', axis: 0 });
    expect(transformKeyRoute(key('Digit2'), s, KEYMAP)).toBe('session');
    expect(s.typed).toBe('2');
    expect(transformKeyRoute(key('Enter'), s, KEYMAP)).toBe('confirm');
    expect(transformKeyRoute(key('NumpadEnter'), s, KEYMAP)).toBe('confirm');
    expect(transformKeyRoute(key('Escape'), s, KEYMAP)).toBe('cancel');
    expect(transformKeyRoute(key('ControlLeft', { ctrl: true }), s, KEYMAP)).toBe('snap');
    expect(transformKeyRoute(key('Home'), s, KEYMAP)).toBe('ignore');
    expect(transformKeyRoute(key('KeyS', { ctrl: true }), s, KEYMAP)).toBe('ignore');
  });
  it('the axis keys come from the keymap: rebinding X lock to K locks x on K', () => {
    const km = effectiveKeymap([{ action: 'transform.axisX', context: 'transform', chords: [{ code: 'KeyK' }] }]);
    const s = new TransformSession(start('move'));
    expect(transformKeyRoute(key('KeyX'), s, km)).toBe('ignore');
    expect(s.lock).toEqual({ kind: 'free' });
    expect(transformKeyRoute(key('KeyK'), s, km)).toBe('session');
    expect(s.lock).toEqual({ kind: 'axis', axis: 0 });
    // The same lock again frees it; Shift+Y still keeps off y.
    expect(transformKeyRoute(key('KeyK'), s, km)).toBe('session');
    expect(s.lock).toEqual({ kind: 'free' });
    expect(transformKeyRoute(key('KeyY', { shift: true }), s, km)).toBe('session');
    expect(s.lock).toEqual({ kind: 'plane', normal: 1 });
  });

  it('cancel rebound to Q: Q cancels with Ctrl held, Esc no longer does; Backspace stays a typed key', () => {
    const km = effectiveKeymap([{ action: 'transform.cancel', context: 'transform', chords: [{ code: 'KeyQ' }] }]);
    const s = new TransformSession(start('move'));
    expect(transformKeyRoute(key('KeyQ', { ctrl: true }), s, km)).toBe('cancel');
    expect(transformKeyRoute(key('KeyQ'), s, km)).toBe('cancel');
    expect(transformKeyRoute(key('Escape'), s, km)).toBe('ignore');
    expect(transformKeyRoute(key('Digit4'), s, km)).toBe('session');
    expect(transformKeyRoute(key('Backspace'), s, km)).toBe('session');
    expect(s.typed).toBe('');
  });

  it('a lock rebound with Ctrl or Alt fires; Ctrl or Alt with a key no row binds still does nothing (review M4)', () => {
    const km = effectiveKeymap([
      { action: 'transform.axisX', context: 'transform', chords: [{ code: 'KeyK', ctrl: true }] },
      { action: 'transform.planeY', context: 'transform', chords: [{ code: 'KeyJ', alt: true }] },
    ]);
    const s = new TransformSession(start('move'));
    expect(transformKeyRoute(key('KeyK', { ctrl: true }), s, km)).toBe('session');
    expect(s.lock).toEqual({ kind: 'axis', axis: 0 });
    expect(transformKeyRoute(key('KeyJ', { alt: true }), s, km)).toBe('session');
    expect(s.lock).toEqual({ kind: 'plane', normal: 1 });
    expect(transformKeyRoute(key('KeyK'), s, km)).toBe('ignore');
    expect(transformKeyRoute(key('KeyK', { ctrl: true, meta: true }), s, km)).toBe('ignore');
    expect(transformKeyRoute(key('Digit3', { ctrl: true }), s, km)).toBe('ignore');
    expect(s.typed).toBe('');
  });

  it('a modal binding wins over a typed key: 1 bound to the x lock locks x and types nothing', () => {
    const km = effectiveKeymap([{ action: 'transform.axisX', context: 'transform', chords: [{ code: 'Digit1' }] }]);
    const s = new TransformSession(start('move'));
    expect(transformKeyRoute(key('Digit1'), s, km)).toBe('session');
    expect(s.lock).toEqual({ kind: 'axis', axis: 0 });
    expect(s.typed).toBe('');
    expect(transformKeyRoute(key('Digit2'), s, km)).toBe('session');
    expect(s.typed).toBe('2');
  });
});

describe('snapToAxis', () => {
  it('a named view\'s vectors land exactly on world axes', () => {
    // Top view stops a hair short of the pole, so up is very nearly +Y and toward very nearly +Z.
    const e = 1e-3;
    expect(snapToAxis([-1, 1e-17, 0])).toEqual([-1, 0, 0]);
    expect(snapToAxis([e, 1 - e * e, -e])).toEqual([0, 1, 0]);
    expect(snapToAxis([0, -e, 1])).toEqual([0, 0, 1]);
  });

  it('a vector well off any axis is left alone', () => {
    const v = [Math.SQRT1_2, Math.SQRT1_2, 0] as const;
    expect(snapToAxis(v)).toEqual([...v]);
  });
});

describe('the named-view flag', () => {
  // ViewState needs a canvas and WebGL, which the node test environment lacks, so the rule is tested as a function.
  it('a numpad view sets it, whatever it was', () => {
    expect(namedAfter('view.front', false)).toBe(true);
    expect(namedAfter('view.top', true)).toBe(true);
  });

  it('flipping a free orbit leaves it free, so a transform started next does not snap its vectors', () => {
    expect(namedAfter('view.flip', false)).toBe(false);
  });

  it('flipping a named view leaves it named', () => {
    expect(namedAfter('view.flip', true)).toBe(true);
  });

  it('switching ortho leaves the flag alone', () => {
    expect(namedAfter('view.ortho', false)).toBe(false);
    expect(namedAfter('view.ortho', true)).toBe(true);
  });

  it('busy goes off after the edit is posted, and still when posting throws', async () => {
    const log: string[] = [];
    const host = { tell: (m: { type: string; on?: boolean }) => void log.push(m.type === 'busy' ? `busy ${m.on}` : m.type) };
    const s = new TransformSession(start('move'));
    await postConfirmed(host, s, () => undefined, () => log.push('posted'), async () => void log.push('edit'));
    expect(log).toEqual(['edit', 'posted', 'busy false']);
    log.length = 0;
    expect(() => postConfirmed(host, s, () => undefined, () => log.push('posted'), () => { throw new Error('boom'); })).toThrow('boom');
    expect(log).toEqual(['busy false']);
  });
});

describe('what each tab shows of the view frame', () => {
  type Els = Record<FrameGroup, { hidden: boolean }[]>;
  /** One element per group (two for the handles, as the shelf has more than one button), all shown. */
  const els = (): Els => Object.fromEntries(FRAME_GROUPS.map((g) => [g, g === 'handles' ? [{ hidden: false }, { hidden: false }, { hidden: false }] : [{ hidden: false }]])) as Els;
  const hiddenNow = (e: Els): FrameGroup[] => FRAME_GROUPS.filter((g) => e[g].every((x) => x.hidden));

  it('Model, Systems and Launch show the handles; Model alone the shape tools, and of the three the Object and Edit pair and the header choices', () => {
    for (const [tab, shape] of [['systems', true], ['model', false], ['launch', true]] as const) {
      const e = els();
      applyFrameTab(e, tab);
      expect(hiddenNow(e), tab).toEqual(shape ? ['shape', 'modes', 'symmetry', 'transform'] : []);
    }
  });

  it('Surface hides Move, Rotate and Scale, the shape tools and the Object and Edit pair, and nothing that steers a move', () => {
    const e = els();
    applyFrameTab(e, 'surface');
    expect(hiddenNow(e).sort()).toEqual(['handles', 'modes', 'shape']);
    // Every one of the handles' buttons goes, not the first alone.
    expect(e.handles.every((x) => x.hidden)).toBe(true);
  });

  it('Model, Surface, Model puts every group back', () => {
    const e = els();
    applyFrameTab(e, 'model');
    const first = JSON.stringify(e);
    applyFrameTab(e, 'surface');
    expect(JSON.stringify(e)).not.toBe(first);
    applyFrameTab(e, 'model');
    expect(JSON.stringify(e)).toBe(first);
    expect(hiddenNow(e)).toEqual([]);
    // Launch to Surface and back, too.
    applyFrameTab(e, 'launch');
    applyFrameTab(e, 'surface');
    applyFrameTab(e, 'launch');
    expect(hiddenNow(e)).toEqual(['shape', 'modes', 'symmetry', 'transform']);
    expect(hiddenOn('modes', 'surface')).toBe(true);
    expect(hiddenOn('modes', 'model')).toBe(false);
  });
});
