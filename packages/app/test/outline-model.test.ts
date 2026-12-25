// SPDX-License-Identifier: MIT
// Outlines in numbers (renderer/drawing/outline-model.ts). The core has the first five cases with the same numbers
// (rust/src/companion/outline.rs): both make the same points of the same outline.
import { describe, expect, it } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import { loopOf, mostRadius, pointsOf, roundCorner, whyNot, type Outline } from '../src/renderer/drawing/outline-model';

/** Corners c1, c2, ... at [u, v], with a radius where there is a third number. */
const drawn = (half: boolean, ...at: readonly (readonly [number, number, number?])[]): Outline => ({ corners: at.map(([u, v, radius = 0], i) => ({ id: `c${i + 1}`, at: [u, v], radius })), closed: true, half });
const near = (p: readonly api.Vec2[], q: readonly api.Vec2[]): void => expect(p).toEqual(q.map((x) => x.map((v) => expect.closeTo(v, 9))));
const places = (l: readonly { readonly at: api.Vec2 }[]): readonly api.Vec2[] => l.map((p) => p.at);
const square = drawn(false, [0, 0], [2, 0], [2, 2], [0, 2]);

describe('the points of an outline', () => {
  it('a round corner is five points and touches both sides', () => {
    const [s, c, h] = [Math.sin(Math.PI / 8), Math.cos(Math.PI / 8), Math.SQRT1_2];
    near(places(pointsOf(drawn(false, [0, 0], [4, 0, 1], [4, 4], [0, 4]))), [[0, 0], [3, 0], [3 + s, 1 - c], [3 + h, 1 - h], [3 + c, 1 - s], [4, 1], [4, 4], [0, 4]]);
  });

  it('a radius is never larger than its sides allow', () => {
    // Two corners that both want more than the side between them share it by what they want: 6 and 2 of 3 ft are 2.25 and 0.75.
    const all = places(pointsOf(drawn(false, [0, 0], [4, 0, 6], [4, 3, 2], [0, 3])));
    near([all[1]!, all[5]!, all[6]!, all[10]!], [[1.75, 0], [4, 2.25], [4, 2.25], [3.25, 3]]);
  });

  it('a half closes over the middle', () => {
    near(places(loopOf(drawn(true, [2, 0], [2, 3]))), [[2, 0], [2, 3], [-2, 3], [-2, 0]]);
    near(places(loopOf(drawn(true, [0, 0], [2, 1], [0, 3]))), [[0, 0], [2, 1], [0, 3], [-2, 1]]);
    // Rounded on the middle, a half has three of the five points and the whole all five.
    const keel = drawn(true, [0, 0, 0.5], [2, 1], [0, 3]);
    expect([pointsOf(keel).length, loopOf(keel).length]).toEqual([5, 8]);
    expect(pointsOf(keel)[0]!.at[0]).toBeCloseTo(0, 9);
    expect(pointsOf(keel)[0]!.at[1]).toBeGreaterThan(0);
  });

  it('a corner kept round has its five points in one place', () => {
    const all = pointsOf(drawn(true, [2, 0], [2, 3]), (id) => id === 'c2');
    expect(all.map((p) => p.corner)).toEqual(['c1', 'c2', 'c2', 'c2', 'c2', 'c2']);
    expect(all.slice(1).every((p) => p.at[0] === 2 && p.at[1] === 3)).toBe(true);
  });

  it('crossing and short ones are told', () => {
    expect(whyNot(square)).toBeNull();
    expect(whyNot(drawn(false, [0, 0], [2, 2], [2, 0], [0, 2]))).toBe('crosses');
    expect(whyNot(drawn(false, [0, 0], [2, 0], [2, 0.001], [0, 2]))).toBe('short');
    expect(whyNot(drawn(true, [2, 0], [1, 2], [3, 1], [0, 1]))).toBe('crosses');
    // A side that goes back over the one before it.
    expect(whyNot(drawn(false, [0, 0], [3, 0], [1, 0], [1, 2]))).toBe('crosses');
  });
});

describe('changing an outline', () => {
  it('a radius is set no larger than there is room for beside the others', () => {
    expect(mostRadius(square, 'c1')).toBeCloseTo(2, 9);
    const one = roundCorner(square, 'c1', 1.5);
    expect(one.corners[0]!.radius).toBe(1.5);
    expect(mostRadius(one, 'c2')).toBeCloseTo(0.5, 9);
    expect(roundCorner(one, 'c2', 9).corners[1]!.radius).toBeCloseTo(0.5, 9);
    expect(roundCorner(one, 'c2', -1).corners[1]!.radius).toBe(0);
    // Beside its own image a corner has half of the side they share.
    expect(mostRadius(drawn(true, [2, 0], [2, 9]), 'c1')).toBeCloseTo(2, 9);
    // One that doesn't turn has no radius.
    expect(mostRadius(drawn(false, [0, 0], [1, 0], [2, 0], [0, 2]), 'c2')).toBe(0);
  });
});
