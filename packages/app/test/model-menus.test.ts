// SPDX-License-Identifier: MIT
// The Object and Mesh menus' entries (shared/model-menus.ts), shared by the app menu and the right-click menu: which
// menu shows in which mode, which entries open a floating menu, and why a grayed one is grayed.
import { describe, expect, it } from 'vitest';
import type { MenuItemConstructorOptions } from 'electron';
import { menuTemplate } from '../src/main/menu';
import { contextEntries, menuEntries, MODEL_MENUS, type ModelMenuState } from '../src/shared/model-menus';
import { NO_PROPS } from '../src/shared/prop-menu';
import { chordText, effectiveKeymap, KEYMAP } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';
import { dissolveChoices } from '../src/renderer/model/edit-menus';
import * as api from '@drydock-soh/core/api';
import { anyLinked, duplicateEdits, hullToolChoices, ModelMenus, rightClickOpens } from '../src/renderer/view/context-menu';
import { pressRoles } from '../src/renderer/mouse-map';
import { ActionRegistry } from '../src/renderer/actions/registry';

describe('model menus', () => {
  it('menuEntries gives the Object menu in object mode and the Mesh menu in edit mode', () => {
    expect(menuEntries({ mode: null, parts: 0, picked: 0, linked: false }, KEYMAP)).toBeNull();
    const o = menuEntries({ mode: 'object', parts: 0, picked: 0, linked: false }, KEYMAP)!;
    expect(o.title).toBe(TEXT.menu.object);
    expect(o.entries.find((e) => e.kind === 'action' && e.action === 'object.delete')).toMatchObject({ enabled: false });
    const m = menuEntries({ mode: 'edit', parts: 1, picked: 2, linked: false }, KEYMAP)!;
    expect(m.title).toBe(TEXT.menu.mesh);
    expect(m.entries.filter((e) => e.kind === 'action').map((e) => (e as { action: string }).action)).toEqual(['mesh.delete', 'mesh.merge', 'mesh.dissolve', 'mesh.joinFaces', 'mesh.joinFlat', 'mesh.showTriangles', 'mesh.separate', 'mesh.extrude', 'mesh.slide', 'select.more', 'select.less', 'mesh.hide', 'mesh.hideUnpicked', 'mesh.showHidden', 'body.runsOn', 'body.corner', 'body.straight', 'body.curved', 'body.soft', 'body.hard', 'body.flat', 'body.oneWay', 'body.smooth', 'body.turnDiagonal', 'mesh.shadeSmooth', 'mesh.shadeFlat', 'mesh.markSharp', 'mesh.clearSharp', 'hull.smoothParts', 'cursor.toSelected', 'cursor.toOrigin', 'cursor.toGrid', 'selection.toCursor', 'cursor.place']);
    expect(m.entries.every((e) => e.kind !== 'action' || e.enabled)).toBe(true);
  });

  it("the hull tools' keys come from the keymap it is given, so a rebound key shows in both menus and an unbound one goes", () => {
    const tools = (km: typeof KEYMAP) => {
      const e = menuEntries({ mode: 'edit', parts: 1, picked: 1, linked: false }, km)!.entries.find((x) => x.kind === 'hullTools');
      return e && e.kind === 'hullTools' ? Object.fromEntries(e.tools.map((t) => [t.action, t.key?.shown])) : {};
    };
    expect(tools(KEYMAP)['hull.loopCut']).toBe(chordText({ code: 'KeyR', ctrl: true }));
    const km = effectiveKeymap([
      { action: 'tool.loopCut', context: 'edit', chords: [{ code: 'KeyK', alt: true }] },
      { action: 'tool.inset', context: 'edit', chords: [] },
    ]);
    expect(tools(km)['hull.loopCut']).toBe(chordText({ code: 'KeyK', alt: true }));
    expect(tools(km)['hull.inset']).toBeUndefined();
    // E is Extrude's (plan E2 Task 13): Push-pull shows no key until one is bound to it.
    expect(tools(KEYMAP)['hull.pushPull']).toBeUndefined();
    expect(tools(effectiveKeymap([{ action: 'tool.pushPull', context: 'edit', chords: [{ code: 'KeyU' }] }]))['hull.pushPull']).toBe('U');
  });

  it('a grayed entry says why; a selected part turns Delete on', () => {
    const o = menuEntries({ mode: 'object', parts: 0, picked: 0, linked: false }, KEYMAP)!;
    const del = (s: Parameters<typeof menuEntries>[0]) => menuEntries(s, KEYMAP)!.entries.find((e) => e.kind === 'action' && e.action === 'object.delete');
    expect(del({ mode: 'object', parts: 0, picked: 0, linked: false })).toMatchObject({ kind: 'action', action: 'object.delete', enabled: false, why: TEXT.menu.needsParts });
    expect(del({ mode: 'object', parts: 2, picked: 0, linked: false })).toMatchObject({ enabled: true });
    void o;
    for (const e of menuEntries({ mode: 'edit', parts: 1, picked: 0, linked: false }, KEYMAP)!.entries) {
      if (e.kind === 'action' && e.needs === 'picked') expect(e).toMatchObject({ enabled: false, why: TEXT.edit.nothingPicked });
      else if (e.kind === 'action') expect(['mesh.joinFlat', 'mesh.showTriangles', 'mesh.separate', 'mesh.hideUnpicked', 'mesh.showHidden', 'cursor.toOrigin', 'cursor.toGrid', 'cursor.place', 'hull.smoothParts'], e.action).toContain(e.action);
    }
  });

  it('Mesh › Show/Hide holds Hide Selected, Hide Unselected and Show Hidden, with H, Shift+H and Alt+H, as Blender\'s edit mode', () => {
    const m = menuEntries({ mode: 'edit', parts: 1, picked: 0, linked: false }, KEYMAP)!.entries.flatMap((e) => (e.kind === 'action' && e.submenu === TEXT.menu.showHide ? [e] : []));
    expect(m.map((e) => [e.action, e.submenu, e.enabled])).toEqual([
      ['mesh.hide', TEXT.menu.showHide, false],
      ['mesh.hideUnpicked', TEXT.menu.showHide, true],
      ['mesh.showHidden', TEXT.menu.showHide, true],
    ]);
    const app = menuTemplate({ platform: 'win32', dev: false, command: () => undefined, keymap: KEYMAP, clip: false, model: { mode: 'edit', parts: 1, picked: 1, linked: false } });
    const mesh = app.find((x) => x.label === TEXT.menu.mesh)!.submenu as MenuItemConstructorOptions[];
    const sh = mesh.find((x) => x.label === TEXT.menu.showHide)!.submenu as MenuItemConstructorOptions[];
    expect(sh.map((x) => [x.label, x.accelerator])).toEqual([[TEXT.menu.hideSelected, 'H'], [TEXT.menu.hideUnselected, 'Shift+H'], [TEXT.menu.showHidden, 'Alt+H']]);
  });

  it('Object › Snap and Mesh › Snap hold the four snap entries, grayed with the reason', () => {
    const SNAP = ['cursor.toSelected', 'cursor.toOrigin', 'cursor.toGrid', 'selection.toCursor', 'cursor.place'];
    const snap = (s: Parameters<typeof menuEntries>[0]) => menuEntries(s, KEYMAP)!.entries.flatMap((e) => (e.kind === 'action' && e.submenu === TEXT.cursor.snap ? [e] : []));
    expect(snap({ mode: 'object', parts: 0, picked: 0, linked: false }).map((e) => [e.action, e.label, e.enabled, e.why])).toEqual([
      ['cursor.toSelected', TEXT.cursor.toSelected, false, TEXT.menu.needsParts],
      ['cursor.toOrigin', TEXT.cursor.toOrigin, true, undefined],
      ['cursor.toGrid', TEXT.cursor.toGrid, true, undefined],
      ['selection.toCursor', TEXT.cursor.selectionToCursor, false, TEXT.menu.needsParts],
      ['cursor.place', TEXT.frame.placeCursor, true, undefined],
    ]);
    expect(snap({ mode: 'object', parts: 1, picked: 0, linked: false }).every((e) => e.enabled)).toBe(true);
    expect(snap({ mode: 'edit', parts: 1, picked: 0, linked: false }).map((e) => [e.action, e.enabled, e.why])).toEqual([
      ['cursor.toSelected', false, TEXT.edit.nothingPicked],
      ['cursor.toOrigin', true, undefined],
      ['cursor.toGrid', true, undefined],
      ['selection.toCursor', false, TEXT.edit.nothingPicked],
      ['cursor.place', true, undefined],
    ]);
    expect(snap({ mode: 'edit', parts: 1, picked: 2, linked: false }).map((e) => e.action)).toEqual(SNAP);
    // The app menu puts them in a Snap submenu of Object and of Mesh, as Blender's header menus.
    for (const mode of ['object', 'edit'] as const) {
      const app = menuTemplate({ platform: 'win32', dev: false, command: () => undefined, keymap: KEYMAP, clip: false, model: { mode, parts: 1, picked: 1, linked: false } });
      const menu = app.find((x) => x.label === (mode === 'object' ? TEXT.menu.object : TEXT.menu.mesh))!.submenu as MenuItemConstructorOptions[];
      const sub = menu.find((x) => x.label === TEXT.cursor.snap)!.submenu as MenuItemConstructorOptions[];
      expect(sub.map((x) => x.label), mode).toEqual([TEXT.cursor.toSelected, TEXT.cursor.toOrigin, TEXT.cursor.toGrid, TEXT.cursor.selectionToCursor, TEXT.frame.placeCursor]);
    }
  });

  it('the entries that open a floating menu end in "…", the others never do, and each action is in the keymap', () => {
    for (const e of [...MODEL_MENUS.object, ...MODEL_MENUS.edit]) {
      if (e.kind !== 'action') continue;
      expect(e.label.endsWith('…'), e.action).toBe(e.opensMenu);
      // Smooth by angle is a hull tool with no key of its own, so it has no row, as most of them have none.
      if (e.action !== 'hull.smoothParts') expect(KEYMAP.some((b) => b.action === e.action), e.action).toBe(true);
    }
    expect(MODEL_MENUS.edit.filter((e) => e.kind === 'action' && e.opensMenu).length).toBe(6);
    expect(MODEL_MENUS.object.find((e) => e.kind === 'action' && e.action === 'object.delete')).toMatchObject({ opensMenu: false, needs: 'parts' });
  });

  it('the Dissolve menu holds the Delete menu\'s three dissolves, grayed with nothing picked', () => {
    expect(dissolveChoices('points', 2).map((c) => c.id)).toEqual(['dissolvePoints', 'dissolveEdges', 'dissolveFaces']);
    expect(dissolveChoices('edges', 1).every((c) => c.enabled)).toBe(true);
    for (const c of dissolveChoices('faces', 0)) expect(c).toMatchObject({ enabled: false, why: TEXT.edit.nothingPicked });
  });

  it('a press of the menu button released in place with no Alt or Shift, idle opens the menu; a drag or a modifier never does', () => {
    const role = (button: number, mods = {}, km = KEYMAP) => pressRoles({ button, shift: false, ctrl: false, alt: false, ...mods }, ['object', 'window'], km, false).click;
    const at = { click: role(2), down: [100, 100] as [number, number], up: [102, 102] as [number, number], idle: true };
    expect(rightClickOpens(at)).toBe(true);
    expect(rightClickOpens({ ...at, up: [104, 100] })).toBe(false); // past isClick's 3 px: an orbit
    expect(rightClickOpens({ ...at, click: role(2, { shift: true }) })).toBe(false); // Shift+right pans
    expect(rightClickOpens({ ...at, click: role(2, { alt: true }) })).toBe(false);
    expect(rightClickOpens({ ...at, idle: false })).toBe(false);
    expect(rightClickOpens({ ...at, click: role(1) })).toBe(false);
    // The menu's button comes from view.contextMenu: moved to button 4, the right click opens nothing.
    const side = effectiveKeymap([{ action: 'view.contextMenu', context: 'window', chords: [{ code: 'Mouse3', gesture: 'click' }] }]);
    expect(rightClickOpens({ ...at, click: role(3, {}, side) })).toBe(true);
    expect(rightClickOpens({ ...at, click: role(2, {}, side) })).toBe(false);
  });

  it('X or Delete deletes parts only in object mode', () => {
    const said: string[] = [];
    const host = () => {
      throw new Error('the document was touched');
    };
    const mk = (editOn: boolean) =>
      new ModelMenus({
        element: {} as HTMLElement,
        edit: { on: editOn } as never,
        host: host as never,
        selection: { ids: ['a'] } as never,
        status: (m: string) => void said.push(m),
        menuPx: () => [0, 0],
        send: () => undefined,
        keymap: () => KEYMAP,
      });
    expect(mk(true).command('object.delete')).toBe(true);
    expect(said).toEqual([]);
    expect(() => mk(false).command('object.delete')).toThrow('touched');
  });

  it('the Object menu starts with Duplicate, Duplicate Linked, Mirror Twin, Join, Separate by Loose Parts and Unlink, then Group, Ungroup and Panel Lines, then Show/Hide, then Snap, then Prop, then Delete; Unlink is grayed unless a selected part is linked', () => {
    const actions = (s: Parameters<typeof menuEntries>[0]) => menuEntries(s, KEYMAP)!.entries.flatMap((e) => (e.kind === 'action' ? [e] : []));
    const o = actions({ mode: 'object', parts: 1, picked: 0, linked: false });
    expect(o.map((e) => e.action)).toEqual(['object.duplicate', 'object.duplicateLinked', 'object.mirrorTwin', 'object.join', 'object.separateLoose', 'object.joinFlat', 'object.unlink', 'hull.smoothParts', 'object.group', 'object.ungroup', 'select.panelLines', 'object.detachLines', 'object.attachLines', 'object.hide', 'object.hideUnselected', 'object.showHidden', 'object.lock', 'object.unlockAll', 'cursor.toSelected', 'cursor.toOrigin', 'cursor.toGrid', 'selection.toCursor', 'cursor.place', 'prop.makeLocal', 'prop.revert', 'prop.make', 'prop.update', 'prop.dissolve', 'object.delete']);
    expect(o.map((e) => e.label)).toEqual([TEXT.menu.objectDuplicate, TEXT.menu.objectDuplicateLinked, TEXT.menu.objectMirrorTwin, TEXT.menu.objectJoin, TEXT.menu.objectSeparateLoose, TEXT.menu.joinFlatFaces, TEXT.menu.objectUnlink, `${TEXT.hullTools.smoothParts}…`, `${TEXT.actions['object.group']}…`, TEXT.actions['object.ungroup'], TEXT.actions['select.panelLines'], TEXT.actions['object.detachLines'], TEXT.actions['object.attachLines'], TEXT.menu.hideSelected, TEXT.menu.hideUnselected, TEXT.menu.showHidden, TEXT.menu.lockSelected, TEXT.menu.unlockAll, TEXT.cursor.toSelected, TEXT.cursor.toOrigin, TEXT.cursor.toGrid, TEXT.cursor.selectionToCursor, TEXT.frame.placeCursor, TEXT.actions['prop.makeLocal'], TEXT.actions['prop.revert'], TEXT.actions['prop.make'], TEXT.actions['prop.update'], TEXT.actions['prop.dissolve'], TEXT.menu.objectDelete]);
    expect(o[6]).toMatchObject({ enabled: false, why: TEXT.menu.needsLinked });
    expect(o[0]).toMatchObject({ enabled: true });
    expect(actions({ mode: 'object', parts: 1, picked: 0, linked: true })[6]).toMatchObject({ enabled: true });
    // Join needs two parts (main can't see more: the page grays the rest by joinPlan); Separate by Loose Parts one.
    expect(o[3]).toMatchObject({ action: 'object.join', enabled: false, why: TEXT.join.needsTwo, needs: 'twoParts' });
    expect(o[4]).toMatchObject({ action: 'object.separateLoose', enabled: true });
    expect(actions({ mode: 'object', parts: 2, picked: 0, linked: false })[3]).toMatchObject({ enabled: true });
    expect(actions({ mode: 'object', parts: 0, picked: 0, linked: false })[4]).toMatchObject({ enabled: false, why: TEXT.menu.needsParts });
    expect(actions({ mode: 'object', parts: 0, picked: 0, linked: false })[0]).toMatchObject({ enabled: false, why: TEXT.menu.needsParts });
  });

  it('Object › Prop holds Make Prop from Selection, Update Prop from Selection and Dissolve Prop, grayed outside a library and with nothing selected (prop library plan, Task 9)', () => {
    const LIBRARY_ENTRIES: readonly string[] = ['prop.make', 'prop.update', 'prop.dissolve'];
    const prop = (s: Parameters<typeof menuEntries>[0]) => menuEntries(s, KEYMAP)!.entries.flatMap((e) => (e.kind === 'action' && e.submenu === TEXT.menu.prop && LIBRARY_ENTRIES.includes(e.action) ? [e] : []));
    // Left out, the prop fields read as no library.
    expect(prop({ mode: 'object', parts: 2, picked: 0, linked: false }).map((e) => [e.action, e.enabled, e.why])).toEqual([
      ['prop.make', false, TEXT.props.notLibrary],
      ['prop.update', false, TEXT.props.notLibrary],
      ['prop.dissolve', false, TEXT.props.notLibrary],
    ]);
    expect(prop({ mode: 'object', parts: 0, picked: 0, linked: false, props: { ...NO_PROPS, library: true } }).map((e) => [e.enabled, e.why])).toEqual([
      [false, TEXT.menu.needsParts], [false, TEXT.menu.needsParts], [false, TEXT.menu.needsParts],
    ]);
    const ALL = { ...NO_PROPS, library: true, canMake: true, canUpdate: true, canDissolve: true };
    expect(prop({ mode: 'object', parts: 2, picked: 0, linked: false, props: ALL }).every((e) => e.enabled)).toBe(true);
    // Each entry follows its own field: a prop's part selected, Make Prop is grayed and the other two on. The reason
    // names parts, so the right-click menu takes it from the action; the state carries none.
    expect(prop({ mode: 'object', parts: 1, picked: 0, linked: false, props: { ...ALL, canMake: false } }).map((e) => [e.action, e.enabled, e.why])).toEqual([
      ['prop.make', false, undefined], ['prop.update', true, undefined], ['prop.dissolve', true, undefined],
    ]);
    expect(prop({ mode: 'object', parts: 1, picked: 0, linked: false, props: { ...ALL, canUpdate: false, canDissolve: false } }).map((e) => [e.action, e.enabled])).toEqual([
      ['prop.make', true], ['prop.update', false], ['prop.dissolve', false],
    ]);
    // Edit mode's Mesh menu has none.
    expect(prop({ mode: 'edit', parts: 2, picked: 1, linked: false, props: ALL })).toEqual([]);
    // The app menu puts them in Object › Prop, after Snap.
    const app = menuTemplate({ platform: 'win32', dev: false, command: () => undefined, keymap: KEYMAP, clip: false, model: { mode: 'object', parts: 1, picked: 0, linked: false, props: ALL } });
    const object = app.find((m) => m.label === TEXT.menu.object)!.submenu as MenuItemConstructorOptions[];
    const labels = object.map((m) => m.label);
    expect(labels.indexOf(TEXT.menu.prop)).toBeGreaterThan(labels.indexOf(TEXT.cursor.snap));
    const sub = object.find((m) => m.label === TEXT.menu.prop)!.submenu as MenuItemConstructorOptions[];
    expect(sub.map((m) => [m.label, m.enabled])).toEqual([
      [TEXT.actions['prop.makeLocal'], false], [TEXT.actions['prop.revert'], false],
      [TEXT.actions['prop.make'], true], [TEXT.actions['prop.update'], true], [TEXT.actions['prop.dissolve'], true],
    ]);
  });

  it('Object › Prop starts with Make Local and Revert Overrides, grayed by the prop menu state with its reasons; Duplicate Linked grays for mixed parts (prop library plan, Task 12)', () => {
    const entry = (props: ModelMenuState['props'], a: string, parts = 1) =>
      menuEntries({ mode: 'object', parts, picked: 0, linked: false, ...(props ? { props } : {}) }, KEYMAP)!.entries.find((e) => e.kind === 'action' && e.action === a);
    // Left out, nothing is placed.
    expect(entry(undefined, 'prop.makeLocal')).toMatchObject({ enabled: false, why: TEXT.props.needsPlaced, submenu: TEXT.menu.prop });
    expect(entry(undefined, 'prop.revert')).toMatchObject({ enabled: false, why: TEXT.props.needsPlaced, submenu: TEXT.menu.prop });
    // A placed part: Make Local on; Revert needs something to revert.
    expect(entry({ ...NO_PROPS, placed: true }, 'prop.makeLocal')).toMatchObject({ enabled: true });
    expect(entry({ ...NO_PROPS, placed: true }, 'prop.revert')).toMatchObject({ enabled: false, why: TEXT.props.noOverrides });
    expect(entry({ ...NO_PROPS, placed: true, overridden: true }, 'prop.revert')).toMatchObject({ enabled: true });
    // Duplicate Linked: grayed for placed-prop parts mixed with others, with the page's reason; nothing selected says so.
    expect(entry({ ...NO_PROPS, placed: true, mixed: true }, 'object.duplicateLinked', 2)).toMatchObject({ enabled: false, why: TEXT.props.mixedDuplicate });
    expect(entry({ ...NO_PROPS, placed: true }, 'object.duplicateLinked', 2)).toMatchObject({ enabled: true });
    expect(entry(undefined, 'object.duplicateLinked', 0)).toMatchObject({ enabled: false, why: TEXT.menu.needsParts });
    // The app menu grays them the same way.
    const app = (props: ModelMenuState['props']) => {
      const object = menuTemplate({ platform: 'win32', dev: false, command: () => undefined, keymap: KEYMAP, clip: false, model: { mode: 'object', parts: 2, picked: 0, linked: false, ...(props ? { props } : {}) } })
        .find((m) => m.label === TEXT.menu.object)!.submenu as MenuItemConstructorOptions[];
      const sub = object.find((m) => m.label === TEXT.menu.prop)!.submenu as MenuItemConstructorOptions[];
      return [...sub.slice(0, 2).map((m) => m.enabled), object.find((m) => m.label === TEXT.menu.objectDuplicateLinked)!.enabled];
    };
    expect(app({ ...NO_PROPS, placed: true, overridden: true })).toEqual([true, true, true]);
    expect(app({ ...NO_PROPS, placed: true, mixed: true })).toEqual([true, false, false]);
    expect(app(undefined)).toEqual([false, false, true]);
  });

  it('Object › Show/Hide holds Hide Selected, Hide Unselected, Show Hidden, Lock Selected and Unlock All, in that order, in the app menu', () => {
    const o = menuEntries({ mode: 'object', parts: 0, picked: 0, linked: false }, KEYMAP)!.entries.flatMap((e) => (e.kind === 'action' && e.submenu === TEXT.menu.showHide ? [e] : []));
    expect(o.map((e) => [e.action, e.submenu, e.enabled])).toEqual([
      ['object.hide', TEXT.menu.showHide, false],
      ['object.hideUnselected', TEXT.menu.showHide, true],
      ['object.showHidden', TEXT.menu.showHide, true],
      ['object.lock', TEXT.menu.showHide, false],
      ['object.unlockAll', TEXT.menu.showHide, true],
    ]);
    const app = menuTemplate({ platform: 'win32', dev: false, command: () => undefined, keymap: KEYMAP, clip: false, model: { mode: 'object', parts: 1, picked: 0, linked: false } });
    const object = app.find((m) => m.label === TEXT.menu.object)!.submenu as MenuItemConstructorOptions[];
    const sh = object.find((m) => m.label === TEXT.menu.showHide)!.submenu as MenuItemConstructorOptions[];
    expect(sh.map((m) => [m.label, m.accelerator])).toEqual([
      [TEXT.menu.hideSelected, 'H'], [TEXT.menu.hideUnselected, 'Shift+H'], [TEXT.menu.showHidden, 'Alt+H'], [TEXT.menu.lockSelected, undefined], [TEXT.menu.unlockAll, undefined],
    ]);
    // View › Local View, with Numpad /.
    const view = app.find((m) => m.label === TEXT.menu.view)!.submenu as MenuItemConstructorOptions[];
    expect(view.find((m) => m.label === TEXT.menu.localView)).toMatchObject({ accelerator: 'numdiv' });
  });

  it('the menus know a linked duplicate from the companion, Unlink takes the selected ones out in one step, and Duplicate starts the copies', async () => {
    const companion = { ...api.EMPTY_COMPANION, links: { 'link-1': { parts: [{ id: 1, matrix: api.identity() }, { id: 3, matrix: api.translation([0, 9, 0]) }] } } };
    expect(anyLinked(companion, [2])).toBe(false);
    expect(anyLinked(companion, [2, 3])).toBe(true);
    const sent: api.CompanionEdit[] = [];
    const dup: boolean[] = [];
    const said: string[] = [];
    const menus = new ModelMenus({
      element: {} as HTMLElement,
      edit: { on: false } as never,
      host: () => ({ design: api.newDesign('spacecraft', 'D'), companion, companionEdit: async (e: api.CompanionEdit) => void sent.push(e) }) as never,
      selection: { ids: [2, 3] } as never,
      status: (m: string) => void said.push(m),
      menuPx: () => [0, 0],
      send: () => undefined,
      keymap: () => KEYMAP,
      duplicate: (linked) => void dup.push(linked),
    });
    expect(menus.state()).toMatchObject({ mode: 'object', linked: true });
    expect(menus.command('object.unlink')).toBe(true);
    expect(sent).toEqual([api.unlinkPart([3])]);
    expect(menus.command('object.duplicate')).toBe(true);
    expect(menus.command('object.duplicateLinked')).toBe(true);
    expect(dup).toEqual([false, true]);
    expect(said).toEqual([]);
  });

  it('Duplicate Linked links Hull and Mesh parts and copies any other part on its own, and says so', () => {
    const d = api.applyEdits(api.newDesign('spacecraft', 'D'), [
      api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [2, 2, 2]) }),
      api.addPartOfType('Door', { faces: api.box([5, 0, 0], [5.5, 4, 7]) }),
    ]).design;
    const m = api.translation([0, 10, 0]);
    expect(duplicateEdits(d, api.EMPTY_COMPANION, [1, 2], m, true)).toEqual({ edits: [api.duplicateLinked(1, m), api.duplicatePart(2, m)], note: TEXT.menu.notLinked });
    expect(duplicateEdits(d, api.EMPTY_COMPANION, [1], undefined, true)).toEqual({ edits: [api.duplicateLinked(1)], note: null });
    expect(duplicateEdits(d, api.EMPTY_COMPANION, [1, 2], m, false)).toEqual({ edits: [api.duplicatePart(1, m), api.duplicatePart(2, m)], note: null });
    // Both linked and plain copies in one step: the design gets two parts, the companion one link.
    const doc = new api.DesignDocument(d as never);
    doc.apply(api.commandOfEdits(duplicateEdits(d, api.EMPTY_COMPANION, [1, 2], m, true).edits, TEXT.menu.duplicateLinkedStep));
    expect(api.getPart(doc.design, 3)).not.toBeNull();
    expect(api.getPart(doc.design, 4)).not.toBeNull();
    expect(Object.values(doc.companion.links).map((g) => g.parts.map((p) => p.id))).toEqual([[1, 3]]);
    expect(doc.undoLabel).toBe(TEXT.menu.duplicateLinkedStep);
  });

  it('Duplicate Linked is grayed with its reason for parts of a placed prop selected with other parts, and on for placed parts alone', () => {
    // A one-part prop library, its prop placed linked in a design beside a Hull part of its own.
    const lib = new api.DesignDocument(api.applyEdit(api.newDesign('spacecraft', 'Props'), api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) })).design as never, {
      companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-m', next: 1, props: {} } },
    } as never);
    lib.apply(api.commandOfCompanionEdit(api.makeProp('Crate', [1])) as never);
    const doc = new api.DesignDocument(api.applyEdit(api.newDesign('spacecraft', 'D'), api.addPartOfType('Hull', { faces: api.box([5, 5, 5], [6, 6, 6]) })).design as never);
    const input = { design: lib.design as unknown as api.Design, companion: lib.companion as unknown as api.Companion, path: 'Props.SoH' };
    doc.apply(api.commandOf(api.placeProps(input, [{ prop: Object.keys(api.libraryOf(input.companion)!.props)[0]!, matrix: api.identity(), roomGroup: null }])) as never);
    let ids = [1, 2];
    const menus = new ModelMenus({
      element: {} as HTMLElement,
      edit: { on: false } as never,
      host: () => ({ design: doc.design, companion: doc.companion }) as never,
      selection: { get ids() { return ids; } } as never,
      status: () => undefined,
      menuPx: () => [0, 0],
      send: () => undefined,
      keymap: () => KEYMAP,
      duplicate: () => undefined,
    });
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    menus.register(r);
    expect(r.available('object.duplicateLinked', 'object')).toBe(TEXT.props.mixedDuplicate);
    expect(r.available('object.duplicate', 'object')).toBe(true);
    ids = [2];
    expect(r.available('object.duplicateLinked', 'object')).toBe(true);
  });

  it("Duplicate Linked's graying reads the ids its run checks: a hidden plain part selected with a placed part grays it, as the run refuses (prop library plan, Task 12)", () => {
    const lib = new api.DesignDocument(api.applyEdit(api.newDesign('spacecraft', 'Props'), api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) })).design as never, {
      companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-m', next: 1, props: {} } },
    } as never);
    lib.apply(api.commandOfCompanionEdit(api.makeProp('Crate', [1])) as never);
    const doc = new api.DesignDocument(api.applyEdit(api.newDesign('spacecraft', 'D'), api.addPartOfType('Hull', { faces: api.box([5, 5, 5], [6, 6, 6]) })).design as never);
    const input = { design: lib.design as unknown as api.Design, companion: lib.companion as unknown as api.Companion, path: 'Props.SoH' };
    doc.apply(api.commandOf(api.placeProps(input, [{ prop: Object.keys(api.libraryOf(input.companion)!.props)[0]!, matrix: api.identity(), roomGroup: null }])) as never);
    const hidden = new Set([1]);
    const menus = new ModelMenus({
      element: {} as HTMLElement,
      edit: { on: false } as never,
      host: () => ({ design: doc.design, companion: doc.companion }) as never,
      selection: { ids: [1, 2] } as never,
      status: () => undefined,
      menuPx: () => [0, 0],
      send: () => undefined,
      keymap: () => KEYMAP,
      duplicate: () => undefined,
      unpickable: () => hidden,
    });
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    menus.register(r);
    expect(() => duplicateEdits(doc.design as never, doc.companion as never, [1, 2], undefined, true, hidden)).toThrow(TEXT.props.mixedDuplicate);
    expect(menus.state().props?.mixed).toBe(true);
    expect(r.available('object.duplicateLinked', 'object')).toBe(TEXT.props.mixedDuplicate);
    expect(menuEntries(menus.state(), KEYMAP)!.entries.find((e) => e.kind === 'action' && e.action === 'object.duplicateLinked')).toMatchObject({ enabled: false });
  });

  it('the prop menu state goes to main whole: a partial one is a type error (prop library plan, Task 12)', () => {
    // @ts-expect-error: main keeps only a whole PropMenuState, so a page can't send part of one.
    const partial: ModelMenuState = { mode: 'object', parts: 0, picked: 0, linked: false, props: { library: true, canMake: false } };
    expect(partial.props).toBeDefined();
  });

  it("Duplicate Linked on some parts of a placed prop grows the selection to the prop's pickable parts before the move, so the preview shows what lands", () => {
    // A three-part prop placed linked (parts 2-4) beside a Hull part of the design's own (part 1); part 4 is hidden.
    const lib = new api.DesignDocument(api.applyEdits(api.newDesign('spacecraft', 'Props'), [
      api.addPartOfType('Mesh', { faces: api.box([0, 0, 2], [4, 2, 3]) }),
      api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 2]) }),
      api.addPartOfType('Mesh', { faces: api.box([3, 0, 0], [4, 1, 2]) }),
    ]).design as never, { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-g', next: 1, props: {} } } } as never);
    lib.apply(api.commandOfCompanionEdit(api.makeProp('Table', [1, 2, 3])) as never);
    const doc = new api.DesignDocument(api.applyEdit(api.newDesign('spacecraft', 'D'), api.addPartOfType('Hull', { faces: api.box([5, 5, 5], [6, 6, 6]) })).design as never);
    const input = { design: lib.design as unknown as api.Design, companion: lib.companion as unknown as api.Companion, path: 'Props.SoH' };
    doc.apply(api.commandOf(api.placeProps(input, [{ prop: Object.keys(api.libraryOf(input.companion)!.props)[0]!, matrix: api.identity(), roomGroup: null }])) as never);
    let ids: number[] = [2];
    const order: string[] = [];
    const menus = new ModelMenus({
      element: {} as HTMLElement,
      edit: { on: false } as never,
      host: () => ({ design: doc.design, companion: doc.companion }) as never,
      selection: { get ids() { return ids; }, set: (next: readonly number[]) => { order.push(`select ${[...next].join(',')}`); ids = [...next]; } } as never,
      status: () => undefined,
      menuPx: () => [0, 0],
      send: () => undefined,
      keymap: () => KEYMAP,
      duplicate: (linked) => void order.push(`duplicate ${linked} with ${ids.join(',')}`),
      unpickable: () => new Set([4]),
    });
    expect(menus.command('object.duplicateLinked')).toBe(true);
    expect(order).toEqual(['select 2,3', 'duplicate true with 2,3']);
    // The note counts pickable parts only: every visible part selected says nothing; fewer names the prop.
    const d = doc.design as unknown as api.Design;
    const c = doc.companion as unknown as api.Companion;
    expect(duplicateEdits(d, c, [2, 3], undefined, true, new Set([4])).note).toBeNull();
    expect(duplicateEdits(d, c, [2], undefined, true, new Set([4])).note).toBe(TEXT.props.duplicatedWhole('Table'));
    // Shift+D and a selection with no placed part leave the selection alone.
    order.length = 0;
    ids = [2];
    menus.command('object.duplicate');
    ids = [1];
    menus.command('object.duplicateLinked');
    expect(order).toEqual(['duplicate false with 2', 'duplicate true with 1']);
  });

  it('the right click on picked parts offers a door, gear and a turret, grayed by kind, and unwrap; edit mode offers unwrap and seams', () => {
    const actions = (s: ModelMenuState) => contextEntries(s, KEYMAP)!.entries.flatMap((e) => (e.kind === 'action' ? [[e.action, e.enabled] as const] : []));
    const picked = actions({ mode: 'object', parts: 1, picked: 0, linked: false, door: 'leaves', gear: 'gear', turret: 'none' });
    expect(picked.slice(-4)).toEqual([['door.make', true], ['gear.make', false], ['turret.make', false], ['uv.unwrapMenu', true]]);
    expect(actions({ mode: 'object', parts: 0, picked: 0, linked: false }).map(([a]) => a)).not.toContain('door.make');
    expect(actions({ mode: 'edit', parts: 1, picked: 1, linked: false }).slice(-2).map(([a]) => a)).toEqual(['uv.unwrapMenu', 'mesh.seamMenu']);
    // The tools stay last, after their own line.
    const all = contextEntries({ mode: 'object', parts: 1, picked: 0, linked: false }, KEYMAP)!.entries;
    expect(all.slice(-2).map((e) => e.kind)).toEqual(['separator', 'hullTools']);
  });

  it('the Object menu lists the object-mode hull tools', () => {
    const o = menuEntries({ mode: 'object', parts: 1, picked: 0, linked: false }, KEYMAP)!;
    const hull = o.entries.find((e) => e.kind === 'hullTools');
    expect(hull).toMatchObject({ kind: 'hullTools', mode: 'object', label: TEXT.menu.tools, enabled: true });
    const tools = (e: unknown): string[] => (e as { tools: readonly { action: string; label: string }[] }).tools.map((t) => t.label);
    const H = TEXT.hullTools;
    expect(tools(hull)).toEqual([H.subdivideParts, H.slicePart, H.cutPart, H.addPlates, H.bridge, H.decimateParts, H.shellPart, H.deformPart, H.arrayPart, H.symmetrizePart, H.filletParts, H.conformToSurface]);
    // The Mesh menu lists the edit-mode tools and those of both modes (Slice, Bridge, Conform to surface), after a separator
    const mesh = menuEntries({ mode: 'edit', parts: 1, picked: 1, linked: false }, KEYMAP)!.entries;
    const at = mesh.findIndex((e) => e.kind === 'hullTools');
    expect(mesh[at - 1]?.kind).toBe('separator');
    expect(tools(mesh[at])).toEqual([H.knifeCut, H.slicePart, H.loopCut, H.pushPull, H.inset, H.bevelEdges, H.bridge, H.conformToSurface]);
    // The right-click list shows each tool's key at its right, as the keys list words it; the key isn't one the list takes
    const choices = hullToolChoices((mesh[at] as { tools: Parameters<typeof hullToolChoices>[0] }).tools);
    expect(choices.map((c) => c.key?.shown)).toEqual(['K', undefined, chordText({ code: 'KeyR', ctrl: true }), undefined, 'I', chordText({ code: 'KeyB', ctrl: true }), undefined, undefined]);
    expect(choices.every((c) => c.key?.code === undefined)).toBe(true);
  });

  it('the right-click menu leads to the hull tools: its entry opens the list at the same place, and a pick opens the tool', () => {
    const opened: string[] = [];
    const menus = new ModelMenus({
      element: {} as HTMLElement,
      edit: { on: false } as never,
      host: (() => undefined) as never,
      selection: { ids: [] } as never,
      status: () => undefined,
      menuPx: () => [0, 0],
      send: () => undefined,
      keymap: () => KEYMAP,
      hull: (op) => void opened.push(op),
    });
    expect(menus.command('hull.subdivideParts')).toBe(true);
    expect(opened).toEqual(['subdivideParts']);
    expect(KEYMAP.find((b) => b.action === 'tool.hull')).toMatchObject({ group: 'Edit' });
  });

  it('the Door menu shows in object mode with Make enabled only for leaves', () => {
    const d = api.applyEdits(api.newDesign('spacecraft', 'D'), [
      api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.5, 3, 6]) }),
      api.addPartOfType('Hull', { faces: api.box([5, 0, 0], [5.5, 3, 6]) }),
      api.addDoor(api.box([20, 0, 0], [20.5, 3, 6])),
    ]).design;
    const [mesh, hull, door] = d.parts.map((p) => p.id) as [number, number, number];
    const sel = { ids: [mesh] as number[] };
    let mode: 'object' | 'edit' = 'object';
    let hidden = new Set<number>();
    const menus = new ModelMenus({
      element: {} as HTMLElement,
      edit: {
        get on() {
          return mode === 'edit';
        },
        selection: null,
      } as never,
      host: () => ({ design: d, companion: api.EMPTY_COMPANION }) as never,
      selection: sel as never,
      status: () => undefined,
      menuPx: () => [0, 0],
      send: () => undefined,
      keymap: () => KEYMAP,
      unpickable: () => hidden,
    });
    const make = (): MenuItemConstructorOptions | null => {
      const top = menuTemplate({ platform: 'win32', dev: false, command: () => undefined, keymap: KEYMAP, clip: false, model: menus.state() }).find((m) => m.label === TEXT.menu.movingParts);
      return top ? (top.submenu as MenuItemConstructorOptions[])[1]! : null;
    };
    expect(menus.state().door).toBe('leaves');
    expect(make()).toMatchObject({ label: TEXT.actions['door.make'], enabled: true });
    sel.ids = [mesh, hull];
    expect(make()?.enabled).toBe(true);
    sel.ids = [door];
    expect(menus.state().door).toBe('door');
    expect(make()?.enabled).toBe(false);
    sel.ids = [mesh, door];
    expect(menus.state().door).toBe('none');
    expect(make()?.enabled).toBe(false);
    // A hidden part is out of the selection the door is made of.
    sel.ids = [mesh, door];
    hidden = new Set([door]);
    expect(menus.state().door).toBe('leaves');
    hidden = new Set();
    sel.ids = [mesh];
    // Edit mode: Moving Parts stays in the bar, grayed.
    mode = 'edit';
    expect(menus.state().door).toBe('none');
    expect(make()).toMatchObject({ label: TEXT.actions['door.make'], enabled: false });
  });

  it("a step that turns the selected Mesh into a door under the same id refreshes the Door menu's state sent to main", () => {
    const before = api.applyEdits(api.newDesign('spacecraft', 'D'), [api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.5, 3, 6]) })]).design;
    const mesh = before.parts[0]!.id;
    // A door put in the Mesh's place under its id, as a step of Claude's could (run_script, apply_edits): core's own door
    // makers take a new id, so the selection would drop the Mesh; this is the case where it can't.
    const door = api.applyEdits(api.newDesign('spacecraft', 'D'), [api.addDoor(api.box([0, 0, 0], [0.5, 3, 6]))]).design.parts[0]!;
    const after = { ...before, parts: [{ ...door, id: mesh }] } as api.Design;
    expect(api.partTypeName(api.getPart(after, mesh)!.type)).toBe('Door');
    let d = before;
    const sent: ModelMenuState[] = [];
    const menus = new ModelMenus({
      element: {} as HTMLElement,
      edit: { on: false, selection: null } as never,
      host: () => ({ design: d, companion: api.EMPTY_COMPANION }) as never,
      selection: { ids: [mesh] } as never,
      status: () => undefined,
      menuPx: () => [0, 0],
      send: (st) => void sent.push(st),
      keymap: () => KEYMAP,
      frame: (fn) => fn(),
    });
    menus.changed();
    expect(sent.at(-1)?.door).toBe('leaves');
    // The view calls changed() on every step the host makes, Claude's too (view-pane.ts bindHost): the selection's ids
    // are the same, and the state follows the design.
    d = after;
    menus.changed();
    expect(sent.at(-1)?.door).toBe('door');
    expect(sent).toHaveLength(2);
  });
});

