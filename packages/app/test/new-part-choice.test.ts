// SPDX-License-Identifier: MIT
// Shift+A's "as Mesh (detail)" tick (Systems S2 Task 3): it belongs to the tab and changes no file; the first shape added
// with it writes the choice into the design's companion in the same undo step; reopening the design shows the tick; the
// Add panel's Type row and the import panel start from it. Real document workers in this thread; every design is built here.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { ADD_WORKSPACE, asMeshNow, onNewPartChoice, partTypeNow, toggleAsMesh, unwrittenType, wasWritten } from '../src/renderer/model/new-part-choice';
import { shapeRun } from '../src/renderer/model/add-panel';
import { addDefaults } from '../src/renderer/model/add-shapes';
import { importDefaults } from '../src/renderer/model/import-options';
import { commitImport, ImportRun, type ImportHost } from '../src/renderer/model/import-panel';
import type { DocumentHost } from '../src/renderer/worker-host';
import { loopDoc, settle } from './helpers/loop-host';

const blank = (): Uint8Array => api.saveDesign(api.newDesign('spacecraft', 'Tick'));
const open = async (b = blank(), companionText: string | null = null): Promise<DocumentHost> => (await loopDoc().open(b, companionText)).host as DocumentHost;
const calls = { closed: () => undefined, took: () => undefined };
const typeOfLast = (h: DocumentHost): string => api.partTypeName(h.design.parts.at(-1)!.type);

/** Adds a box the way the Model tab does: the panel's type, the unwritten tick, then the tab forgets the tick. */
async function addBox(h: DocumentHost): Promise<void> {
  const run = shapeRun(h, 'box', [0, 0, 0], calls, addDefaults('box', partTypeNow(h)), unwrittenType(h));
  expect(await run.start()).toBe(true);
  wasWritten(h);
}

describe("Shift+A's as Mesh tick", () => {
  it('starts at Hull in the Model workspace, at Mesh in the Interior workspace, and ticking changes no file', async () => {
    const h = await open();
    expect(partTypeNow(h)).toBe('Hull');
    expect(partTypeNow(h, 'interior')).toBe('Mesh');
    const before = api.saveDesign(h.design);
    const text = h.companionText;
    const label = h.undoLabel;
    const heard: number[] = [];
    const off = onNewPartChoice(() => heard.push(1));
    expect(toggleAsMesh(h)).toBe('Mesh');
    expect(asMeshNow(h)).toBe(true);
    expect(heard).toHaveLength(1);
    await settle();
    expect(api.saveDesign(h.design)).toEqual(before);
    expect(h.companionText).toBe(text);
    expect(h.undoLabel).toBe(label);
    expect(unwrittenType(h)).toBe('Mesh');
    // Ticking back to what the design holds leaves nothing to write.
    expect(toggleAsMesh(h)).toBe('Hull');
    expect(unwrittenType(h)).toBeNull();
    off();
  });

  it('adding a box then writes the choice in the same step, and one undo takes both back', async () => {
    const h = await open();
    const before = api.saveDesign(h.design);
    toggleAsMesh(h);
    await addBox(h);
    expect(typeOfLast(h)).toBe('Mesh');
    expect(api.newPartTypeOf(h.companion)).toBe('Mesh');
    expect(unwrittenType(h)).toBeNull();
    expect(asMeshNow(h)).toBe(true);
    expect(h.undoLabel).not.toBeNull();
    await h.undo();
    expect(h.undoLabel).toBeNull();
    expect(api.saveDesign(h.design)).toEqual(before);
    expect(api.newPartTypeOf(h.companion)).toBeNull();
    // Redo brings both back.
    await h.redo();
    expect(typeOfLast(h)).toBe('Mesh');
    expect(api.newPartTypeOf(h.companion)).toBe('Mesh');
  });

  it('with no tick a box writes nothing to the companion', async () => {
    const h = await open();
    await addBox(h);
    expect(typeOfLast(h)).toBe('Hull');
    expect(api.newPartTypeOf(h.companion)).toBeNull();
    expect(h.companionText === null || !h.companionText.includes('newPartType')).toBe(true);
  });

  it('reopening the design shows the tick', async () => {
    const h = await open();
    toggleAsMesh(h);
    await addBox(h);
    const again = await open(api.saveDesign(h.design), h.companionText);
    expect(api.newPartTypeOf(again.companion)).toBe('Mesh');
    expect(asMeshNow(again)).toBe(true);
    expect(partTypeNow(again)).toBe('Mesh');
    // Untick it there: Hull is then the choice to write with the next shape, in that tab only.
    expect(toggleAsMesh(again)).toBe('Hull');
    expect(unwrittenType(again)).toBe('Hull');
    await addBox(again);
    expect(typeOfLast(again)).toBe('Hull');
    expect(api.newPartTypeOf(again.companion)).toBe('Hull');
  });

  it('two tabs keep their own choice', async () => {
    const a = await open();
    const b = await open();
    toggleAsMesh(a);
    expect(asMeshNow(a)).toBe(true);
    expect(asMeshNow(b)).toBe(false);
    await addBox(b);
    expect(typeOfLast(b)).toBe('Hull');
    expect(unwrittenType(a)).toBe('Mesh');
    toggleAsMesh(a);
  });

  it("the Add panel's Type row and the import panel start from the tick", async () => {
    const h = await open();
    toggleAsMesh(h);
    expect(addDefaults('box', partTypeNow(h)).type).toBe('Mesh');
    expect(importDefaults('obj', partTypeNow(h)).target).toBe('mesh');
    const importer = new ImportRun(h as unknown as ImportHost, { name: 'A.obj', format: 'obj', bytes: new Uint8Array([1]) }, { shown: () => undefined, answered: () => undefined, footer: () => undefined }, partTypeNow(h));
    expect(importer.choice.target).toBe('mesh');
    importer.close();
    toggleAsMesh(h);
    expect(importDefaults('obj', partTypeNow(h)).target).toBe('hull');
  });

  it('the Interior workspace starts at Mesh, and unticking there is a choice to write', async () => {
    const h = await open();
    expect(partTypeNow(h, 'interior')).toBe('Mesh');
    expect(toggleAsMesh(h, 'interior')).toBe('Hull');
    expect(unwrittenType(h)).toBe('Hull');
    expect(ADD_WORKSPACE).toBe('model');
    wasWritten(h);
  });

  it('a refused import writes no tick and keeps it unwritten for the next shape', async () => {
    const h = await open();
    const before = api.saveDesign(h.design);
    toggleAsMesh(h);
    const said: string[] = [];
    const refused = await commitImport(h, 'Import nothing', [api.deletePart(404)], (t) => void said.push(t));
    expect(refused).not.toBeNull();
    expect(said.length).toBeGreaterThan(0);
    // Nothing was written, and the tab still holds the tick to write with the next shape.
    expect(api.saveDesign(h.design)).toEqual(before);
    expect(api.newPartTypeOf(h.companion)).toBeNull();
    expect(unwrittenType(h)).toBe('Mesh');
    await addBox(h);
    expect(api.newPartTypeOf(h.companion)).toBe('Mesh');
  });

  it('an import with the tick writes it in the import\'s own step, and reopening shows it', async () => {
    const h = await open();
    const before = api.saveDesign(h.design);
    toggleAsMesh(h);
    const obj = new TextEncoder().encode(['v 0 0 0', 'v 4 0 0', 'v 0 4 0', 'v 0 0 4', 'f 1 3 2', 'f 1 2 4', 'f 1 4 3', 'f 2 3 4'].join('\n'));
    const run = new ImportRun(h, { name: 'Tet.obj', format: 'obj', bytes: obj }, { shown: () => undefined, answered: () => undefined, footer: () => undefined }, partTypeNow(h));
    const said: string[] = [];
    expect(await commitImport(h, run.label(), run.edits(), (t) => void said.push(t))).toBeNull();
    run.close();
    expect(said).toEqual([]);
    expect(h.design.parts).toHaveLength(1);
    expect(unwrittenType(h)).toBeNull();
    expect(api.newPartTypeOf(h.companion)).toBe('Mesh');
    const again = await open(api.saveDesign(h.design), h.companionText);
    expect(partTypeNow(again)).toBe('Mesh');
    // One undo takes the import and the tick back.
    await h.undo();
    expect(h.undoLabel).toBeNull();
    expect(api.saveDesign(h.design)).toEqual(before);
    expect(api.newPartTypeOf(h.companion)).toBeNull();
  });
});
