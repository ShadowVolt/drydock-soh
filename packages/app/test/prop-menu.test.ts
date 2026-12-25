// SPDX-License-Identifier: MIT
// The prop menu state (shared/prop-menu.ts) and Object › Prop's Make Local and Revert Overrides (prop library plan,
// Task 12): one function says what the selection is to the Prop entries, read by main's menu (ModelMenuState.props),
// each action's own `available` and F3, so the three agree; Make Local and Revert Overrides are one undo step each over
// any number of placed props, run through a page over the two workers (helpers/loop-host.ts) so core's own edits,
// notes and undo answer.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { searchEntries } from '../src/renderer/actions/search';
import { makeLocalSelected, registerPropActions, revertSelected } from '../src/renderer/props/prop-actions';
import { KEYMAP } from '../src/shared/keys';
import { menuEntries, type ModelMenuState } from '../src/shared/model-menus';
import { NO_PROPS, propMenuState } from '../src/shared/prop-menu';
import { TEXT } from '../src/shared/text';
import { loopDoc, settle } from './helpers/loop-host';

/**
 * This file's own copy of the plan's fixture: a prop library holding a table (a Mesh top, two Mesh legs and a Hull
 * underside) and a terminal (one Mesh part with a lit face), and a target design with a Hull part of its own, the table
 * placed linked in it. `table` are the placed table's part ids, `plain` the design's own part.
 */
function fixture() {
  let lib = api.newDesign('spacecraft', 'Props');
  lib = api.applyEdits(lib, [
    api.addPartOfType('Mesh', { faces: api.box([0, 0, 2.5], [4, 2, 3]) }),
    api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.3, 0.3, 2.5]) }),
    api.addPartOfType('Mesh', { faces: api.box([3.7, 0, 0], [4, 0.3, 2.5]) }),
    api.addPartOfType('Hull', { faces: api.box([0, 0, 2.3], [4, 2, 2.5]) }),
    api.addPartOfType('Mesh', { faces: api.box([10, 0, 0], [11, 1, 3]) }),
  ]).design;
  lib = api.applyEdit(lib, api.setFaceAttributes(lib.parts.at(-1)!.id, [0], { selfIllumination: 1 })).design;
  const libDoc = new api.DesignDocument(lib as never, { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-test', next: 1, props: {} } } } as never);
  const [top, legA, legB, under, terminal] = lib.parts.map((p) => p.id) as [number, number, number, number, number];
  libDoc.apply(api.commandOfCompanionEdit(api.makeProp('Table', [top, legA, legB, under])) as never);
  libDoc.apply(api.commandOfCompanionEdit(api.makeProp('Terminal', [terminal])) as never);
  const input: api.LibraryInput = { design: libDoc.design as unknown as api.Design, companion: libDoc.companion as unknown as api.Companion, path: 'Props.SoH' };
  const doc = new api.DesignDocument(api.applyEdit(api.newDesign('spacecraft', 'Ship'), api.addPartOfType('Hull', { faces: api.box([30, 30, 0], [32, 32, 2]) })).design as never);
  const plain = (doc.design as unknown as api.Design).parts[0]!.id;
  doc.apply(api.commandOf(api.placeProps(input, [{ prop: 'prop-1', matrix: api.translation([0, 10, 0]), roomGroup: null }])) as never);
  const d = doc.design as unknown as api.Design;
  const c = doc.companion as unknown as api.Companion;
  const table = d.parts.map((p) => p.id).filter((id) => id !== plain);
  return { input, d, c, plain, table, libCompanion: input.companion };
}

/** The fixture's design open in a page over the two workers. */
async function opened() {
  const f = fixture();
  const doc = loopDoc();
  const { host } = await doc.open(api.saveDesign(f.d), api.writeCompanion(f.c));
  await settle();
  return { ...f, host };
}

const LIBS = { project: true, relocatable: false };

describe('propMenuState', () => {
  it('propMenuState: a placed leg → placed; painted → overridden; a plain part → neither; in a library → library', () => {
    const { d, c, plain, table, libCompanion, input } = fixture();
    const leg = table[1]!;
    expect(propMenuState(d, c, [leg], LIBS)).toEqual({ ...NO_PROPS, placed: true, project: true, anyPlaced: true });
    expect(propMenuState(d, c, [plain], LIBS)).toMatchObject({ placed: false, overridden: false, anyPlaced: true, mixed: false });
    // A plain part with a placed one: Duplicate Linked can't take them in one go.
    expect(propMenuState(d, c, [plain, leg], LIBS)).toMatchObject({ placed: true, mixed: true });
    // Mixed is read from the parts Duplicate Linked takes, when the caller gives them apart from the parts the menu reads.
    expect(propMenuState(d, c, [leg], LIBS, new Set(), [plain, leg])).toMatchObject({ placed: true, mixed: true });
    expect(propMenuState(d, c, [plain, leg], LIBS, new Set(), [leg])).toMatchObject({ placed: true, mixed: false });
    // Painted: that leg is overridden; the other leg isn't.
    const painted = api.applyEdit(d, api.setFaceAttributes(leg, [0], { selfIllumination: 1 })).design;
    expect(propMenuState(painted, c, [leg], LIBS)).toMatchObject({ placed: true, overridden: true });
    expect(propMenuState(painted, c, [table[2]!], LIBS)).toMatchObject({ placed: true, overridden: false });
    // A deleted leg: the whole table selected can revert it; one part of it alone can't.
    const doc = new api.DesignDocument(d as never, { companion: c } as never);
    doc.apply(api.commandOf(api.deletePart(leg)) as never);
    const rest = table.filter((id) => id !== leg);
    expect(propMenuState(doc.design as never, doc.companion as never, rest, LIBS)).toMatchObject({ placed: true, overridden: true });
    expect(propMenuState(doc.design as never, doc.companion as never, [rest[0]!], LIBS)).toMatchObject({ placed: true, overridden: false, revertWhole: true });
    expect(propMenuState(doc.design as never, doc.companion as never, rest, LIBS)).toMatchObject({ revertWhole: false });
    // Whole is measured over the pickable members: a hidden or locked one left out of the selection doesn't cut it.
    const hidden = new Set([rest[2]!]);
    expect(propMenuState(doc.design as never, doc.companion as never, rest.slice(0, 2), LIBS, hidden)).toMatchObject({ placed: true, overridden: true, revertWhole: false });
    // In the library: library, and Make Prop, Update Prop and Dissolve Prop as their actions answer (prop-actions.ts).
    expect(propMenuState(input.design, libCompanion, [1], LIBS)).toMatchObject({ library: true, placed: false, anyPlaced: false });
    expect(propMenuState(input.design, libCompanion, [], { project: false, relocatable: true })).toEqual({ ...NO_PROPS, library: true, relocatable: true });
    // A design with nothing placed and nothing selected: every field false but the window's.
    expect(propMenuState(api.newDesign('spacecraft', 'E'), api.EMPTY_COMPANION, [], LIBS)).toEqual({ ...NO_PROPS, project: true });
  });
});

describe('Make Local', () => {
  it('Make Local on one leg: the whole table is local, one step, the link marks gone', async () => {
    const { host, table } = await opened();
    const said: string[] = [];
    const selected: number[][] = [];
    await makeLocalSelected(host, [table[1]!], (t) => void said.push(t), (ids) => void selected.push([...ids]));
    await settle();
    expect(host.undoLabel).toBe('Make Local'); // core's own name of the step
    for (const id of table) expect(api.placedOf(host.companion, id), String(id)).toBeNull();
    expect(api.placedPropsOf(host.companion)).toEqual({ libraries: {}, placed: {} });
    expect(host.design.parts).toHaveLength(table.length + 1);
    // Core's note: the leg's whole prop went local, every part named.
    expect(said).toHaveLength(1);
    for (const s of ['"Table"', ...table.map(String)]) expect(said[0]).toContain(s);
    expect(selected).toEqual([[...table]]);
    // One undo links them again.
    await host.undo();
    await settle();
    expect(host.undoLabel).toBeNull();
    for (const id of table) expect(api.placedOf(host.companion, id)).not.toBeNull();
  });

  it('Make Local over two placed props is one step; a plain part in the selection is left as it is', async () => {
    const { host, table, plain, input } = await opened();
    const terminalKey = Object.entries(api.libraryOf(input.companion)!.props).find(([, p]) => p.name === 'Terminal')![0];
    await host.edit('Place Prop', [api.placeProps(input, [{ prop: terminalKey, matrix: api.translation([0, -10, 0]), roomGroup: null }])]);
    await settle();
    const terminal = host.design.parts.at(-1)!.id;
    expect(api.placedOf(host.companion, terminal)).not.toBeNull();
    const said: string[] = [];
    await makeLocalSelected(host, [...table, terminal, plain], (t) => void said.push(t), () => undefined);
    await settle();
    expect(host.undoLabel).toBe('Make Local'); // core's own name of the step
    expect(api.placedPropsOf(host.companion).placed).toEqual({});
    expect(said).toHaveLength(1);
    expect(said[0]).toContain('"Table"');
    expect(said[0]).toContain('"Terminal"');
    await host.undo();
    await settle();
    expect(host.undoLabel).toBe('Place Prop'); // core's own name of the step
  });
});

describe('Revert Overrides', () => {
  it('Revert Overrides on the whole table brings back a deleted leg; on one painted leg reverts that leg only', async () => {
    const { host, table } = await opened();
    const [top, legA, legB] = table as [number, number, number, number];
    await host.edit('Delete', [api.deletePart(legA)]);
    await settle();
    const rest = table.filter((id) => id !== legA);
    const selected: number[][] = [];
    await revertSelected(host, rest, () => undefined, (ids) => void selected.push([...ids]));
    await settle();
    expect(host.undoLabel).toBe(TEXT.actions['prop.revert']);
    expect(host.design.parts).toHaveLength(table.length + 1);
    const placed = Object.values(api.placedPropsOf(host.companion).placed)[0]!;
    expect(placed.parts).toHaveLength(4);
    expect(placed.removed).toEqual([]);
    expect(selected).toEqual([placed.parts.map((p) => p.id)]);
    // With a member hidden, the rest selected is the whole prop: a deleted part comes back.
    await host.edit('Delete', [api.deletePart(legB)]);
    await settle();
    const left = Object.values(api.placedPropsOf(host.companion).placed)[0]!.parts.map((p) => p.id);
    await revertSelected(host, left.filter((id) => id !== top), () => undefined, () => undefined, new Set([top]));
    await settle();
    expect(Object.values(api.placedPropsOf(host.companion).placed)[0]!.parts).toHaveLength(4);
    // Two painted parts; one of them selected: only it goes back.
    await host.edit('Paint', [api.setFaceAttributes(legB, [0], { selfIllumination: 1 }), api.setFaceAttributes(top, [0], { selfIllumination: 1 })]);
    await settle();
    expect([...api.propOverrides(host.design, host.companion).keys()].sort()).toEqual([top, legB].sort());
    selected.length = 0;
    await revertSelected(host, [legB], () => undefined, (ids) => void selected.push([...ids]));
    await settle();
    expect(host.undoLabel).toBe(TEXT.actions['prop.revert']);
    expect([...api.propOverrides(host.design, host.companion).keys()]).toEqual([top]);
    expect(selected).toEqual([[legB]]);
    // One undo paints it again.
    await host.undo();
    await settle();
    expect([...api.propOverrides(host.design, host.companion).keys()].sort()).toEqual([top, legB].sort());
  });
});

describe('the one enabled rule for Make Local and Revert Overrides', () => {
  it('menu, F3 and available agree with no selection, a plain part, a placed part with no override, off the Model tab and in edit mode', () => {
    const { d, c, plain, table } = fixture();
    const painted = api.applyEdit(d, api.setFaceAttributes(table[1]!, [0], { selfIllumination: 1 })).design;
    const cut = new api.DesignDocument(d as never, { companion: c } as never);
    cut.apply(api.commandOf(api.deletePart(table[1]!)) as never);
    const withoutLeg = cut.design as unknown as api.Design;
    const cutC = cut.companion as unknown as api.Companion;
    const comp = (): api.Companion => (now.d === withoutLeg ? cutC : c);
    let now = { d, ids: [] as number[] };
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    registerPropActions(r, {
      design: () => now.d, companion: comp, ids: () => now.ids,
      make: () => undefined, update: () => undefined, dissolve: () => undefined, makeLocal: () => undefined, revert: () => undefined,
    });
    const state = (): ModelMenuState => ({ mode: 'object', parts: now.ids.length, picked: 0, linked: false, props: propMenuState(now.d, comp(), now.ids, LIBS) });
    const menu = (a: string): true | string | null => {
      const e = menuEntries(state(), KEYMAP)?.entries.find((x) => x.kind === 'action' && x.action === a);
      return e === undefined ? null : e.enabled ? true : (e.why ?? '');
    };
    const f3 = (a: string, mode: 'object' | 'edit' = 'object') => searchEntries(r, KEYMAP, mode).find((e) => e.id === a)?.available;
    const cases: [string, typeof now, true | string, true | string][] = [
      ['no selection', { d, ids: [] }, TEXT.props.needsPlaced, TEXT.props.needsPlaced],
      ['a plain part', { d, ids: [plain] }, TEXT.props.needsPlaced, TEXT.props.needsPlaced],
      ['a placed part with no override', { d, ids: [table[2]!] }, true, TEXT.props.noOverrides],
      ['part of a placed prop with a deleted part', { d: withoutLeg, ids: [table[2]!] }, true, TEXT.props.selectWholeToRevert],
      ['a painted placed part', { d: painted, ids: [table[1]!] }, true, true],
    ];
    for (const [what, at, local, revert] of cases) {
      now = at;
      expect([menu('prop.makeLocal'), r.available('prop.makeLocal', 'object'), f3('prop.makeLocal')], what).toEqual([local, local, local]);
      expect([menu('prop.revert'), r.available('prop.revert', 'object'), f3('prop.revert')], what).toEqual([revert, revert, revert]);
    }
    // In edit mode: the Mesh menu has neither, F3 lists neither, and neither runs.
    now = { d: painted, ids: [table[1]!] };
    expect(menuEntries({ ...state(), mode: 'edit' }, KEYMAP)!.entries.some((e) => e.kind === 'action' && e.action.startsWith('prop.'))).toBe(false);
    for (const a of ['prop.makeLocal', 'prop.revert'] as const) {
      expect(r.available(a, 'edit'), a).toBeNull();
      expect(f3(a, 'edit'), a).toBeUndefined();
    }
  });
});
