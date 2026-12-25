// SPDX-License-Identifier: MIT
// set_live_symmetry: Claude's switch for a part's live symmetry, with the app's plane rule (api.livePlaneFor), a
// refusal when the halves differ, and make_symmetric as one undo step with the switch (Session.edit's companion).
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';

/** Part 1: a 4 ft Hull box on x = 0, symmetric about it; part 2: a room void, which can't take live symmetry. */
const evenBytes = api.saveDesign(api.applyEdits(api.newDesign('spacecraft', 'S'), [
  api.addPartOfType('Hull', { faces: api.box([-2, -2, -2], [2, 2, 2]) }),
  api.addRoom({ box: [[10, 0, 0], [14, 4, 4]] }),
]).design);

let base: string;
let doc: ReturnType<typeof api.DesignDocument.load>;
let s: Session;
beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-symmetry-'));
  doc = api.DesignDocument.load(evenBytes);
  s = new Session(rootedFiles(base));
  s.attach(doc, null, { companionUnreadable: false });
  s.setBaseline(doc.design, api.allChecks(doc.design).problems);
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

const run = (args: unknown) => {
  const t = tools.find((x) => x.name === 'set_live_symmetry');
  if (!t) throw new Error('no tool set_live_symmetry');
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

describe('set_live_symmetry', () => {
  it("make_symmetric's answer drops only the session's own line for the step, whatever comes before it", async () => {
    doc.apply(api.commandOf(api.moveElements(1, { points: [[-2, -2, -2]] }, api.translation([-1, 0, 0]))));
    // A lead line the session might put first (as it does for an edit under live symmetry) stays in the answer.
    const edit = s.edit.bind(s);
    s.edit = async (...a: Parameters<Session['edit']>) => {
      const r = await edit(...a);
      return { ...r, text: ['A lead line.', r.text].join('\n') };
    };
    const lines = (await run({ part: 1, on: true, make_symmetric: true })).text.split('\n');
    expect(lines[0]).toBe('Made part 1 symmetric from its -x half; live symmetry is on: x = 0 ft, -x kept.');
    expect(lines).toContain('A lead line.');
    expect(lines.some((l) => l.startsWith('Symmetrize: '))).toBe(false);
    expect(lines.some((l) => l.startsWith('Check: '))).toBe(true);
  });

  it('set_live_symmetry turns it on, refuses differing halves, and makes symmetric as one step', async () => {
    // On a symmetric part: the plane at 0 on x, +x kept (a tie), one undo step; the answer is one line.
    const on = await run({ part: 1, on: true });
    expect(doc.companion.symmetry['1']).toEqual({ axis: 'x', at: 0, keep: 'positive' });
    expect(on.text).toBe('Live symmetry is on for part 1: x = 0 ft, +x kept.');
    doc.undo();
    expect(doc.companion.symmetry['1']).toBeUndefined();
    expect(doc.canUndo).toBe(false);

    // One -x corner pulled 1 ft out: the halves differ, so it is refused and nothing changes.
    doc.apply(api.commandOf(api.moveElements(1, { points: [[-2, -2, -2]] }, api.translation([-1, 0, 0]))));
    const design = doc.design, companion = doc.companion, label = doc.undoLabel;
    const why = await refusal(run({ part: 1, on: true }));
    expect(why).toBe("set_live_symmetry: part 1's halves differ about x = 0 ft; give make_symmetric: true to rebuild it from the -x half first");
    expect(doc.design).toBe(design);
    expect(doc.companion).toBe(companion);
    expect(doc.undoLabel).toBe(label);

    // make_symmetric: true rebuilds it from the kept (-x) half and turns the switch on, as one undo step.
    const made = await run({ part: 1, on: true, make_symmetric: true });
    expect(made.text.split('\n')[0]).toBe('Made part 1 symmetric from its -x half; live symmetry is on: x = 0 ft, -x kept.');
    expect(api.isMirrored(api.facesOf(doc.design, 1), { axis: 'x', at: 0, keep: 'negative' })).toBe(true);
    expect(doc.companion.symmetry['1']).toEqual({ axis: 'x', at: 0, keep: 'negative' });
    // The step's name in the history is the one the app's own Symmetrize gives (TEXT.symmetry.makeSymmetricStep).
    expect(doc.undoLabel).toBe('Symmetrize');
    doc.undo();
    expect(doc.design).toBe(design);
    expect(doc.companion.symmetry['1']).toBeUndefined();
  });

  it('turns it off as one step, on any axis, and refuses parts other than Hull and Mesh', async () => {
    await run({ part: 1, on: true, axis: 'z' });
    expect(doc.companion.symmetry['1']).toEqual({ axis: 'z', at: 0, keep: 'positive' });
    const off = await run({ part: 1, on: false });
    expect(off.text).toBe('Live symmetry is off for part 1.');
    expect(doc.companion.symmetry['1']).toBeUndefined();
    doc.undo();
    expect(doc.companion.symmetry['1']).toEqual({ axis: 'z', at: 0, keep: 'positive' });
    doc.undo();
    // Off when it is already off: nothing changes, no step.
    expect((await run({ part: 1, on: false })).text).toBe('Part 1 has no live symmetry, so nothing changed.');
    expect(doc.canUndo).toBe(false);
    expect(await refusal(run({ part: 2, on: true }))).toMatch(/^set_live_symmetry: part 2 is a .*; live symmetry works on Hull and Mesh parts only$/);
    expect(await refusal(run({ part: 99, on: true }))).toBe('set_live_symmetry: the design has no part 99');
  });

  it('make_symmetric is refused, with nothing changed, while the companion file is unreadable', async () => {
    doc.apply(api.commandOf(api.moveElements(1, { points: [[-2, -2, -2]] }, api.translation([-1, 0, 0]))));
    s.attach(doc, null, { companionUnreadable: true });
    const design = doc.design;
    expect(await refusal(run({ part: 1, on: true, make_symmetric: true }))).toMatch(/couldn't be read when the design was opened/);
    expect(doc.design).toBe(design);
    expect(doc.companion.symmetry['1']).toBeUndefined();
  });
});
