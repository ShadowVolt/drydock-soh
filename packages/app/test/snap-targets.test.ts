// SPDX-License-Identifier: MIT
// What a pointer snaps to (renderer/view/snap-targets.ts), without WebGL: which target near it is taken, what is left out, and
// how a lock holds the way to it.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { topologyOf } from '../src/renderer/model/edit-selection';
import { groupsWithout } from '../src/renderer/view/depth-pass';
import { chooseTarget, ontoLock, ScreenField, type SnapHit, type SnapKind } from '../src/renderer/view/snap-targets';
import { TransformSession } from '../src/renderer/view/transform';
import type { SnapChoice, SnapTo } from '../src/renderer/view/transform-choices';
import { TEXT } from '../src/shared/text';

const ALL = new Set<SnapKind>(['point', 'edge', 'face']);
const t = topologyOf(api.box([0, 0, 0], [4, 4, 4]) as api.Face[]);
/** Seen from the front in a flat view: 100 px a foot, x to the right, z up from the bottom of a 600 px canvas, y the depth. */
const front = (p: api.Vec3): [number, number, number] => [100 + 100 * p[0], 500 - 100 * p[2], 10 + p[1]];
const field = (skip: ReadonlySet<number> = new Set()) => new ScreenField(7, t, front, [800, 600], true, { point: (i) => skip.has(i), edge: () => false });
const pointAt = (p: readonly number[]): number => t.points.findIndex((q) => q.every((x, k) => x === p[k]));

describe('snap targets', () => {
  it('a point comes before an edge that is nearer, then the nearest to the eye of those in one place, and only what is in sight', () => {
    // 6 px along the bottom edge from the corner at (100, 500), on the edge itself.
    const near = field().near([106, 500], ALL, null);
    const hit = chooseTarget(near, () => true)!;
    expect(hit).toMatchObject({ kind: 'point', part: 7, at: [0, 0, 0], on: { point: pointAt([0, 0, 0]) } });
    // With the front corner out of sight the one behind it is taken; with no point in sight, the edge.
    const at = (i: number): string => near[i]!.hit.at.join();
    expect(chooseTarget(near, (i) => at(i) !== '0,0,0')!.at).toEqual([0, 4, 0]);
    expect(chooseTarget(near, (i) => near[i]!.hit.kind === 'edge')!.kind).toBe('edge');
    expect(chooseTarget(near, () => false)).toBeNull();
    // Past 12 px from everything there is nothing.
    expect(field().near([300, 300], ALL, null)).toEqual([]);
  });

  it('a point that moves is no target, nor an edge that ends at it', () => {
    const corner = new Set([pointAt([0, 0, 0]), pointAt([0, 4, 0])]);
    expect(field().near([100, 500], ALL, corner)).toEqual([]);
    expect(field(corner).near([100, 500], new Set(['point']), null)).toEqual([]);
  });

  it('an edge is taken where the pointer is nearest it, also in perspective, or at its middle', () => {
    // 10 ft from the eye at one end, 40 at the other: what is drawn halfway is a fifth of the way.
    const line = { points: [[0, 10, 0], [8, 40, 0]], edges: [[0, 1]], faces: [], corners: [] } as never;
    const seen = (p: api.Vec3): [number, number, number] => [400 + (1000 * p[0]) / p[1], 300, p[1]];
    const f = new ScreenField(1, line, seen, [800, 600], false, { point: () => false, edge: () => false });
    const [n] = f.near([500, 304], new Set(['edge']), null);
    expect(n!.hit.at[0]).toBeCloseTo(1.6, 9);
    expect(n!.hit.at[1]).toBeCloseTo(16, 9);
    expect(n!.hit.px[0]).toBeCloseTo(500, 9);
    expect(n!.far).toBeCloseTo(4, 9);
    expect(f.near([500, 304], new Set(['edge']), null, true)[0]!.hit).toMatchObject({ at: [4, 25, 0], on: { edge: 0, along: 0.5 } });
  });

  it('a lock lets only its part of the way through', () => {
    const [from, to]: api.Vec3[] = [[1, 2, 3], [4, 6, 8]];
    expect(ontoLock(from!, to!, { kind: 'free' })).toEqual([3, 4, 5]);
    expect(ontoLock(from!, to!, { kind: 'axis', axis: 1 })).toEqual([0, 4, 0]);
    expect(ontoLock(from!, to!, { kind: 'plane', normal: 2 })).toEqual([3, 4, 0]);
  });

  it('faces that move are parted from the groups a part is drawn in', () => {
    const groups = [{ start: 0, count: 9, materialIndex: 0 }, { start: 9, count: 3, materialIndex: 1 }];
    expect(groupsWithout(groups, [5, 6, 6, 5], new Set([6]), 2)).toEqual([
      { start: 0, count: 3, materialIndex: 0 },
      { start: 3, count: 6, materialIndex: 2 },
      { start: 9, count: 3, materialIndex: 1 },
    ]);
  });
});

describe('a move that snaps', () => {
  const hit: SnapHit = { kind: 'point', at: [7, 1, 2], px: [0, 0], part: 2, on: { point: 0 } };
  /** 0.1 ft a pixel, from the front; `choice` as the header has it. The place put on a target is (1, 0, 0). */
  const session = (choice: SnapChoice, found: SnapHit | null = hit, merges = false) => {
    let asked = 0;
    const s = new TransformSession({
      mode: 'move', ids: [1], pivot: [0, 0, 0], viewRight: [1, 0, 0], viewUp: [0, 0, 1], viewToward: [0, -1, 0], ftPerPx: 0.1, pivotPx: [100, 100], startPx: [100, 100], units: 'ft', snapFt: 1,
      snap: { choice: () => choice, target: () => (asked++, found), source: () => [1, 0, 0], merges: () => merges },
    });
    return { s, asked: () => asked };
  };
  const way = (s: TransformSession): number[] => [3, 7, 11].map((i) => s.matrix()[i]!);
  const to = (...k: SnapTo[]): SnapChoice => ({ on: false, to: new Set(k), with: 'closest' });

  it('Ctrl does the opposite of the switch, and the grid step alone is what Ctrl always did', () => {
    const { s, asked } = session(to('grid'));
    s.pointer([123, 100], { ctrl: false, shift: false });
    expect(way(s)[0]).toBeCloseTo(2.3, 12);
    s.pointer([123, 100], { ctrl: true, shift: false });
    expect(way(s)).toEqual([2, 0, 0]);
    expect(asked()).toBe(0);
    const on = session({ ...to('point'), on: true });
    on.s.pointer([123, 100], { ctrl: false, shift: false });
    expect(way(on.s)).toEqual([6, 1, 2]);
    on.s.pointer([123, 100], { ctrl: true, shift: false });
    expect(way(on.s)[0]).toBeCloseTo(2.3, 12);
    expect(on.s.hit).toBeNull();
  });

  it('a target comes before the step; it is looked for once a move of the pointer, and not before the first one', () => {
    const { s, asked } = session({ ...to('grid', 'point'), on: true });
    expect(s.isIdentity()).toBe(true);
    expect(asked()).toBe(0);
    s.pointer([123, 100], { ctrl: false, shift: false });
    expect(way(s)).toEqual([6, 1, 2]);
    expect(s.hit).toBe(hit);
    s.status();
    expect(asked()).toBe(1);
    const none = session({ ...to('grid', 'point'), on: true }, null);
    none.s.pointer([123, 100], { ctrl: false, shift: false });
    expect(way(none.s)).toEqual([2, 0, 0]);
  });

  it('the status line says what it is on, that two points become one, and that a lock keeps it level', () => {
    const { s } = session({ ...to('point'), on: true });
    s.pointer([123, 100], { ctrl: false, shift: false });
    expect(s.status()).toContain(TEXT.snapping.onto.point);
    s.modal('axisX');
    expect(way(s)).toEqual([6, 0, 0]);
    expect(s.status()).toContain(TEXT.snapping.level.point);
    s.modal({ typed: '3' });
    expect([way(s)[0], s.hit]).toEqual([3, null]);
    const own = session({ ...to('point'), on: true }, hit, true).s;
    own.pointer([123, 100], { ctrl: false, shift: false });
    expect(own.status()).toContain(TEXT.snapping.merges);
  });
});
