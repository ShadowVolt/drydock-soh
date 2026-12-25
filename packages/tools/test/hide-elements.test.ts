// SPDX-License-Identifier: MIT
// hide_elements (plan E1 Task 11): Claude's edit-mode Hide and Show, the same companion edit as the user's H and Alt+H
// (core's hideFaces and showFaces), one undo step answered in one line.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';

const D = api.applyEdits(api.newDesign('spacecraft', 'Hiding'), [api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [4, 2, 2]) })]).design;
const HULL = D.parts[0]!.id;

let base: string;
let doc: api.DesignDocument;
let s: Session;
beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-hide-'));
  doc = api.DesignDocument.load(api.saveDesign(D));
  s = new Session(rootedFiles(base));
  s.attach(doc, null, { companionUnreadable: false });
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

const call = (input: unknown) => tools.find((t) => t.name === 'hide_elements')!.handler(s, input);
async function refusal(p: Promise<unknown>): Promise<string> {
  try {
    await p;
  } catch (e) {
    return (e as Error).message;
  }
  throw new Error('expected a refusal, got none');
}

describe('hide_elements', () => {
  it("hide_elements gives the same companion as the hand's hideFaces, and show_all clears it", async () => {
    const corner: api.Vec3 = [0, 0, 0];
    const r = await call({ part: HULL, elements: { points: [corner] } });
    expect(r.text).toBe('Hide: the hidden faces changed.');
    expect(doc.undoLabel).toBe('Hide');
    // The hand's way: the faces the points reach, each as its corners in the welded view, as the page sends them.
    const twin = api.DesignDocument.load(api.saveDesign(D));
    const p = api.getPart(twin.design, HULL)!;
    const t = api.meshTopology(p.faces);
    const faces = api.facesOfElements(p, { points: [corner] });
    twin.apply(api.commandOfCompanionEdit(api.hideFaces(HULL, faces.map((f) => t.faces[f]!.map((i) => [...t.points[i]!] as api.Vec3)))));
    expect(doc.companion).toEqual(twin.companion);
    // A box corner is on three sides, each a quad face.
    expect(api.hiddenFaceIndices(api.getPart(doc.design, HULL)!, doc.companion)).toHaveLength(3);
    const show = await call({ part: HULL, show_all: true });
    expect(show.text).toBe('Show: the hidden faces changed.');
    expect(doc.companion.hiddenFaces).toEqual({});
    doc.undo();
    expect(doc.companion).toEqual(twin.companion);
    // One of the two, never both or neither; a point the part lacks is refused, naming it.
    expect(await refusal(call({ part: HULL }))).toMatch(/^hide_elements: give elements to hide, or show_all/);
    expect(await refusal(call({ part: HULL, elements: { points: [corner] }, show_all: true }))).toMatch(/not both/);
    expect(await refusal(call({ part: HULL, elements: { points: [[9, 9, 9]] } }))).toMatch(/^hide_elements: .*no corner at/);
    expect(await refusal(call({ part: 999, elements: { points: [corner] } }))).toMatch(/no part 999/);
  });
});
