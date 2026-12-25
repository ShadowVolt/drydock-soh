// SPDX-License-Identifier: MIT
// A hallway's cross-sections as the form pane has them, and back (renderer/interior/hall/hall-shape.ts, shared/run-length.ts).
import { describe, expect, it } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import { endsKept, formOfRun, runOfForm, startOf } from '../src/renderer/interior/hall/hall-shape';
import { movedCorner, sizeOf, withSection } from '../src/renderer/model/form/form-shape';
import { runLength, sectionAt } from '../src/shared/run-length';

const box: api.Run = { start: [0, 0, 0], legs: [{ id: 'l1', to: [30, 0, 0] }, { id: 'l2', to: [30, 40, 0] }], closed: false, width: 8, height: 10 };
const long = runLength(box);

describe("a hallway's cross-sections in the pane", () => {
  it('are a box at each end of one that was never drawn, and nothing is stored for a box', () => {
    const f = formOfRun(box, long);
    expect(f.sections.map((s) => s.at)).toEqual([0, 70]);
    expect([sizeOf(f, 0).width, sizeOf(f, 1).height]).toEqual([8, 10]);
    expect(runOfForm(box, f, long)).toEqual(box);
  });
  it('come back as they were drawn, in shares of the width, the height and the way', () => {
    const middle = withSection(formOfRun(box, long), 35)!.shape;
    const f = movedCorner(middle, 1, middle.corners[1]!, [-2, -4], 'one');
    const run = runOfForm(box, f, long);
    expect([run.width, run.height, run.shape!.sections.map((s) => s.at)]).toEqual([8, 10, [0, 0.5, 1]]);
    expect(formOfRun(run, long).sections[1]!.places[1]!.map((x) => Math.round(x * 1000) / 1000)).toEqual([2, 35, 6]);
    // Wider by its field: the shape goes along.
    expect(formOfRun({ ...run, width: 16 }, long).sections[1]!.places[1]![0]).toBeCloseTo(4, 6);
    expect(sectionAt(run, 0.5).map((p) => p.map((x) => Math.round(x * 1000) / 1000))).toEqual([[-4, 0], [-2, 6], [2, 6], [4, 0]]);
  });
  it('stay at the ends of the way', () => {
    const f = formOfRun(box, long);
    const off = { ...f, sections: f.sections.map((s) => ({ ...s, at: s.at + 5 })) };
    expect(endsKept(off, long, false, true).sections.map((s) => s.at)).toEqual([0, 70]);
  });
  it('of a ring are one at the seam', () => {
    const ring: api.Run = { ...box, start: [10, 0, 0], legs: [{ id: 'l1', to: [-10, 0, 0], bulge: 1 }, { id: 'l2', to: [10, 0, 0], bulge: 1 }], closed: true };
    const at = runLength(ring);
    const run = runOfForm(ring, endsKept(startOf('ellipse', ring, at), at, true, true), at);
    expect(run.shape!.sections.map((s) => s.at)).toEqual([0]);
    expect(formOfRun(run, at).sections).toHaveLength(2);
  });
});
