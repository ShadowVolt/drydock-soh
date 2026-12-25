// SPDX-License-Identifier: MIT
// F3 (plan E1 Task 7): which actions it lists in each mode, with their keys from the user's keymap and whether they can
// run now, and how a typed search ranks them (renderer/actions/search.ts).
import { describe, expect, it } from 'vitest';
import type { Availability } from '../src/renderer/actions/registry';
import { registryFor } from './helpers/registry-for';
import { rankSearch, searchEntries, type SearchEntry } from '../src/renderer/actions/search';
import { chordText, effectiveKeymap, KEYMAP, type ActionId } from '../src/shared/keys';
import { HULL_TOOL_LIST } from '../src/shared/hull-tool-list';
import { TEXT } from '../src/shared/text';

const entry = (id: string, label: string, keys: string, available: Availability = true): SearchEntry => ({ id: id as ActionId, label, keys, available });

const ids = (es: readonly SearchEntry[]): string[] => es.map((e) => e.id);
const find = (es: readonly SearchEntry[], id: string): SearchEntry | undefined => es.find((e) => e.id === id);

describe('F3: search every action', () => {
  it('words match the starts of label words; the key text matches too', () => {
    const e = [entry('object.duplicateLinked', 'Duplicate Linked', 'Alt+D'), entry('object.duplicate', 'Duplicate', 'Shift+D'), entry('view.frameAll', 'Frame All', 'Home')];
    expect(rankSearch('dup li', e).map((x) => x.id)).toEqual(['object.duplicateLinked']);
    expect(rankSearch('dup', e).map((x) => x.id)).toEqual(['object.duplicate', 'object.duplicateLinked']);
    // By its other word too, after those whose name has it.
    const f5 = { id: 'view.preview', label: 'Preview', keys: 'F5', available: true, also: 'Play' } as const;
    expect(rankSearch('play', [f5, { id: 'door.play', label: 'Play Door', keys: '', available: true }]).map((x) => x.id)).toEqual(['door.play', 'view.preview']);
    expect(rankSearch('home', e).map((x) => x.id)).toEqual(['view.frameAll']);
    // Case doesn't matter; a word inside a label word doesn't match; a chord typed whole does
    expect(ids(rankSearch('FRAME', e))).toEqual(['view.frameAll']);
    expect(ids(rankSearch('licate', e))).toEqual([]);
    expect(ids(rankSearch('shift+d', e))).toEqual(['object.duplicate']);
    // The key text's joining words and its "in the tool menu" are no keys, and "no key" is none either
    const tools = [entry('tool.measure', 'Measure', `M${TEXT.keys.context.toolMenu}`), entry('object.delete', 'Delete', `X${TEXT.keys.or}Delete`), entry('edit.undo', 'Undo', TEXT.keys.none)];
    expect(ids(rankSearch('menu', tools))).toEqual([]);
    expect(ids(rankSearch('or', tools))).toEqual([]);
    expect(ids(rankSearch('key', tools))).toEqual([]);
    expect(ids(rankSearch('m', tools))).toEqual(['tool.measure']);
    expect(ids(rankSearch('del', tools))).toEqual(['object.delete']);
  });

  it('label starts come first, then word starts, then key matches; ties by the shorter label, then the order given', () => {
    const e = [entry('select.all', 'Select All', 'A'), entry('add.menu', 'Add Menu', 'Shift+A'), entry('view.frameAll', 'Frame All', 'Home'), entry('select.none', 'Select None', 'Alt+A')];
    expect(ids(rankSearch('a', e))).toEqual(['add.menu', 'view.frameAll', 'select.all', 'select.none']);
    // An empty query lists them all in the order given
    expect(ids(rankSearch('', e))).toEqual(ids(e));
    expect(ids(rankSearch('   ', e))).toEqual(ids(e));
  });

  it('unavailable entries come after the available ones', () => {
    // Delete with nothing selected after Duplicate, though both start with "d" and Delete is shorter
    const e = [entry('object.delete', 'Delete', 'X or Delete', TEXT.menu.needsParts), entry('object.duplicate', 'Duplicate', 'Shift+D')];
    expect(ids(rankSearch('d', e))).toEqual(['object.duplicate', 'object.delete']);
    // The unavailable Add menu after Frame All for "a", though its label starts with it
    const f = [entry('add.menu', 'Add Menu', 'Shift+A', TEXT.menu.needsParts), entry('view.frameAll', 'Frame All', 'Home')];
    expect(ids(rankSearch('a', f))).toEqual(['view.frameAll', 'add.menu']);
    // And with no query, still after the rest
    expect(ids(rankSearch('', e))).toEqual(['object.duplicate', 'object.delete']);
  });

  it("searchEntries leaves out mouse gestures, modal keys and itself; edit mode lists edit mode's actions", () => {
    const object = searchEntries(registryFor({ mode: 'object', parts: 1, picked: 0, linked: false }), KEYMAP, 'object');
    expect(ids(object)).toContain('object.delete');
    for (const gone of ['mesh.merge', 'nav.orbit', 'transform.axisX', 'search.menu', 'select.click', 'select.drag', 'transform.confirm']) expect(ids(object), gone).not.toContain(gone);
    expect(find(object, 'object.delete')!.keys).toBe(`X${TEXT.keys.or}${TEXT.keys.named.delete}`);
    // Both rows of Front View in object mode, the window's first; edit mode's 1 picks points, so only the numpad
    expect(find(object, 'view.front')!.keys).toBe(`${TEXT.keys.numpad('1')}${TEXT.keys.or}1`);
    // A menu-only action has no keys; the zoom rows show the wheel
    expect(find(object, 'object.unlink')!.keys).toBe('');
    expect(find(object, 'nav.zoomIn')!.keys).toBe(TEXT.keys.mouse.wheelUp);
    // A hull tool is listed once, by its own name, in both modes
    expect(find(object, 'hull.inset')).toMatchObject({ label: TEXT.hullTools.inset, keys: '' });

    const edit = searchEntries(registryFor({ mode: 'edit', parts: 1, picked: 1, linked: false }), KEYMAP, 'edit');
    expect(find(edit, 'mesh.merge')).toMatchObject({ label: TEXT.actions['mesh.merge'], keys: 'M', available: true });
    expect(ids(edit)).toContain('hull.inset');
    expect(ids(edit)).not.toContain('object.delete');
    expect(find(edit, 'view.front')!.keys).toBe(TEXT.keys.numpad('1'));
    expect(find(edit, 'select.points')!.keys).toBe('1');
    // The edit-mode key of a hull tool shows on the tool's own entry: one Inset, with I
    expect(find(edit, 'hull.inset')!.keys).toBe('I');
    expect(edit.filter((e) => e.label === TEXT.hullTools.inset)).toHaveLength(1);
    expect(ids(edit)).not.toContain('tool.inset');

    // The tools, in both modes: their key works in the tool menu
    for (const es of [object, edit]) expect(find(es, 'tool.measure')!.keys).toBe(`M${TEXT.keys.context.toolMenu}`);
    // Each action once, in keymap order (the hull tools after)
    for (const es of [object, edit]) expect(new Set(ids(es)).size).toBe(es.length);
    expect(ids(object).indexOf('file.new')).toBeLessThan(ids(object).indexOf('view.frameAll'));
    expect(ids(object).indexOf('view.frameAll')).toBeLessThan(ids(object).indexOf('hull.subdivideParts'));
  });

  it("searchEntries says whether each can run now, and why not", () => {
    const none = searchEntries(registryFor({ mode: 'object', parts: 0, picked: 0, linked: false }), KEYMAP, 'object');
    expect(find(none, 'object.delete')!.available).toBe(TEXT.menu.needsParts);
    expect(find(none, 'view.frameAll')!.available).toBe(true);
  });

  it("the keys come from the user's keymap: a rebinding, a key taken off, a tool's letter", () => {
    const r = registryFor({ mode: 'object', parts: 1, picked: 0, linked: false });
    const km = effectiveKeymap([
      { action: 'object.duplicate', context: 'object', chords: [{ code: 'KeyK', shift: true }] },
      { action: 'view.frameAll', context: 'window', chords: [] },
      { action: 'tool.measure', context: 'toolMenu', chords: [{ code: 'KeyQ' }] },
    ]);
    const es = searchEntries(r, km, 'object');
    expect(find(es, 'object.duplicate')!.keys).toBe(chordText({ code: 'KeyK', shift: true }));
    expect(find(es, 'view.frameAll')!.keys).toBe(TEXT.keys.none);
    expect(find(es, 'tool.measure')!.keys).toBe(`Q${TEXT.keys.context.toolMenu}`);
    expect(ids(rankSearch(chordText({ code: 'KeyK', shift: true }).toLowerCase(), es))).toEqual(['object.duplicate']);
  });

  it('every entry has a label from TEXT', () => {
    for (const mode of ['object', 'edit'] as const) {
      const es = searchEntries(registryFor({ mode, parts: 1, picked: 1, linked: false }), KEYMAP, mode);
      expect(es.length).toBeGreaterThan(30);
      for (const e of es) {
        const op = e.id.startsWith('hull.') ? e.id.slice('hull.'.length) : null;
        const label = op ? TEXT.hullTools[op as keyof typeof TEXT.hullTools] : (TEXT.actions as Record<string, string>)[e.id];
        expect(label, e.id).toBeDefined();
        expect(e.label, e.id).toBe(label);
      }
    }
    for (const t of HULL_TOOL_LIST) expect(TEXT.hullTools[t.op], t.op).toBeDefined();
  });
});
