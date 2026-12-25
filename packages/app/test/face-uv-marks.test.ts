// SPDX-License-Identifier: MIT
// What the Finish panel says of the picked faces' Detail and Own texels, held against the design's lists.
import { describe, expect, it } from 'vitest';
import { marksIn, type Mark } from '../src/renderer/surface/face-uv-marks';

const face = (part: number, x: number, turned = false): Mark => {
  const at: (readonly number[])[] = [[x, 0, 0], [x + 1, 0, 0], [x + 1, 1, 0]];
  return { part, at: turned ? [at[2]!, at[0]!, at[1]!] : at };
};

describe("the picked faces' marks", () => {
  it('are Normal and shared with nothing marked, and nobody asks for their corners then', () => {
    expect(marksIn({}, () => { throw new Error('asked'); })).toEqual({ detail: 'normal', own: false });
  });

  it('are found whatever corner a face is listed from, and only on their own part', () => {
    const lists = { detail: [{ ...face(1, 0), weight: 'high' as const }], ownTexels: [face(1, 0)] };
    expect(marksIn(lists, () => [face(1, 0, true)])).toEqual({ detail: 'high', own: true });
    expect(marksIn(lists, () => [face(2, 0)])).toEqual({ detail: 'normal', own: false });
  });

  it('are mixed where the faces differ', () => {
    const lists = { detail: [{ ...face(1, 0), weight: 'low' as const }], ownTexels: [face(1, 5)] };
    expect(marksIn(lists, () => [face(1, 0), face(1, 5)])).toEqual({ detail: 'mixed', own: 'mixed' });
  });
});
