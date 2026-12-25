// SPDX-License-Identifier: MIT
// Where the figure at a berth or a post is drawn: at the middle of the part, however the part stands.
import { expect, it } from 'vitest';
import { restingAt } from '../src/renderer/interior/berth-marks';

const lowest = (min: readonly number[], max: readonly number[], lies: boolean) => Math.min(...restingAt({ min, max } as never, lies, 0).flatMap((l) => l.points.map((p) => p[2] - l.r)));

it('lies on the floor on a flat berth, and on one that stands on edge half under the floor', () => {
  expect(lowest([-1.64, -3.28, 0], [1.64, 3.28, 0], true)).toBeCloseTo(0, 1);
  expect(lowest([-1.64, 0, -3.28], [1.64, 0, 3.28], true)).toBeCloseTo(0, 1);
});
it('stands on the floor at a post on edge too', () => {
  expect(lowest([-1.64, 0, -1.64], [1.64, 0, 1.64], false)).toBeCloseTo(-0.45, 1);
});
