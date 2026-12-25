// SPDX-License-Identifier: MIT
// The run of clicks through the faces stacked at one place (Surface C Task 15): the 3D view's rule (a click within 3 px
// of where the run began, over the same things, takes the next one), the wrap, the reset, and the double click.
import { describe, expect, it } from 'vitest';
import { FaceCycle, type Candidate } from '../src/renderer/surface/uv-cycle';

const c = (face: number): Candidate => ({ face, keys: [`${face}:0`] });
const three = [c(7), c(4), c(1)];

describe('FaceCycle', () => {
  it('takes the top one, then each one underneath, and wraps to the top', () => {
    const run = new FaceCycle();
    const faces = [0, 1, 2, 3].map(() => run.take(three, [10, 10], 's')!.candidate.face);
    expect(faces).toEqual([7, 4, 1, 7]);
  });

  it('says where the click is in its run and keeps it while the pointer stays within the click distance', () => {
    const run = new FaceCycle();
    run.take(three, [10, 10], 's');
    run.take(three, [11, 10], 's');
    expect(run.held([12, 11], 's')).toEqual({ face: 4, index: 1, count: 3 });
    expect(run.held([10, 20], 's')).toBeNull();
    expect(run.held([10, 10], 'other scope')).toBeNull();
  });

  it('starts at the top again for a click elsewhere, over other things, or in another scope', () => {
    const run = new FaceCycle();
    run.take(three, [10, 10], 's');
    expect(run.take(three, [40, 10], 's')!.index).toBe(0);
    run.take(three, [40, 10], 's');
    expect(run.take([c(7), c(4)], [40, 10], 's')!.index).toBe(0);
    run.take([c(7), c(4)], [40, 10], 's');
    expect(run.take([c(7), c(4)], [40, 10], 'faces shown changed')!.index).toBe(0);
    run.reset();
    expect(run.take([c(7), c(4)], [40, 10], 'faces shown changed')!.index).toBe(0);
  });

  it('with nothing there takes nothing and forgets the run', () => {
    const run = new FaceCycle();
    run.take(three, [10, 10], 's');
    expect(run.take([], [10, 10], 's')).toBeNull();
    expect(run.held([10, 10], 's')).toBeNull();
    expect(run.take(three, [10, 10], 's')!.index).toBe(0);
  });

  it("a double click is the face its first click took, not the next one down, and the run goes back to it", () => {
    const run = new FaceCycle();
    run.take(three, [10, 10], 's');
    run.take(three, [10, 10], 's');
    expect(run.doubled([10, 10], 's')).toBe(7);
    expect(run.held([10, 10], 's')!.index).toBe(0);
    // After a wrap, and with a single thing there.
    run.take(three, [10, 10], 's');
    run.take(three, [10, 10], 's');
    run.take(three, [10, 10], 's');
    expect(run.doubled([10, 10], 's')).toBe(1);
    const one = new FaceCycle();
    one.take([c(5)], [3, 3], 's');
    one.take([c(5)], [3, 3], 's');
    expect(one.doubled([3, 3], 's')).toBe(5);
    expect(new FaceCycle().doubled([3, 3], 's')).toBeNull();
  });

  it("numbers the things at a place without the first pick of Corners, which is all of them, and gives the run's start", () => {
    const run = new FaceCycle();
    const list: Candidate[] = [{ face: 7, keys: ['7:0', '4:0'], all: true }, c(7), c(4)];
    const seen = [0, 1, 2, 3].map(() => {
      run.take(list, [10, 10], 's');
      const at = run.place([10, 10], 's')!;
      return [at.all, at.i, at.n, at.candidate.keys.length];
    });
    expect(seen).toEqual([[true, 0, 2, 2], [false, 1, 2, 1], [false, 2, 2, 1], [true, 0, 2, 2]]);
    expect(run.origin('s')).toEqual({ at: [10, 10], faces: [7, 7, 4] });
    expect(run.origin('other')).toBeNull();
    expect(run.place([10, 30], 's')).toBeNull();
  });
});
