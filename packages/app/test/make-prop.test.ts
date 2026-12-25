// SPDX-License-Identifier: MIT
// Object › Prop in the prop library (prop library plan, Task 9): Make Prop and Update Prop are one step each, core's
// companion edit, and each name change in the panel amends that step (props/make-prop.ts over add-panel.ts AddRun);
// Dissolve Prop is one step. Whether each can run is one function (props/prop-actions.ts), read by the action's own
// `available`, F3 and the right-click menu; main's menu grays the entries by ModelMenuState.props (model-menus.ts).
// The runs go through a page over the two workers (helpers/loop-host.ts), so core's own edits, notes and undo answer.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { AddPanel, shapeRows, shapeRun } from '../src/renderer/model/add-panel';
import { searchEntries } from '../src/renderer/actions/search';
import { keptMembers, makePropRows, makePropRun, nextPropName, propRunCalls, propTarget, updatePropRun } from '../src/renderer/props/make-prop';
import { dissolveSelected, registerPropActions } from '../src/renderer/props/prop-actions';
import { partWords } from '../src/renderer/view/part-names';
import { KEYMAP } from '../src/shared/keys';
import { menuEntries, type ModelMenuState } from '../src/shared/model-menus';
import { propMenuState } from '../src/shared/prop-menu';
import { TEXT } from '../src/shared/text';
import { loopDoc, settle } from './helpers/loop-host';

/**
 * A prop library built in code (this file's own copy of the plan's fixture): a table of three Mesh parts (top and two
 * legs) and a Hull underside, a terminal (one Mesh part), a loose Mesh box, and a helm station. `prop` makes the table
 * prop-1 of top, legs and underside when asked.
 */
function library(withTable = false) {
  let d = api.newDesign('spacecraft', 'Props');
  d = api.applyEdits(d, [
    api.addPartOfType('Mesh', { faces: api.box([0, 0, 2.5], [4, 2, 3]) }),
    api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.3, 0.3, 2.5]) }),
    api.addPartOfType('Mesh', { faces: api.box([3.7, 0, 0], [4, 0.3, 2.5]) }),
    api.addPartOfType('Hull', { faces: api.box([0, 0, 2.3], [4, 2, 2.5]) }),
    api.addPartOfType('Mesh', { faces: api.box([10, 0, 0], [11, 1, 3]) }),
    api.addPartOfType('Mesh', { faces: api.box([20, 0, 0], [21, 1, 1]) }),
    api.addPartOfType('StationHelm', { at: [30, 2, 0], facing: [0, 1, 0] }),
  ]).design;
  const ids = d.parts.map((p) => p.id);
  const [top, legA, legB, under, terminal, loose, station] = ids.slice(-7) as [number, number, number, number, number, number, number];
  let companion: api.Companion = { ...api.EMPTY_COMPANION, library: { id: 'lib-test', next: 1, props: {} } } as api.Companion;
  if (withTable) {
    const doc = new api.DesignDocument(d as never, { companion } as never);
    doc.apply(api.commandOfCompanionEdit(api.makeProp('Table', [top, legA, legB, under])));
    companion = doc.companion;
  }
  return { d, companion, top, legA, legB, under, terminal, loose, station };
}

/** The library open in a page over the two workers. */
async function opened(withTable = false) {
  const lib = library(withTable);
  const doc = loopDoc();
  const { host } = await doc.open(api.saveDesign(lib.d), api.writeCompanion(lib.companion));
  await settle();
  return { ...lib, doc, host };
}

/** A run's calls, with what it was told kept. */
function calls() {
  const told = { closed: 0, took: [] as api.ChangeEvent[] };
  return { told, calls: { closed: () => told.closed++, took: (c: api.ChangeEvent) => told.took.push(c) } };
}

const libOf = (c: api.Companion): api.PropLibrary => api.libraryOf(c)!;

/** A registry with the Prop actions over `get()`'s design, companion and selection. */
function registry(get: () => { d: api.Design; c: api.Companion; ids: number[] }) {
  const r = new ActionRegistry({ status: () => undefined, busy: () => false });
  registerPropActions(r, { design: () => get().d, companion: () => get().c, ids: () => get().ids, make: () => undefined, update: () => undefined, dissolve: () => undefined, makeLocal: () => undefined, revert: () => undefined });
  return r;
}

/** Main's menu state for the selection, as the page sends it (context-menu.ts state). */
const stateOf = (c: api.Companion, ids: number[]): ModelMenuState => ({ mode: 'object', parts: ids.length, picked: 0, linked: false, props: propMenuState(library().d, c, ids, { project: true, relocatable: false }) });

/** The library's Prop entries of main's Object menu for state `s` (Make, Update, Dissolve): action to enabled and why. */
function propEntries(s: ModelMenuState): Map<string, { enabled: boolean; why?: string }> {
  const out = new Map<string, { enabled: boolean; why?: string }>();
  const LIBRARY_ENTRIES: readonly string[] = ['prop.make', 'prop.update', 'prop.dissolve'];
  for (const e of menuEntries(s, KEYMAP)!.entries) if (e.kind === 'action' && LIBRARY_ENTRIES.includes(e.action)) out.set(e.action, { enabled: e.enabled, ...(e.why ? { why: e.why } : {}) });
  return out;
}

/** F3's answer for `id` in object mode: true or its reason. */
const f3 = (r: ActionRegistry, id: string) => searchEntries(r, KEYMAP, 'object').find((e) => e.id === id)?.available;

describe('Make Prop from Selection', () => {
  it('Make Prop on three free parts makes prop-1 "Prop 1"; renaming in the panel amends the step; one undo takes it away', async () => {
    const { host, top, legA, legB } = await opened();
    const { told, calls: c } = calls();
    const run = makePropRun(host, [top, legA, legB], c);
    expect(run.values).toEqual({ name: TEXT.props.defaultName(1) });
    expect(makePropRows()).toEqual([{ key: 'name', label: TEXT.props.name, tip: TEXT.props.nameTip, kind: 'text' }]);
    expect(await run.start()).toBe(true);
    await settle();
    expect(host.undoLabel).toBe(TEXT.props.makeTitle);
    expect(libOf(host.companion).props['prop-1']).toMatchObject({ name: TEXT.props.defaultName(1), members: { m2: top, m3: legA, m4: legB } });
    await run.set('name', '  Table ');
    await settle();
    expect(run.open).toBe(true);
    expect(run.values).toEqual({ name: 'Table' });
    expect(libOf(host.companion).props['prop-1']!.name).toBe('Table');
    expect(Object.keys(libOf(host.companion).props)).toEqual(['prop-1']);
    expect(host.undoLabel).toBe(TEXT.props.makeTitle);
    // A name core refuses is said under the row, and the prop keeps the name it was built with.
    await run.set('name', '');
    await settle();
    expect(run.refusal?.key).toBe('name');
    expect(run.refusal?.say('m')).toMatch(/needs a name/);
    expect(libOf(host.companion).props['prop-1']!.name).toBe('Table');
    expect(told.took.length).toBeGreaterThanOrEqual(2);
    // One undo takes the prop away whole, and closes the panel.
    await host.undo();
    await settle();
    expect(run.open).toBe(false);
    expect(told.closed).toBe(1);
    expect(libOf(host.companion).props).toEqual({});
    expect(host.undoLabel).toBeNull();
  });

  it('the panel starts at the first "Prop N" no prop has', () => {
    const lib = library(true);
    expect(nextPropName(lib.companion)).toBe(TEXT.props.defaultName(1));
    const doc = new api.DesignDocument(lib.d as never, { companion: lib.companion } as never);
    doc.apply(api.commandOfCompanionEdit(api.makeProp(TEXT.props.defaultName(1).toLowerCase(), [lib.terminal])));
    expect(nextPropName(doc.companion)).toBe(TEXT.props.defaultName(2));
  });

  it("Make Prop with a part of prop-1 selected is refused with the reason pointing at Update Prop", async () => {
    const { d, companion, host, top, loose } = await opened(true);
    const ids = [loose, top];
    const r = registry(() => ({ d, c: companion, ids }));
    const why = TEXT.props.inProp(partWords(d, companion, top)!, 'Table');
    expect(why).toContain(TEXT.actions['prop.update']);
    expect(r.available('prop.make', 'object')).toBe(why);
    expect(f3(r, 'prop.make')).toBe(why);
    // Core refuses it too, should the run get that far: no step.
    const { calls: c } = calls();
    await expect(makePropRun(host, ids, c).start()).rejects.toThrow(/already belongs to the prop "Table"/);
    expect(host.undoLabel).toBeNull();
  });
});

describe('Update Prop from Selection', () => {
  it("Update Prop on prop-1's parts less one leg plus a new part redefines prop-1 (key kept); its note names the parts joining and leaving", async () => {
    const { host, top, legA, legB, under, loose } = await opened(true);
    const before = libOf(host.companion).props['prop-1']!;
    const ids = [top, legA, under, loose];
    expect(propTarget(host.companion, ids)).toBe('prop-1');
    const { told, calls: c } = calls();
    const run = updatePropRun(host, 'prop-1', ids, [], c);
    expect(run.values).toEqual({ name: 'Table' });
    expect(await run.start()).toBe(true);
    await settle();
    expect(host.undoLabel).toBe(TEXT.props.updateTitle);
    const after = libOf(host.companion).props['prop-1']!;
    expect(Object.keys(libOf(host.companion).props)).toEqual(['prop-1']);
    expect(Object.values(after.members).sort((a, b) => a - b)).toEqual([top, legA, under, loose].sort((a, b) => a - b));
    // Kept members keep their stable ids; the new part takes a new one.
    for (const [m, id] of Object.entries(before.members)) if (id !== legB) expect(after.members[m]).toBe(id);
    expect(after.frame).toEqual(before.frame);
    const notes = told.took[0]!.notes ?? [];
    expect(notes.find((n) => /joined the prop "Table"/.test(n))).toMatch(new RegExp(`\\b${loose}\\b`));
    expect(notes.find((n) => /left the prop "Table"/.test(n))).toMatch(new RegExp(`\\b${legB}\\b`));
    // Renaming amends the same step.
    await run.set('name', 'Desk');
    await settle();
    expect(libOf(host.companion).props['prop-1']!.name).toBe('Desk');
    expect(host.undoLabel).toBe(TEXT.props.updateTitle);
    await host.undo();
    await settle();
    expect(libOf(host.companion).props['prop-1']).toEqual(before);
  });

  it("Update Prop on prop-1's own parts opens with its name and no step; a new name makes one \"Update Prop\" step, later names amend it, one undo restores the name", async () => {
    const { host, top, legA, legB, under } = await opened(true);
    const before = libOf(host.companion).props['prop-1']!;
    const { told, calls: c } = calls();
    const run = updatePropRun(host, 'prop-1', [top, legA, legB, under], [], c);
    expect(run.values).toEqual({ name: 'Table' });
    expect(await run.start()).toBe(true);
    await settle();
    expect(run.open).toBe(true);
    expect(host.undoLabel).toBeNull();
    await run.set('name', 'Desk');
    await settle();
    expect(host.undoLabel).toBe(TEXT.props.updateTitle);
    expect(libOf(host.companion).props['prop-1']!.name).toBe('Desk');
    await run.set('name', 'Bench');
    await settle();
    expect(run.open).toBe(true);
    expect(libOf(host.companion).props['prop-1']!.name).toBe('Bench');
    expect(told.closed).toBe(0);
    await host.undo();
    await settle();
    expect(host.undoLabel).toBeNull();
    expect(libOf(host.companion).props['prop-1']).toEqual(before);
    // With a hidden member kept, the selection still holds the whole prop: the same lazy start.
    const hidden = updatePropRun(host, 'prop-1', [top, legA, legB], [under], calls().calls);
    expect(await hidden.start()).toBe(true);
    await settle();
    expect(host.undoLabel).toBeNull();
    hidden.close();
  });

  it("the status bar says Update Prop's joined and left notes once, not again for each rename", async () => {
    const { host, top, legA, under, loose } = await opened(true);
    const said: string[] = [];
    const run = updatePropRun(host, 'prop-1', [top, legA, under, loose], [], propRunCalls((t) => void said.push(t), () => undefined));
    await run.start();
    await settle();
    expect(said).toHaveLength(1);
    expect(said[0]).toMatch(/joined the prop "Table"/);
    expect(said[0]).toMatch(/left the prop "Table"/);
    await run.set('name', 'Desk');
    await settle();
    await run.set('name', 'Bench');
    await settle();
    expect(libOf(host.companion).props['prop-1']!.name).toBe('Bench');
    expect(said).toHaveLength(1);
  });

  it("Update Prop keeps prop-1's hidden underside though it isn't selected", async () => {
    const { host, top, legA, legB, under } = await opened(true);
    // The underside is hidden: the selection leaves it out, and the run keeps it as a member.
    const off = new Set([under]);
    const ids = [top, legA, legB].filter((id) => !off.has(id));
    const keep = keptMembers(host.companion, 'prop-1', off);
    expect(keep).toEqual([under]);
    const { told, calls: c } = calls();
    await updatePropRun(host, 'prop-1', ids, keep, c).start();
    await settle();
    const members = Object.values(libOf(host.companion).props['prop-1']!.members);
    expect(members).toContain(under);
    expect((told.took[0]?.notes ?? []).some((n) => n.includes('left'))).toBe(false);
  });

  it('parts of two props: prop.update says why, and the menu and F3 agree', () => {
    const lib = library(true);
    const doc = new api.DesignDocument(lib.d as never, { companion: lib.companion } as never);
    doc.apply(api.commandOfCompanionEdit(api.makeProp('Terminal', [lib.terminal])));
    const c = doc.companion;
    const ids = [lib.top, lib.terminal];
    expect(propTarget(c, ids)).toBe('two');
    const r = registry(() => ({ d: lib.d, c, ids }));
    expect(r.available('prop.update', 'object')).toBe(TEXT.props.twoProps);
    expect(f3(r, 'prop.update')).toBe(TEXT.props.twoProps);
    expect(r.available('prop.dissolve', 'object')).toBe(TEXT.props.twoProps);
    // Main's menu grays it too, as the action refuses; the right-click menu takes the reason from the action.
    expect(propEntries(stateOf(c, ids)).get('prop.update')).toEqual({ enabled: false });
    // No part of a prop: Update and Dissolve say so; Make can run.
    const free = [lib.loose];
    const r2 = registry(() => ({ d: lib.d, c, ids: free }));
    expect(r2.available('prop.update', 'object')).toBe(TEXT.props.noProp);
    expect(r2.available('prop.dissolve', 'object')).toBe(TEXT.props.noProp);
    expect(r2.available('prop.make', 'object')).toBe(true);
    // One prop's parts: Update and Dissolve run; with a free part too, Update still runs and Dissolve says which part.
    const r3 = registry(() => ({ d: lib.d, c, ids: [lib.top, lib.legA] }));
    expect(r3.available('prop.update', 'object')).toBe(true);
    expect(r3.available('prop.dissolve', 'object')).toBe(true);
    const r4 = registry(() => ({ d: lib.d, c, ids: [lib.top, lib.loose] }));
    expect(r4.available('prop.update', 'object')).toBe(true);
    expect(r4.available('prop.dissolve', 'object')).toBe(TEXT.props.notAllInProp(partWords(lib.d, c, lib.loose)!, 'Table'));
  });

  it("a part that can't be in a prop in the selection: the menu, F3 and available say core's words", () => {
    // Since S2 Task 2 a station may go in a prop, so the helm no longer stands in for a refused part: landing gear
    // (laid out against the whole ship) does.
    const lib = library(true);
    expect(api.propPartsProblem(lib.d, [lib.loose, lib.station])).toBeNull();
    const d = api.applyEdit(lib.d, api.addLandingGear(api.box([40, 0, 0], [41, 1, 2]))).design;
    const gear = d.parts[d.parts.length - 1]!.id;
    const words = api.propPartsProblem(d, [lib.loose, gear]);
    expect(words).toMatch(/can't be in a prop/);
    const r = registry(() => ({ d, c: lib.companion, ids: [lib.loose, gear] }));
    expect(r.available('prop.make', 'object')).toBe(words);
    expect(f3(r, 'prop.make')).toBe(words);
    const r2 = registry(() => ({ d, c: lib.companion, ids: [lib.top, gear] }));
    expect(r2.available('prop.update', 'object')).toBe(api.propPartsProblem(d, [lib.top, gear]));
  });

  it('outside a library design the Prop submenu entries are grayed with the same reason', () => {
    const lib = library();
    const plain = api.EMPTY_COMPANION;
    const ids = [lib.top];
    const r = registry(() => ({ d: lib.d, c: plain, ids }));
    const menu = propEntries(stateOf(plain, ids));
    expect([...menu.keys()]).toEqual(['prop.make', 'prop.update', 'prop.dissolve']);
    for (const a of ['prop.make', 'prop.update', 'prop.dissolve'] as const) {
      expect(menu.get(a), a).toEqual({ enabled: false, why: TEXT.props.notLibrary });
      expect(r.available(a, 'object'), a).toBe(TEXT.props.notLibrary);
      expect(f3(r, a), a).toBe(TEXT.props.notLibrary);
    }
    // In a library with nothing selected, all three need a part, in the menu and the actions alike.
    const empty = registry(() => ({ d: lib.d, c: lib.companion, ids: [] }));
    for (const [a, e] of propEntries(stateOf(lib.companion, []))) {
      expect(e).toEqual({ enabled: false, why: TEXT.menu.needsParts });
      expect(empty.available(a as 'prop.make', 'object')).toBe(TEXT.menu.needsParts);
    }
  });
});

describe('Dissolve Prop', () => {
  it('dissolves the selected prop as one step, its parts kept, and says so', async () => {
    const { host, top, legA } = await opened(true);
    const parts = host.design.parts.length;
    const said: string[] = [];
    await dissolveSelected(host, [top, legA], (t) => void said.push(t));
    await settle();
    expect(libOf(host.companion).props).toEqual({});
    expect(host.design.parts).toHaveLength(parts);
    expect(host.undoLabel).toBe('Dissolve Prop'); // core's own name of the step
    expect(said).toEqual([TEXT.props.dissolved('Table')]);
    await host.undo();
    await settle();
    expect(Object.keys(libOf(host.companion).props)).toEqual(['prop-1']);
  });
});

describe("Make Prop's panel", () => {
  /** A small stand-in for the page's DOM: enough elements for the panel to draw into, no layout. */
  class El {
    children: El[] = [];
    dataset: Record<string, string> = {};
    className = '';
    id = '';
    textContent = '';
    title = '';
    value = '';
    type = '';
    spellcheck = false;
    classList = { toggle: () => undefined, add: () => undefined };
    constructor(readonly tag: string) {}
    append(...c: El[]): void {
      this.children.push(...c);
    }
    replaceChildren(...c: El[]): void {
      this.children = [...c];
    }
    remove(): void {}
    setAttribute(): void {}
    addEventListener(): void {}
    contains(): boolean {
      return false;
    }
    focus(): void {
      (g.document as { activeElement: unknown }).activeElement = this;
    }
    select(): void {
      this.selected = true;
    }
    selected = false;
    querySelector(q: string): El | null {
      return this.all().find((e) => q === `${e.tag}[data-path="${e.dataset.path}"]`) ?? null;
    }
    all(): El[] {
      return this.children.flatMap((c) => [c, ...c.all()]);
    }
  }
  const g = globalThis as Record<string, unknown>;
  const saved: Record<string, unknown> = {};
  beforeEach(() => {
    for (const k of ['document', 'HTMLInputElement']) saved[k] = g[k];
    g.document = { createElement: (t: string) => new El(t), activeElement: null };
    g.HTMLInputElement = El;
  });
  afterEach(() => {
    for (const k of Object.keys(saved)) g[k] = saved[k];
  });

  it("Add › Box's panel, opened with no options, shows the run's own size in its rows", () => {
    const run = shapeRun({} as never, 'box', [0, 0, 0], { closed: () => undefined, took: () => undefined });
    const panel = new AddPanel({ units: () => 'm' }, run as never, TEXT.add.box, shapeRows('box'));
    const root = panel.element as unknown as El;
    expect(root.dataset.panel).toBe('add');
    const sizes = root.all().filter((e) => e.tag === 'input' && /^sizeFt\.\d$/.test(e.dataset.path ?? ''));
    expect(sizes).toHaveLength(3);
    for (const e of sizes) expect(Number(e.value), e.value).toBeGreaterThan(0);
    run.close();
  });

  it("the Name row shows the prop's name, under the panel's own data-panel name", async () => {
    const { host, top } = await opened();
    const run = makePropRun(host, [top], { closed: () => undefined, took: () => undefined });
    const panel = new AddPanel({ units: () => 'm' }, run, TEXT.props.makeTitle, makePropRows(), { panel: 'make-prop' });
    const root = panel.element as unknown as El;
    expect(root.dataset.panel).toBe('make-prop');
    const input = root.all().find((e) => e.tag === 'input' && e.dataset.path === 'name')!;
    expect(input.value).toBe(TEXT.props.defaultName(1));
    // Opened, it has the cursor in it with the name picked, so what is typed is the new name.
    g.CSS = { escape: (t: string) => t };
    panel.focus('name');
    expect([(g.document as { activeElement: unknown }).activeElement === input, input.selected]).toEqual([true, true]);
    panel.dispose();
  });
});
