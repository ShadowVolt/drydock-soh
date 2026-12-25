// SPDX-License-Identifier: MIT
// People between two of their ticks, and the light on them. The right answers are by hand, the light's from the game (dacreature.cpp:2236-2267).
import { expect, it } from 'vitest';
import { PREVIEW_BONES, type PreviewPeople } from '@drydock-soh/core-rs';
import { LIGHT_TEXEL, PEOPLE_ROW, PLACE_TEXEL } from '../src/renderer/preview/figure-material';
import { GradualLight, layRow } from '../src/renderer/preview/people';

/** One person at x, turned by `turn` about their own up, with the first number of their first bone. */
function one(now: number, x: number, turn: number, bone: number, jumped = 0): PreviewPeople {
  const [c, s] = [Math.cos(turn), Math.sin(turn)];
  const bones = new Float32Array(PREVIEW_BONES * 12);
  bones[0] = bone;
  const ship = Float64Array.of(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1);
  return { now, ship, outside: Uint32Array.of(0), at: Float64Array.of(c, -s, 0, x, s, c, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1), bones, rooms: Int32Array.of(-1), wears: Uint32Array.of(0), jumped: Uint32Array.of(jumped) };
}
const row = (a: PreviewPeople, b: PreviewPeople, share: number): Float32Array => {
  const out = new Float32Array(PEOPLE_ROW * 4 * 2);
  layRow(out, 1, { a, b, share }, 0, [0.1, 0.2, 0.3, 1]);
  return out.subarray(PEOPLE_ROW * 4);
};

it('half way between two ticks one stands half way, turned by half and as wide as ever', () => {
  const r = row(one(0, 2, 0, 1), one(33, 4, Math.PI / 2, 3), 0.5);
  const at = r.subarray(PLACE_TEXEL * 4);
  expect(r[0]).toBe(2);
  expect(at[3]).toBe(3);
  expect(at[0]).toBeCloseTo(Math.SQRT1_2, 6);
  expect(at[4]).toBeCloseTo(Math.SQRT1_2, 6);
  expect([...r.subarray(LIGHT_TEXEL * 4)]).toEqual([0.1, 0.2, 0.3, 1].map(Math.fround));
});

it('one who is put elsewhere stands where they were until they are there', () => {
  const r = row(one(0, 2, 0, 1), one(33, 40, 1, 3, 1), 0.9);
  expect([r[0], r[PLACE_TEXEL * 4 + 3]]).toEqual([1, 2]);
});

it('light goes to that of a new room at one speed, full in half a second, and at once after a second unseen', () => {
  // Outside with no sun and no light; a room with light and the sun.
  const lights = Float64Array.of(0, 0, 0, 1, 1, 0.25, 0, 0);
  const l = new GradualLight();
  l.toward(lights, -1, 0);
  expect(l.now).toEqual([0, 0, 0, 0]);
  l.toward(lights, 1, 250);
  expect(l.now).toEqual([0.5, 0.25, 0, 0.5]);
  l.toward(lights, 1, 500);
  expect(l.now).toEqual([1, 0.25, 0, 1]);
  l.toward(lights, -1, 1_501);
  expect(l.now).toEqual([0, 0, 0, 0]);
});
