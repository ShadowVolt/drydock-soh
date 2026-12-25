// SPDX-License-Identifier: MIT
// Proportional editing as the page draws it (renderer/model/proportional.ts): the shares by DETAIL.md's formulas, a turn by its
// angle, and the reach's steps.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { Partly, reachBy, shareAt } from '../src/renderer/model/proportional';

describe('proportional editing', () => {
  it('the shares fade by the formulas: all at the points picked, nothing from the reach on', () => {
    // A quarter of the way out: t is 0.75.
    const at = (s: api.FalloffShape): number => shareAt(s, 1, 4);
    expect(at('smooth')).toBeCloseTo(0.84375, 12);
    expect(at('sphere')).toBeCloseTo(Math.sqrt(0.9375), 12);
    expect(at('root')).toBeCloseTo(Math.sqrt(0.75), 12);
    expect(at('sharp')).toBeCloseTo(0.5625, 12);
    expect(at('linear')).toBeCloseTo(0.75, 12);
    expect(at('constant')).toBe(1);
    for (const s of ['smooth', 'constant'] as const) expect([shareAt(s, 0, 4), shareAt(s, 4, 4), shareAt(s, Infinity, 4), shareAt(s, 0, 0), shareAt(s, 1, 0)]).toEqual([1, 0, 0, 1, 0]);
  });

  it('half of a quarter turn is an eighth, at the same distance from the axis; half of a move or a resize is halfway there', () => {
    // A quarter turn about z through (1, 0), and 2 ft up.
    const about = (m: api.Mat4): api.Mat4 => api.multiply(api.translation([1, 0, 2]), api.multiply(m, api.translation([-1, 0, 0])));
    const turn = new Partly(about(api.rotation([0, 0, 1], 90)));
    const [x, y, z] = turn.place([3, 0, 0], 0.5);
    expect(x).toBeCloseTo(1 + Math.SQRT2, 12);
    expect(y).toBeCloseTo(Math.SQRT2, 12);
    expect(z).toBeCloseTo(1, 12);
    // Half a turn has an axis too.
    const half = new Partly(api.rotation([0, 0, 1], 180)).place([2, 0, 0], 0.5);
    expect([half[0], Math.abs(half[1]), half[2]].map((v) => Math.round(v * 1e9) / 1e9 + 0)).toEqual([0, 2, 0]);
    expect(new Partly(api.translation([4, 0, 0])).place([1, 1, 1], 0.25)).toEqual([2, 1, 1]);
    expect(new Partly(api.scaling([3, 1, 1])).place([2, 1, 1], 0.5)).toEqual([4, 1, 1]);
    expect(new Partly(api.translation([4, 0, 0])).place([1, 1, 1], 0)).toEqual([1, 1, 1]);
  });

  it('a notch is a tenth more, and back again', () => {
    expect(reachBy(10, 1)).toBeCloseTo(11, 12);
    expect(reachBy(reachBy(10, 3), -3)).toBeCloseTo(10, 12);
    expect(reachBy(0.001, -5)).toBe(0.001);
  });
});
