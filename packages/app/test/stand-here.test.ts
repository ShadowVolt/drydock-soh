// SPDX-License-Identifier: MIT
// Stand here (renderer/view/stand-here.ts): the camera at eye height over a floor point, looking level the way the
// view faced, in perspective; and the floor it lands on.
import { describe, expect, it } from 'vitest';
import { eyeOf } from '../src/renderer/view/camera-math';
import { floorAt, standPose } from '../src/renderer/view/stand-here';

const lookOf = (o: ReturnType<typeof standPose>): number[] => {
  const e = eyeOf(o);
  const l = Math.hypot(...o.target.map((t, i) => t - e[i]!));
  return o.target.map((t, i) => (t - e[i]!) / l);
};

describe('Stand here', () => {
  it('standPose puts the eye eyeFt above the floor point, looking level the way the view faced', () => {
    const o = standPose([4, -2, 10], [1, 1, -2], 5.45);
    const e = eyeOf(o);
    [4, -2, 15.45].forEach((x, i) => expect(e[i]).toBeCloseTo(x, 9));
    const look = lookOf(o);
    [Math.SQRT1_2, Math.SQRT1_2, 0].forEach((x, i) => expect(look[i]).toBeCloseTo(x, 9));
    // The orbit target 3 ft ahead, in perspective.
    expect(o.distance).toBeCloseTo(3, 9);
    expect(o.pitch).toBe(0);
    expect(o.ortho).toBe(false);
  });

  it('a facing straight down looks along +y', () => {
    const o = standPose([0, 0, 0], [0, 0, -1], 6);
    const look = lookOf(o);
    [0, 1, 0].forEach((x, i) => expect(look[i]).toBeCloseTo(x, 9));
    [0, 0, 6].forEach((x, i) => expect(eyeOf(o)[i]).toBeCloseTo(x, 9));
  });

  it('floorAt takes a surface facing up, refuses a wall, and says when nothing is there', () => {
    expect(floorAt({ point: [1, 2, 3], normal: [0, 0.3, 0.95] })).toEqual({ floor: [1, 2, 3] });
    expect(floorAt({ point: [1, 2, 3], normal: [0, 0.9, 0.4] })).toEqual({ floor: null, why: 'notFloor' });
    expect(floorAt(null)).toEqual({ floor: null, why: 'nothing' });
  });
});
