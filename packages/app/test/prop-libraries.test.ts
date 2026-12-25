// SPDX-License-Identifier: MIT
// The page's prop libraries (renderer/props/libraries.ts, prop library plan, Task 13): the libraries a design's placed
// props come from, read through main when the design opens, when a library is saved in any tab and on Reload Library;
// one "Update Props" step when a prop is out of date, waiting while a move runs or edit mode is on a part it would
// change; a save notice reading only its own library and updating only the props that changed since this tab last read
// it, so an undone update stays undone; a missing library kept as last known data, said once, and relocated. The page is
// a real one over the two workers (helpers/loop-host.ts); main's reads and the Relocate pick are faked.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { MenuItemConstructorOptions } from 'electron';
import { menuTemplate } from '../src/main/menu';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { searchEntries } from '../src/renderer/actions/search';
import { PropLibraries } from '../src/renderer/props/libraries';
import { registerLibraryActions } from '../src/renderer/props/prop-actions';
import { propRun } from '../src/renderer/props/prop-panel';
import { KEYMAP } from '../src/shared/keys';
import { NO_PROPS } from '../src/shared/prop-menu';
import type { DrydockBridge, LibraryRead } from '../src/shared/ipc';
import { TEXT } from '../src/shared/text';
import { loopDoc, settle } from './helpers/loop-host';

const typeOf = (p: api.Part): string => api.partTypeName(p.type);
const newIds = (before: api.Design, after: api.Design): number[] => {
  const had = new Set(before.parts.map((p) => p.id));
  return after.parts.map((p) => p.id).filter((id) => !had.has(id));
};

/**
 * The plan's library fixture, this file's own copy: `table` (three Mesh parts and one Hull part, two palette slots
 * used), `terminal` (one Mesh part with a lit face) and `door` (two rooms 1.5 ft apart, addDoorBetween's door with its
 * doorway void, walk path and lining; the prop holds those, not the rooms), with a library key holding the three props.
 * `members` are each prop's library part ids by name.
 */
function library() {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Props') as never, { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-test', next: 1, props: {} } } } as never);
  const add = (e: api.Edit): number => {
    const before = doc.design as unknown as api.Design;
    doc.apply(api.commandOf(e) as never);
    return newIds(before, doc.design as unknown as api.Design)[0]!;
  };
  const table = [
    add(api.addPartOfType('Mesh', { faces: api.box([0, 0, 2.5], [4, 2, 3]) })),
    add(api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.3, 0.3, 2.5]) })),
    add(api.addPartOfType('Mesh', { faces: api.box([3.7, 0, 0], [4, 0.3, 2.5]) })),
    add(api.addPartOfType('Hull', { faces: api.box([0, 1.7, 0], [4, 2, 2.5]) })),
  ];
  doc.apply(api.commandOf(api.setFaceAttributes(table[1]!, 'all', { texIndex: 2 })) as never);
  const terminal = add(api.addPartOfType('Mesh', { faces: api.box([10, 0, 0], [11, 1, 4]) }));
  doc.apply(api.commandOf(api.setFaceAttributes(terminal, [0], { selfIllumination: 1 })) as never);
  const back = add(api.addRoom({ box: [[0, 20, 0], [20, 36, 12]] }, { name: 'Bridge' }));
  const front = add(api.addRoom({ box: [[21.5, 20, 0], [41.5, 36, 12]] }, { name: 'Hold' }));
  const beforeDoor = doc.design as unknown as api.Design;
  doc.apply(api.commandOf(api.addDoorBetween(back, front, { center: [20.75, 28, 4] })) as never);
  const door = newIds(beforeDoor, doc.design as unknown as api.Design);
  const ce = (e: api.CompanionEdit) => api.commandOfCompanionEdit(e) as never;
  doc.apply(ce(api.makeProp('Table', table)));
  doc.apply(ce(api.makeProp('Terminal', [terminal])));
  doc.apply(ce(api.makeProp('Door', door)));
  const lib = { design: doc.design as unknown as api.Design, companion: doc.companion as unknown as api.Companion, path: 'Props.SoH' };
  const keys = Object.fromEntries(Object.entries(api.libraryOf(lib.companion)!.props).map(([k, p]) => [p.name, k])) as Record<'Table' | 'Terminal' | 'Door', string>;
  return { lib, keys, table, terminal };
}

/** A library as main reads it at `ref`. */
const readOf = (lib: { design: api.Design; companion: api.Companion }, ref: string): LibraryRead => ({
  ok: true,
  ref,
  bytes: api.saveDesign(lib.design),
  companionText: api.writeCompanion(lib.companion),
});

/**
 * The target design (two rooms and a Hull part of its own) with the table and the terminal placed linked from
 * Props.SoH, open in a page over the two workers, and a PropLibraries over it with main's reads faked: `files` holds
 * what each ref reads as now (none: missing). `busy`, `editing` and `shown` stand for the view's state; `idle()` tells
 * the waiting libraries a move or edit mode ended.
 */
async function opened() {
  const f = library();
  let d = api.applyEdits(api.newDesign('spacecraft', 'Ship'), [
    api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Mess' }),
    api.addPartOfType('Hull', { faces: api.box([60, 60, 0], [62, 62, 2]) }),
  ]).design;
  const plain = d.parts.at(-1)!.id;
  const doc = new api.DesignDocument(d as never);
  doc.apply(api.commandOf(api.placeProps(f.lib, [{ prop: f.keys.Table, matrix: api.translation([2, 2, 0]), roomGroup: 'Mess' }], true)) as never);
  const table = newIds(d, doc.design as unknown as api.Design);
  d = doc.design as unknown as api.Design;
  doc.apply(api.commandOf(api.placeProps(f.lib, [{ prop: f.keys.Terminal, matrix: api.translation([10, 2, 0]), roomGroup: 'Mess' }], true)) as never);
  const terminal = newIds(d, doc.design as unknown as api.Design);
  const loop = loopDoc();
  const { host } = await loop.open(api.saveDesign(doc.design as unknown as api.Design), api.writeCompanion(doc.companion as unknown as api.Companion));
  await settle();
  const files = new Map<string, LibraryRead>([['Props.SoH', readOf(f.lib, 'Props.SoH')]]);
  const reads: string[] = [];
  const said: { text: string; kind: string | undefined }[] = [];
  const idles = new Set<() => void>();
  const view = { busy: false, editing: null as number | null, shown: true };
  let pick: Awaited<ReturnType<DrydockBridge['relocateLibrary']>> = { ok: false, reason: 'cancelled' };
  // The host the libraries see: the page's own, whose edit can be made to fail (the worker gone mid-update).
  const fail = { edit: false };
  const seen = new Proxy(host, {
    get: (target, p) => {
      if (p === 'edit' && fail.edit) return async () => {
        throw new Error('the document worker stopped');
      };
      const v = Reflect.get(target, p, target) as unknown;
      return typeof v === 'function' ? (v as (...a: unknown[]) => unknown).bind(target) : v;
    },
  });
  const libs = new PropLibraries({
    project: () => true,
    host: () => seen,
    read: async (ref) => {
      reads.push(ref);
      return files.get(ref) ?? { ok: false, reason: 'missing' };
    },
    pick: async () => pick,
    status: (text, kind) => void said.push({ text, kind }),
    busy: (parts) => view.busy || (view.editing !== null && parts.includes(view.editing)),
    idle: (fn) => {
      idles.add(fn);
      return () => void idles.delete(fn);
    },
    shown: () => view.shown,
  });
  /** The library changed and saved: what main reads at Props.SoH now. */
  const saveLibrary = (change: (l: typeof f.lib) => typeof f.lib): void => {
    f.lib = change(f.lib);
    files.set('Props.SoH', readOf(f.lib, 'Props.SoH'));
  };
  const idle = (): void => {
    for (const fn of [...idles]) fn();
  };
  const placedKey = (id: number): string => api.placedOf(host.companion, id)!.key;
  return {
    ...f, host, libs, files, reads, said, view, idle, plain, fail, placedTable: table, placedTerminal: terminal, placedKey, saveLibrary,
    setPick: (p: typeof pick) => void (pick = p),
  };
}

/** The library with the first table leg painted lit: the table is out of date in the design. */
const paintLeg = (o: { table: number[] }) => (l: { design: api.Design; companion: api.Companion; path: string }) => ({
  ...l,
  design: api.applyEdit(l.design, api.setFaceAttributes(o.table[1]!, [0], { selfIllumination: 1 })).design,
});
/** The library with the second table leg painted lit. */
const paintOtherLeg = (o: { table: number[] }) => (l: { design: api.Design; companion: api.Companion; path: string }) => ({
  ...l,
  design: api.applyEdit(l.design, api.setFaceAttributes(o.table[2]!, [0], { selfIllumination: 1 })).design,
});

describe('PropLibraries', () => {
  it("refresh('open') with the library changed: one 'Update Props' step and a note naming the prop", async () => {
    const t = await opened();
    t.saveLibrary(paintLeg(t));
    await t.libs.refresh('open');
    await settle();
    expect(t.host.undoLabel).toBe(TEXT.props.updateStep);
    expect(t.said).toHaveLength(1);
    expect(t.said[0]!.text).toContain('"Table"');
    expect(t.said[0]!.text).not.toContain('"Terminal"');
    // The update reaches the game's file only once the design is saved, and the note says so.
    expect(t.said[0]!.text).toContain(TEXT.props.saveToKeep);
    expect(t.libs.status(t.placedKey(t.placedTable[0]!))).toBe('current');
    // One undo takes the whole update back.
    await t.host.undo();
    await settle();
    expect(t.host.undoLabel).toBeNull();
  });

  it('refresh with nothing changed: no step', async () => {
    const t = await opened();
    await t.libs.refresh('open');
    await settle();
    expect(t.host.undoLabel).toBeNull();
    expect(t.said).toEqual([]);
    expect(t.reads).toEqual(['Props.SoH']);
    expect(t.libs.status(t.placedKey(t.placedTable[0]!))).toBe('current');
    // Reload, asked for, says there was nothing to update.
    await t.libs.refresh('reload');
    await settle();
    expect(t.host.undoLabel).toBeNull();
    expect(t.said.map((s) => s.text)).toEqual([TEXT.props.reloadCurrent]);
  });

  it('refresh during a move waits, then runs once the move ends', async () => {
    const t = await opened();
    t.saveLibrary(paintLeg(t));
    t.view.busy = true;
    const done = t.libs.refresh('open');
    await settle();
    expect(t.host.undoLabel).toBeNull();
    // The status line says the update waits for the move.
    expect(t.said.map((x) => x.text)).toEqual([TEXT.props.updateWaits]);
    // The move ends: the update runs once.
    t.view.busy = false;
    t.idle();
    await done;
    await settle();
    expect(t.host.undoLabel).toBe(TEXT.props.updateStep);
    await t.host.undo();
    await settle();
    expect(t.host.undoLabel).toBeNull();
  });

  it('refresh while edit mode is on a placed leg waits until edit mode ends; edit mode on an unrelated part does not', async () => {
    const t = await opened();
    t.saveLibrary(paintLeg(t));
    // Edit mode on the plain Hull part: the update runs at once.
    t.view.editing = t.plain;
    await t.libs.refresh('open');
    await settle();
    expect(t.host.undoLabel).toBe(TEXT.props.updateStep);
    await t.host.undo();
    await settle();
    // Edit mode on a placed table leg: the update waits for it to end.
    t.view.editing = t.placedTable[1]!;
    const done = t.libs.refresh('reload');
    await settle();
    expect(t.host.undoLabel).toBeNull();
    // Still on the leg when something else ends: it keeps waiting.
    t.idle();
    await settle();
    expect(t.host.undoLabel).toBeNull();
    t.view.editing = null;
    t.idle();
    await done;
    await settle();
    expect(t.host.undoLabel).toBe(TEXT.props.updateStep);
  });

  it('undo an update, then a save of the same library with no change to that prop: no step, redo kept; a save changing the prop: one update', async () => {
    const t = await opened();
    t.saveLibrary(paintLeg(t));
    await t.libs.refresh('open');
    await settle();
    await t.host.undo();
    await settle();
    expect(t.host.redoLabel).toBe(TEXT.props.updateStep);
    // The library saved again, the table as before: the undone update stays undone.
    await t.libs.refresh('saved', 'lib-test');
    await settle();
    expect(t.host.undoLabel).toBeNull();
    expect(t.host.redoLabel).toBe(TEXT.props.updateStep);
    expect(t.libs.status(t.placedKey(t.placedTable[0]!))).toBe('outOfDate');
    // A save changing the table: one update, from the library as it is now.
    t.saveLibrary(paintOtherLeg(t));
    t.said.length = 0;
    await t.libs.refresh('saved', 'lib-test');
    await settle();
    expect(t.host.undoLabel).toBe(TEXT.props.updateStep);
    expect(t.libs.status(t.placedKey(t.placedTable[0]!))).toBe('current');
    expect(t.said).toHaveLength(1);
    expect(t.said[0]!.text).toContain('"Table"');
    await t.host.undo();
    await settle();
    expect(t.host.undoLabel).toBeNull();
  });

  it("a save notice for another library's id reads nothing", async () => {
    const t = await opened();
    await t.libs.refresh('open');
    t.reads.length = 0;
    t.saveLibrary(paintLeg(t));
    await t.libs.refresh('saved', 'lib-other');
    await settle();
    expect(t.reads).toEqual([]);
    expect(t.host.undoLabel).toBeNull();
    expect(t.said).toEqual([]);
    // The same library's save does read it, and updates the table.
    await t.libs.refresh('saved', 'lib-test');
    await settle();
    expect(t.reads).toEqual(['Props.SoH']);
    expect(t.host.undoLabel).toBe(TEXT.props.updateStep);
  });

  it("after undo of the update, status is outOfDate and refresh('reload') updates again with a note", async () => {
    const t = await opened();
    t.saveLibrary(paintLeg(t));
    await t.libs.refresh('open');
    await settle();
    await t.host.undo();
    await settle();
    const key = t.placedKey(t.placedTable[0]!);
    expect(t.libs.status(key)).toBe('outOfDate');
    // Nothing became an override by the undo.
    expect(api.propOverrides(t.host.design, t.host.companion).size).toBe(0);
    t.said.length = 0;
    await t.libs.refresh('reload');
    await settle();
    expect(t.host.undoLabel).toBe(TEXT.props.updateStep);
    expect(t.libs.status(key)).toBe('current');
    expect(t.said).toHaveLength(1);
    expect(t.said[0]!.text).toContain('"Table"');
  });

  it('a missing library: status missing, one note, the parts unchanged; relocate to a copy: current', async () => {
    const t = await opened();
    t.files.delete('Props.SoH');
    const before = api.saveDesign(t.host.design);
    let menuTold = 0;
    t.libs.onStatus(() => void menuTold++);
    await t.libs.refresh('open');
    await settle();
    const key = t.placedKey(t.placedTable[0]!);
    expect(t.libs.status(key)).toBe('missing');
    expect(t.libs.menu()).toEqual({ project: true, relocatable: true, anyPlaced: true });
    expect(menuTold).toBeGreaterThan(0);
    expect(t.host.undoLabel).toBeNull();
    expect(Buffer.from(api.saveDesign(t.host.design)).equals(Buffer.from(before))).toBe(true);
    expect(t.said.map((s) => s.text)).toEqual([TEXT.props.why.missing('Props.SoH')]);
    expect(t.said[0]!.kind).toBe('warning');
    // A save of the library elsewhere, still not at the ref: said once, not again.
    await t.libs.refresh('saved', 'lib-test');
    await settle();
    expect(t.said).toHaveLength(1);
    // Relocate to another library: refused in core's words, nothing changed.
    const other = { ...t.lib, companion: { ...t.lib.companion, library: { ...api.libraryOf(t.lib.companion)!, id: 'lib-other' } } as api.Companion };
    t.files.set('Other.SoH', readOf(other, 'Other.SoH'));
    t.setPick({ ok: true, ref: 'Other.SoH', id: 'lib-other' });
    await t.libs.relocate(Object.keys(api.placedPropsOf(t.host.companion).libraries)[0]!);
    await settle();
    expect(t.host.undoLabel).toBeNull();
    expect(t.said.at(-1)!.kind).toBe('problem');
    expect(t.said.at(-1)!.text).toContain('Other.SoH');
    expect(t.libs.status(key)).toBe('missing');
    // Relocate to a copy of the library: one step, then current, and nothing left to relocate.
    t.files.set('Moved.SoH', readOf(t.lib, 'Moved.SoH'));
    t.setPick({ ok: true, ref: 'Moved.SoH', id: 'lib-test' });
    await t.libs.relocate(Object.keys(api.placedPropsOf(t.host.companion).libraries)[0]!);
    await settle();
    expect(t.host.undoLabel).toBe('Relocate Library'); // the core's name for the step, not a text of the app's
    expect(Object.values(api.placedPropsOf(t.host.companion).libraries).map((r) => r.path)).toEqual(['Moved.SoH']);
    expect(t.libs.status(key)).toBe('current');
    expect(t.libs.menu().relocatable).toBe(false);
    // Undone, the ref leads to the missing file again.
    await t.host.undo();
    await settle();
    expect(t.libs.status(key)).toBe('missing');
    expect(t.libs.menu().relocatable).toBe(true);
  });

  it("a library that can't be read is said as such, not as missing", async () => {
    const t = await opened();
    t.files.set('Props.SoH', { ok: false, reason: 'unreadable', detail: 'Access is denied.' });
    await t.libs.refresh('open');
    await settle();
    expect(t.libs.status(t.placedKey(t.placedTable[0]!))).toBe('unreadable');
    expect(t.said.map((s) => s.text)).toEqual([TEXT.props.why.unreadable('Props.SoH', 'Access is denied.')]);
    expect(t.host.undoLabel).toBeNull();
  });

  it('a prop the library lost: its copies stay, said once per library state, not on every save', async () => {
    const t = await opened();
    await t.libs.refresh('open');
    // The terminal dissolved in the library and saved.
    t.saveLibrary((l) => {
      const doc = new api.DesignDocument(l.design as never, { companion: l.companion } as never);
      doc.apply(api.commandOfCompanionEdit(api.dissolveProp(t.keys.Terminal)) as never);
      return { ...l, companion: doc.companion as unknown as api.Companion };
    });
    await t.libs.refresh('saved', 'lib-test');
    await settle();
    expect(t.host.undoLabel).toBeNull();
    expect(t.libs.status(t.placedKey(t.placedTerminal[0]!))).toBe('notInLibrary');
    expect(t.said).toHaveLength(1);
    expect(t.said[0]!.text).toContain('"Terminal"');
    // Saved again with nothing new: nothing said.
    await t.libs.refresh('saved', 'lib-test');
    await settle();
    expect(t.said).toHaveLength(1);
  });

  it("a hidden tab's update notes wait until the tab is shown", async () => {
    const t = await opened();
    t.view.shown = false;
    t.saveLibrary(paintLeg(t));
    await t.libs.refresh('saved', 'lib-test');
    await settle();
    // The update is made in the hidden tab's own history; its note waits.
    expect(t.host.undoLabel).toBe(TEXT.props.updateStep);
    expect(t.said).toEqual([]);
    t.view.shown = true;
    t.libs.tabShown();
    expect(t.said).toHaveLength(1);
    expect(t.said[0]!.text).toContain('"Table"');
    // Said once.
    t.libs.tabShown();
    expect(t.said).toHaveLength(1);
  });

  it('an Add › Prop panel open when an update lands closes, as for any other step', async () => {
    const t = await opened();
    await t.libs.refresh('open');
    const told = { closed: 0 };
    const run = propRun(t.host, t.lib, [5, 8, 0], { closed: () => told.closed++, took: () => undefined, built: () => undefined });
    expect(await run.start()).toBe(true);
    await settle();
    expect(t.host.undoLabel).toBe(TEXT.props.place);
    expect(run.open).toBe(true);
    t.saveLibrary(paintLeg(t));
    await t.libs.refresh('saved', 'lib-test');
    await settle();
    expect(t.host.undoLabel).toBe(TEXT.props.updateStep);
    expect(run.open).toBe(false);
    expect(told.closed).toBe(1);
    expect(t.host.design.parts.filter((p) => typeOf(p) === 'Mesh').length).toBeGreaterThan(0);
  });

  it('File › Prop Library: Reload Library and Relocate Library… gray by the prop menu state, and F3 and the actions say the same reason', () => {
    const fileLibrary = (props: typeof NO_PROPS | undefined) => {
      const top = menuTemplate({ platform: 'win32', dev: false, command: () => undefined, keymap: KEYMAP, clip: false, ...(props ? { model: { mode: null, parts: 0, picked: 0, linked: false, props } } : {}) });
      const file = top.find((m) => m.label === TEXT.menu.file)!.submenu as MenuItemConstructorOptions[];
      const sub = file.find((m) => m.label === TEXT.menu.propLibrary)!.submenu as MenuItemConstructorOptions[];
      return [sub.find((i) => i.label === TEXT.actions['library.reload'])?.enabled, sub.find((i) => i.label === TEXT.menu.relocateLibrary)?.enabled];
    };
    // Before the page says, and with nothing placed and every library found: both grayed.
    expect(fileLibrary(undefined)).toEqual([false, false]);
    expect(fileLibrary(NO_PROPS)).toEqual([false, false]);
    expect(fileLibrary({ ...NO_PROPS, anyPlaced: true })).toEqual([true, false]);
    expect(fileLibrary({ ...NO_PROPS, anyPlaced: true, relocatable: true })).toEqual([true, true]);
    // The actions and F3, from the same fields, in either mode.
    const state = { anyPlaced: false, relocatable: false };
    const ran: string[] = [];
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    registerLibraryActions(r, {
      project: () => true,
      open: () => undefined,
      anyPlaced: () => state.anyPlaced,
      relocatable: () => state.relocatable,
      reload: () => void ran.push('reload'),
      relocate: () => void ran.push('relocate'),
    });
    const f3 = (a: string, mode: 'object' | 'edit') => searchEntries(r, KEYMAP, mode).find((e) => e.id === a)?.available;
    for (const mode of ['object', 'edit'] as const) {
      expect(f3('library.reload', mode)).toBe(TEXT.props.reloadNeedsPlaced);
      expect(f3('library.relocate', mode)).toBe(TEXT.props.nothingToRelocate);
    }
    expect(r.available('library.reload', 'object')).toBe(TEXT.props.reloadNeedsPlaced);
    state.anyPlaced = true;
    state.relocatable = true;
    expect(f3('library.reload', 'edit')).toBe(true);
    expect(f3('library.relocate', 'object')).toBe(true);
    void r.run('library.reload', 'object');
    void r.run('library.relocate', 'edit');
    expect(ran).toEqual(['reload', 'relocate']);
  });

  it("menu() says whether the design has placed props, so the menus off the Model tab needn't read the document", async () => {
    const t = await opened();
    expect(t.libs.menu().anyPlaced).toBe(true);
    let told = 0;
    t.libs.onStatus(() => void told++);
    await t.libs.refresh('open');
    // Every placed part deleted: none left.
    await t.host.edit('Delete', [...t.placedTable, ...t.placedTerminal].map((id) => api.deletePart(id)));
    await settle();
    expect(t.libs.menu().anyPlaced).toBe(false);
    expect(told).toBeGreaterThan(1);
  });

  it('a Save As into another folder reads the rebased ref: a library missing from there shows missing and Relocate is on, with no step', async () => {
    const t = await opened();
    await t.libs.refresh('open');
    expect(t.libs.menu().relocatable).toBe(false);
    // The design saved one folder down: its ref is rebased to ../Props.SoH, where nothing is.
    await t.host.renameLibraryPaths({ 'Props.SoH': '../Props.SoH' });
    await settle();
    const key = t.placedKey(t.placedTable[0]!);
    expect(t.reads).toContain('../Props.SoH');
    expect(t.libs.status(key)).toBe('missing');
    expect(t.libs.menu().relocatable).toBe(true);
    expect(t.host.undoLabel).toBeNull();
  });

  it('a Save As reading the rebased ref finds a prop out of date after an undone update, and makes no step', async () => {
    const t = await opened();
    t.saveLibrary(paintLeg(t));
    await t.libs.refresh('open');
    await settle();
    await t.host.undo();
    await settle();
    t.files.set('../Props.SoH', t.files.get('Props.SoH')!);
    await t.host.renameLibraryPaths({ 'Props.SoH': '../Props.SoH' });
    await settle();
    expect(t.reads).toContain('../Props.SoH');
    expect(t.libs.status(t.placedKey(t.placedTable[0]!))).toBe('outOfDate');
    expect(t.host.undoLabel).toBeNull();
    expect(t.host.redoLabel).toBe(TEXT.props.updateStep);
  });

  it('a design with no folder to read libraries from: its own status, the status line says why, and Relocate stays off', async () => {
    const t = await opened();
    t.files.set('Props.SoH', { ok: false, reason: 'noProject' });
    await t.libs.refresh('open');
    await settle();
    expect(t.libs.status(t.placedKey(t.placedTable[0]!))).toBe('noProject');
    expect(t.said.map((x) => x.text)).toEqual([TEXT.props.why.noProject]);
    expect(t.libs.menu().relocatable).toBe(false);
  });

  it('an update that fails is tried again on the next save of the library, the table unchanged since', async () => {
    const t = await opened();
    await t.libs.refresh('open');
    t.saveLibrary(paintLeg(t));
    t.fail.edit = true;
    await t.libs.refresh('saved', 'lib-test');
    await settle();
    expect(t.host.undoLabel).toBeNull();
    expect(t.said.at(-1)!.kind).toBe('warning');
    t.fail.edit = false;
    await t.libs.refresh('saved', 'lib-test');
    await settle();
    expect(t.host.undoLabel).toBe(TEXT.props.updateStep);
  });

  it('notes held for a hidden tab are said with the gravest kind among them', async () => {
    const t = await opened();
    t.view.shown = false;
    t.files.delete('Props.SoH');
    await t.libs.refresh('open');
    t.setPick({ ok: true, ref: 'Other.SoH', id: 'lib-other' });
    await t.libs.relocate(Object.keys(api.placedPropsOf(t.host.companion).libraries)[0]!);
    await settle();
    expect(t.said).toEqual([]);
    t.view.shown = true;
    t.libs.tabShown();
    expect(t.said).toHaveLength(1);
    expect(t.said[0]!.kind).toBe('problem');
    expect(t.said[0]!.text).toContain(TEXT.props.why.missing('Props.SoH'));
  });

  it('Relocate: a picked design that is no library says so; Cancel changes and says nothing', async () => {
    const t = await opened();
    t.files.delete('Props.SoH');
    await t.libs.refresh('open');
    const key = Object.keys(api.placedPropsOf(t.host.companion).libraries)[0]!;
    t.said.length = 0;
    t.setPick({ ok: false, reason: 'notLibrary' });
    await t.libs.relocate(key);
    await settle();
    expect(t.said).toEqual([{ text: TEXT.props.relocateNotLibrary, kind: 'problem' }]);
    expect(t.host.undoLabel).toBeNull();
    t.said.length = 0;
    t.setPick({ ok: false, reason: 'cancelled' });
    await t.libs.relocate(key);
    await settle();
    expect(t.said).toEqual([]);
    expect(t.host.undoLabel).toBeNull();
    expect(Object.values(api.placedPropsOf(t.host.companion).libraries).map((r) => r.path)).toEqual(['Props.SoH']);
  });
});
