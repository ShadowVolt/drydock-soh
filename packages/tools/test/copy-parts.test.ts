// SPDX-License-Identifier: MIT
// copy_parts: Claude's paste, the core's pasteParts on a clip of the design's own parts (api.clipOf), its box center put
// at a point, as one undo step answered in one line. Copies of linked copies are not linked.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';

/** Part 1: a Hull box; part 2: a room void tied to part 1 (part 3, its linked copy 10 ft along x, comes in beforeEach). */
function start(): api.Design {
  let d = api.applyEdit(api.newDesign('spacecraft', 'C'), api.addPartOfType('Hull', { faces: api.box([-2, -2, 0], [2, 2, 4]) })).design;
  d = api.applyEdit(d, api.addPart(api.newPart(d, 'RoomVoid', { faces: api.box([-1, -1, 0], [1, 1, 3]) }, { assoc_part: 1 }))).design;
  return d;
}

let base: string;
let s: Session;
beforeEach(async () => {
  base = mkdtempSync(join(tmpdir(), 'drydock-copy-parts-'));
  const doc = api.DesignDocument.load(api.saveDesign(start()));
  s = new Session(rootedFiles(base));
  s.attach(doc, null, { companionUnreadable: false });
  s.setBaseline(doc.design, api.allChecks(doc.design).problems);
  // Part 3 becomes the linked copy of part 1; the void stays part 2.
  await call('duplicate_linked', { id: 1, matrix: api.translation([10, 0, 0]) });
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

const call = (name: string, args: unknown) => {
  const t = tools.find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return t.handler(s, args);
};
async function refusal(p: Promise<unknown>): Promise<string> {
  try {
    await p;
  } catch (e) {
    return (e as Error).message;
  }
  throw new Error('expected a refusal, got none');
}

describe('copy_parts_to_point', () => {
  it('copy_parts_to_point makes the design api.pasteParts makes, in one line, and the copies are not linked', async () => {
    const doc = s.requireDoc('test');
    const before = doc.design;
    const links = doc.companion.links;
    expect(Object.keys(links).length).toBe(1);
    const r = await call('copy_parts_to_point', { ids: [1, 3], to: [0, 20, 2] });
    // The clip's box runs x -2 to 12, y -2 to 2, z 0 to 4: its center (5, 0, 2) goes to (0, 20, 2).
    const clip = api.clipOf(before, [1, 3]);
    expect(api.clipCenter(clip)).toEqual([5, 0, 2]);
    const want = api.applyEdit(before, api.pasteParts(clip, api.translation([-5, 20, 0]))).design;
    expect(api.saveDesign(doc.design)).toEqual(api.saveDesign(want));
    expect(r.text.split('\n')[0]).toBe('Copied 2 parts to (0, 20, 2): parts 4 and 5.');
    expect(r.changed).toEqual([4, 5]);
    // One undo step, and the companion's links as they were: the copies are parts of their own.
    expect(doc.undoLabel).toBe('Paste 2 parts');
    expect(doc.companion.links).toBe(links);
    doc.undo();
    expect(doc.design).toBe(before);
    doc.redo();
    // A tie to a part not copied is cleared, and the line says so.
    const tied = await call('copy_parts_to_point', { ids: [2], to: [0, -20, 0] });
    expect(api.readSettings(api.getPart(doc.design, 6)!).assoc_part).toBe(0);
    expect(tied.text.split('\n')[0]).toBe('Copied 1 part to (0, -20, 0): part 6; ties to parts not copied were cleared.');
  });

  it('refuses an id the design lacks, changing nothing', async () => {
    const doc = s.requireDoc('test');
    const before = doc.design;
    expect(await refusal(call('copy_parts_to_point', { ids: [1, 99], to: [0, 0, 0] }))).toMatch(/^copy_parts_to_point: .*99/);
    expect(await refusal(call('copy_parts_to_point', { ids: [1], to: [0, 0] }))).toMatch(/^copy_parts_to_point: to/);
    expect(doc.design).toBe(before);
  });
});
