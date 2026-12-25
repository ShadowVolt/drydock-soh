// SPDX-License-Identifier: MIT
// A slide while it runs (renderer/model/slide-run.ts): which rail the pointer takes and how far, and where each point goes by the
// formula of DETAIL.md, "Slide", worked by hand here.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { SlideShown } from '@drydock-soh/core-rs';
import { slideOrder, SlideRun } from '../src/renderer/model/slide-run';
import { TransformSession } from '../src/renderer/view/transform';
import { TEXT } from '../src/shared/text';

/** Two points side by side: 0 with 10 ft ahead (to the right) and 10 behind, 1 with 6 ahead and 20 behind. 10 px a foot, z up. */
const points = [[0, 0, 0], [0, 0, 5]];
const px = (p: api.Vec3): [number, number] => [100 + 10 * p[0], 100 - 10 * p[2]];
const edges: SlideShown = {
  edges: true,
  points: Uint32Array.of(0, 1),
  starts: Uint32Array.of(0, 2, 4),
  to: Float64Array.of(10, 0, 0, -10, 0, 0, 6, 0, 5, -20, 0, 5),
  ends: Int32Array.of(2, 3, 4, 5),
  first: 0,
};
const elements: api.MeshElements = { edges: [{ a: [0, 0, 0], b: [0, 0, 5] }] };
const run = (rails: SlideShown = edges) => new SlideRun({ rails, elements, points, side: [1, 0, 0], px, startPx: [100, 100] });
const xs = (r: SlideRun): number[] => [...r.places.values()].map((p) => p[0]);

describe('a slide of edges', () => {
  it('the pointer goes ahead or back by the first point, each point by its share, and stops at the ends', () => {
    const r = run();
    r.pointer([150, 130], false);
    expect(r.factor).toBeCloseTo(0.5, 12);
    expect(xs(r)).toEqual([5, 3]);
    expect(r.merges).toBe(false);
    r.pointer([50, 100], false);
    expect(xs(r)).toEqual([-5, -10]);
    r.pointer([400, 100], false);
    expect(xs(r)).toEqual([10, 6]);
    expect(r.merges).toBe(true);
    r.key('clamp');
    expect(xs(r)).toEqual([30, 18]);
    // Ctrl in tenths; a typed number in place of the pointer.
    r.pointer([133, 100], true);
    expect(r.factor).toBeCloseTo(0.3, 12);
    r.typed('-.5');
    expect(xs(r)).toEqual([-5, -10]);
  });

  it('evenly, each point is as far from its end as the first; flipped, from the end behind', () => {
    const r = run();
    r.typed('.5');
    r.key('even');
    // 5 ft before the end at 10, and before the one at 6.
    expect(xs(r)).toEqual([5, 1]);
    r.key('flip');
    // 15 ft from the ends behind, at -10 and -20.
    expect(xs(r)).toEqual([5, -5]);
    expect(r.options).toMatchObject({ factor: 0.5, side: [1, 0, 0], even: true, flip: true, clamp: true });
    // Evenly at 0 the others may still move, so it isn't nothing.
    r.typed('0');
    expect(r.still).toBe(false);
    r.key('even');
    expect(r.still).toBe(true);
  });
});

describe('a slide of points', () => {
  it('takes the edge the pointer goes along, and the others the one that runs most that way', () => {
    // Each has an edge up and one to the right.
    const rails: SlideShown = { edges: false, points: Uint32Array.of(0, 1), starts: Uint32Array.of(0, 2, 4), to: Float64Array.of(0, 0, 4, 8, 0, 0, 0, 0, 7, 2, 0, 5), ends: Int32Array.of(2, 3, 4, 5), first: 0 };
    const r = run(rails);
    r.pointer([140, 100], false);
    expect(r.options.side).toEqual([1, 0, 0]);
    expect([...r.places.values()]).toEqual([[4, 0, 0], [1, 0, 5]]);
    expect(r.lines().others).toEqual([[[0, 0, 0], [0, 0, 4]]]);
    r.pointer([100, 80], false);
    expect([...r.places.values()]).toEqual([[0, 0, 2], [0, 0, 6]]);
  });
});

it('the edge nearest the pointer comes first, from its nearer end', () => {
  const topology = { points: [[0, 0, 0], [0, 0, 5], [9, 0, 0], [9, 0, 5]], edges: [[0, 1], [2, 3]] } as never;
  expect(slideOrder({ mode: 'edges', picked: [0, 1], topology }, [188, 60], px)).toEqual({ edges: [{ a: [9, 0, 5], b: [9, 0, 0] }, { a: [0, 0, 5], b: [0, 0, 0] }] });
  expect(slideOrder({ mode: 'faces', picked: [0], topology }, [0, 0], px)).toBeNull();
});

it('a move turns into a slide and back: the pointer, Ctrl and what is typed go to the one it is, and the axis keys to the move alone', () => {
  const s = new TransformSession({ mode: 'move', ids: [1], pivot: [0, 0, 0], viewRight: [1, 0, 0], viewUp: [0, 0, 1], viewToward: [0, -1, 0], ftPerPx: 0.1, pivotPx: [100, 100], startPx: [100, 100], units: 'ft', snapFt: 1 });
  s.pointer([150, 100], { ctrl: false, shift: false });
  s.modal({ typed: '3' });
  const r = run();
  s.slideBy(r);
  expect(r.factor).toBeCloseTo(0.5, 12);
  expect(s.label()).toBe(TEXT.slide.step);
  expect(s.status()).toBe(TEXT.slide.status('0.50'));
  s.modal('axisX');
  expect(s.lock).toEqual({ kind: 'free' });
  s.modal({ typed: '1' });
  expect(r.factor).toBe(1);
  expect(s.isIdentity()).toBe(false);
  s.slideBy(null);
  expect(s.typed).toBe('');
  expect(s.matrix()[3]).toBeCloseTo(5, 12);
});
