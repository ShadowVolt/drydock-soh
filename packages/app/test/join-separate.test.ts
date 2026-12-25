// SPDX-License-Identifier: MIT
// Object › Join (Ctrl+J), Object › Separate by Loose Parts and Mesh › Separate… (P): the page's own refusals before core
// is asked, the edits it sends, and what a run leaves in the selection, the pick and the status bar.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { joinPlan, runSeparatePick, separateChoices, separateEdit } from '../src/renderer/model/join-separate';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { ModelMenus } from '../src/renderer/view/context-menu';
import { Selection } from '../src/renderer/view/picking';
import { partWords } from '../src/renderer/view/part-names';
import { KEYMAP } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';

/** Parts 1 and 2 Hull boxes apart, part 3 a Mesh box, part 4 a Door. */
const design = (): api.Design =>
  api.applyEdits(api.newDesign('spacecraft', 'J'), [
    api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [2, 2, 2]) }),
    api.addPartOfType('Hull', { faces: api.box([5, 0, 0], [7, 2, 2]) }),
    api.addPartOfType('Mesh', { faces: api.box([0, 5, 0], [2, 7, 2]) }),
    api.addPartOfType('Door', { faces: api.box([10, 0, 0], [10.5, 4, 7]) }),
  ]).design;

const label = (d: api.Design, c: api.Companion, id: number): string => partWords(d, c, id)!;

describe('join and separate', () => {
  it('joinPlan joins into the active part and refuses each out-of-scope case with its reason', () => {
    const d = design();
    const c = api.EMPTY_COMPANION;
    expect(joinPlan(d, c, { ids: [1, 2], active: 2 })).toEqual({ edit: api.joinParts(2, [1, 2]) });
    expect(joinPlan(d, c, { ids: [1, 3, 2], active: 3 })).toEqual({ edit: api.joinParts(3, [1, 3, 2]) });
    expect(joinPlan(d, c, { ids: [1], active: 1 })).toEqual({ refused: TEXT.join.needsTwo });
    expect(joinPlan(d, c, { ids: [], active: null })).toEqual({ refused: TEXT.join.needsTwo });
    expect(joinPlan(d, c, { ids: [1, 2], active: null })).toEqual({ refused: TEXT.join.needsActive });
    // A door among them, active or not, is named.
    expect(joinPlan(d, c, { ids: [4, 1], active: 1 })).toEqual({ refused: TEXT.join.notHullOrMesh(label(d, c, 4)) });
    expect(joinPlan(d, c, { ids: [1, 4], active: 4 })).toEqual({ refused: TEXT.join.notHullOrMesh(label(d, c, 4)) });
    // A linked copy anywhere in the join (pre-flight F5): the target or another part, named.
    const linked: api.Companion = { ...c, links: { 'link-1': { parts: [{ id: 2, matrix: api.identity() }, { id: 9, matrix: api.identity() }] } } };
    expect(joinPlan(d, linked, { ids: [1, 2], active: 1 })).toEqual({ refused: TEXT.join.linked(label(d, linked, 2)) });
    expect(joinPlan(d, linked, { ids: [1, 2], active: 2 })).toEqual({ refused: TEXT.join.linked(label(d, linked, 2)) });
    // Live symmetry on any part of the join (F5), the target's or another's, named.
    const sym = (id: number): api.Companion => ({ ...c, symmetry: { [String(id)]: { axis: 'x', at: 0, keep: 'positive' } } }) as api.Companion;
    expect(joinPlan(d, sym(2), { ids: [1, 2], active: 2 })).toEqual({ refused: TEXT.join.symmetry(label(d, sym(2), 2)) });
    expect(joinPlan(d, sym(1), { ids: [1, 2], active: 2 })).toEqual({ refused: TEXT.join.symmetry(label(d, sym(1), 1)) });
    // A display name shows in the label.
    const named: api.Companion = { ...linked, names: { '2': 'Spine' } };
    expect((joinPlan(d, named, { ids: [1, 2], active: 1 }) as { refused: string }).refused).toContain('Spine');
  });

  it('separateEdit with nothing picked says so', () => {
    expect(separateEdit(3, 'selection', null)).toEqual({ refused: TEXT.edit.nothingPicked });
    const faces = { faces: [0] } as api.MeshElements;
    expect(separateEdit(3, 'selection', faces)).toEqual({ edit: api.separateParts(3, { elements: faces }) });
    expect(separateEdit(3, 'loose', null)).toEqual({ edit: api.separateParts(3, { loose: true }) });
    // P's menu: Selection grayed with nothing picked, By Loose Parts always on.
    expect(separateChoices(0)).toEqual([
      { id: 'selection', label: TEXT.separate.selection, enabled: false, why: TEXT.edit.nothingPicked },
      { id: 'loose', label: TEXT.separate.loose, enabled: true },
    ]);
    expect(separateChoices(2).every((c) => c.enabled)).toBe(true);
  });

  /** ModelMenus over design `d` and companion `c`, with parts `ids` selected (the last active); edits and status lines are kept. */
  const menus = (d: api.Design, c: api.Companion, ids: number[]) => {
    const edits: { label: string; edits: readonly api.Edit[] }[] = [];
    const said: [string, string][] = [];
    const selection = new Selection();
    selection.set(ids);
    const doc = new api.DesignDocument(d as never);
    const host = {
      get design() {
        return doc.design;
      },
      get companion() {
        return c;
      },
      edit: async (label: string, es: readonly api.Edit[]) => {
        edits.push({ label, edits: es });
        return doc.apply(api.commandOfEdits(es, label));
      },
    };
    const m = new ModelMenus({
      element: {} as HTMLElement,
      edit: { on: false, selection: null } as never,
      host: () => host as never,
      selection,
      status: (msg: string, kind?: string) => void said.push([msg, kind ?? '']),
      menuPx: () => [0, 0],
      send: () => undefined,
      keymap: () => KEYMAP,
    });
    const r = new ActionRegistry({ status: (msg) => void said.push([msg, 'problem']), busy: () => false });
    m.register(r);
    return { r, edits, said, selection, doc: () => doc };
  };

  it('Ctrl+J with a linked copy selected runs to a status line and no edit', async () => {
    const d = design();
    const c: api.Companion = { ...api.EMPTY_COMPANION, links: { 'link-1': { parts: [{ id: 1, matrix: api.identity() }, { id: 9, matrix: api.identity() }] } } };
    const t = menus(d, c, [1, 2]);
    expect(t.r.available('object.join', 'object')).toBe(TEXT.join.linked(label(d, c, 1)));
    await t.r.run('object.join', 'object');
    await Promise.resolve();
    expect(t.edits).toEqual([]);
    expect(t.said.map((s) => s[0])).toContain(TEXT.join.linked(label(d, c, 1)));
  });

  it('Ctrl+J joins into the active part as one step "Join", selects it and puts the hull-volume note in the status bar', async () => {
    const t = menus(design(), api.EMPTY_COMPANION, [1, 2]);
    expect(t.r.available('object.join', 'object')).toBe(true);
    await t.r.run('object.join', 'object');
    await new Promise((r) => setTimeout(r, 0));
    expect(t.edits).toEqual([{ label: TEXT.join.step, edits: [api.joinParts(2, [1, 2])] }]);
    expect(t.doc().undoLabel).toBe(TEXT.join.step);
    expect(api.getPart(t.doc().design, 1)).toBeNull();
    expect(t.selection.ids).toEqual([2]);
    expect(t.said.at(-1)![0]).toContain(api.HULL_VOLUME_NOTE);
  });

  it('Separate by Loose Parts splits each selected part in one step and says how many parts it made', async () => {
    const d = api.applyEdits(api.newDesign('spacecraft', 'S'), [
      api.addPartOfType('Hull', { faces: [...api.box([0, 0, 0], [2, 2, 2]), ...api.box([5, 0, 0], [7, 2, 2])] }),
    ]).design;
    const t = menus(d, api.EMPTY_COMPANION, [1]);
    await t.r.run('object.separateLoose', 'object');
    await new Promise((r) => setTimeout(r, 0));
    expect(t.edits).toEqual([{ label: TEXT.separate.step, edits: [api.separateParts(1, { loose: true })] }]);
    expect(t.doc().design.parts).toHaveLength(2);
    expect(t.selection.ids).toEqual([1, 2]);
    expect(t.said.at(-1)![0]).toBe(TEXT.separate.madeWith(1, api.HULL_VOLUME_NOTE));
    // Faces keep their bytes: the two parts' faces are the source's.
    const before = api.getPart(d, 1)!.faces;
    const after = [...api.getPart(t.doc().design, 1)!.faces, ...api.getPart(t.doc().design, 2)!.faces];
    expect(after).toHaveLength(before.length);
    expect(after).toEqual(expect.arrayContaining([...before]));
  });

  it("P › Selection moves the picked faces to a new part as one step, empties the pick and says so; nothing picked changes nothing", async () => {
    const d = api.applyEdits(api.newDesign('spacecraft', 'P'), [
      api.addPartOfType('Mesh', { faces: [...api.box([0, 0, 0], [2, 2, 2]), ...api.box([5, 0, 0], [7, 2, 2])] }),
    ]).design;
    const doc = new api.DesignDocument(d as never);
    const said: string[] = [];
    let emptied = 0;
    const deps = {
      host: () => ({ design: doc.design, companion: doc.companion, edit: async (label: string, es: readonly api.Edit[]) => doc.apply(api.commandOfEdits(es, label)) }) as never,
      status: (m: string) => void said.push(m),
    };
    await runSeparatePick(deps, 1, 'selection', null, () => emptied++);
    expect(said).toEqual([TEXT.edit.nothingPicked]);
    expect(doc.design.parts).toHaveLength(1);
    const first = api.getPart(d, 1)!.faces.length / 2;
    const picked = { faces: Array.from({ length: first }, (_, i) => i) } as api.MeshElements;
    await runSeparatePick(deps, 1, 'selection', picked, () => emptied++);
    expect(doc.undoLabel).toBe(TEXT.separate.step);
    expect(doc.design.parts).toHaveLength(2);
    expect(api.getPart(doc.design, 2)!.faces).toHaveLength(first);
    expect(emptied).toBe(1);
    // A Mesh part has no hull volume to note.
    expect(said.at(-1)).toBe(TEXT.separate.made(1));
  });
});
