// SPDX-License-Identifier: MIT
// A corner by its sides' lengths and angles (renderer/interior/side-angles.ts), in feet on a flat plan.
import { describe, expect, it } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import { figuresOf, fitCorner, sidesOf, type Side } from '../src/renderer/interior/side-angles';

const RAD = Math.PI / 180;
const near = (a: api.Vec2 | undefined, b: api.Vec2): void => b.forEach((x, i) => expect(a?.[i]).toBeCloseTo(x, 6));
/** A side out of the origin whose neighbor goes back along -x: straight on is +x. */
const on: Side = { at: [0, 0], next: Math.PI };

describe("a corner's sides", () => {
  it('snap to the nearest step within reach, and to none past it or with Snap off', () => {
    const at = fitCorner([10, 0.3], [on], { near: 0.5, snap: true })!;
    near(at.at, [10, 0]);
    expect(at.held).toEqual([0]);
    const thirty = fitCorner([20 * Math.cos(31 * RAD), 20 * Math.sin(31 * RAD)], [on], { near: 0.5, snap: true })!;
    expect(figuresOf(on, thirty.at).deg).toBeCloseTo(150, 6);
    expect(fitCorner([10, 0.3], [on], { near: 0.5, snap: false })).toEqual({ at: [10, 0.3], held: [], level: false });
    // However long it is, a few degrees off counts as in line, and halfway between two steps is free.
    const at100 = (deg: number): api.Vec2 => [100 * Math.cos(deg * RAD), 100 * Math.sin(deg * RAD)];
    expect(fitCorner(at100(5), [on], { near: 0.5, snap: true })!.at[1]).toBeCloseTo(0, 6);
    expect(fitCorner(at100(13), [on], { near: 0.5, snap: true })!.held).toEqual([0]);
    expect(fitCorner(at100(9), [on], { near: 0.5, snap: true })!.held).toEqual([]);
  });
  it('count from the side next to it as well as from the axes, on a plan that stands askew', () => {
    const askew: Side = { at: [0, 0], next: 190 * RAD };
    near(fitCorner([10 * Math.cos(100.5 * RAD), 10 * Math.sin(100.5 * RAD)], [askew], { near: 0.3, snap: true })!.at, [10 * Math.cos(100.5 * RAD) - 10 * Math.sin(0.5 * RAD) * -Math.sin(100 * RAD), 10 * Math.sin(100.5 * RAD) - 10 * Math.sin(0.5 * RAD) * Math.cos(100 * RAD)]);
  });
  it('hold both at once where their lines cross, and the first corner is met square', () => {
    const both = fitCorner([10.2, 9.9], [{ at: [10, 0], next: null }, { at: [0, 10], next: null }], { near: 0.5, snap: true })!;
    near(both.at, [10, 10]);
    expect(both.held).toEqual([0, 1]);
    const level = fitCorner([0.2, 10.1], [{ at: [10, 10], next: -90 * RAD }], { near: 0.5, snap: true, level: [0, 0] })!;
    near(level.at, [0, 10]);
    expect(level.level).toBe(true);
  });
  it('typed, a length and an angle hold on the side where the pointer is; two that share no place give none', () => {
    const typed = [{ side: 0, of: 'length', value: 5 }, { side: 0, of: 'angle', value: 120 }] as const;
    near(fitCorner([3, -1], [on], { near: 0.5, snap: true, typed })!.at, [5 * Math.cos(-60 * RAD), 5 * Math.sin(-60 * RAD)]);
    const two: Side[] = [on, { at: [20, 0], next: null }];
    near(fitCorner([10, 4], two, { near: 0.1, snap: false, typed: [{ side: 0, of: 'length', value: 12 }, { side: 1, of: 'length', value: 12 }] })!.at, [10, Math.sqrt(44)]);
    expect(fitCorner([10, 4], two, { near: 0.1, snap: false, typed: [{ side: 0, of: 'length', value: 5 }, { side: 1, of: 'length', value: 5 }] })).toBeNull();
  });
  it('are the two straight ones that meet there, each with its neighbor; a bent one is left out', () => {
    const square: api.Corner[] = [{ at: [0, 0] }, { at: [10, 0] }, { at: [10, 10] }, { at: [0, 10] }];
    expect(sidesOf(square, true, 0)).toEqual([{ at: [0, 10], next: [10, 10] }, { at: [10, 0], next: [10, 10] }]);
    expect(sidesOf(square, false, 0)).toEqual([{ at: [10, 0], next: [10, 10] }]);
    expect(sidesOf(square.map((c, i) => (i === 0 ? { ...c, bulge: 0.4 } : c)), true, 0)).toEqual([{ at: [0, 10], next: [10, 10] }]);
  });
});
