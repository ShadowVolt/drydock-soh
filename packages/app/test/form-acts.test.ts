// SPDX-License-Identifier: MIT
// A form's sections in numbers (renderer/model/form/form-shape.ts): corners and sections moved with their neighbors, added, taken out and rounded, sizes,
// a new form's three starts, and a form's own measure in the ship.
import { describe, expect, it } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import { loopOf } from '../src/renderer/drawing/outline-model';
import {
  alike, apart, cornerCount, cornerPlace, cornersOf, edgePointInSection, endAt, fromShip, inShip, isActiveCorner, movedCorner, movedSection, newShape, outlineOfSection, radiusRoom, railCornersOf, railWorld, resized, ROUND_BOX_POINTS, sectionBetween, shifted, sizeOf, STEP_FT, toShip, trueSize, undone, withCorner, withEnd, withoutCorner, withoutSection, withRadius, withSection,
} from '../src/renderer/model/form/form-shape';
import { FEET_PER_METER as M } from '../src/shared/grid-snap';

/** 4 m wide, 3 m high and 12 m long: corners c1 and c2 to starboard, sections s1 and s2. */
const block = newShape('block', 'y', [0, 0, 0]);
/** A corner's place in meters. */
const at = (f: api.FormShape, section: number, id: string): readonly number[] => outlineOfSection(f, section).corners.find((c) => c.id === id)!.at.map((v) => v / M);
const near = (is: readonly number[], to: readonly number[]): void => {
  expect(is).toHaveLength(to.length);
  is.forEach((v, i) => expect(v).toBeCloseTo(to[i]!, 6));
};
const meters = (f: api.FormShape, section: number): readonly number[] => {
  const s = sizeOf(f, section);
  return [s.width / M, s.height / M, s.low / M];
};
const loop = (f: api.FormShape, section: number): readonly api.Vec2[] => loopOf(outlineOfSection(f, section)).map((p) => p.at);

describe('a new form', () => {
  it('is a block of two sections 12 m apart, standing on its place', () => {
    expect(block.sections.map((s) => +(s.at / M).toFixed(6))).toEqual([-6, 6]);
    for (const i of [0, 1]) near(meters(block, i), [4, 3, 0]);
    expect([block.half, block.smooth, block.ends, cornerCount(block, 0)]).toEqual([true, false, 'both', 4]);
    near(inShip(newShape('block', 'x', [1, 2, 3]), [0, 0, 0]), [1, 2, 3]);
  });

  it('is an ellipse of any count, or a rounded box, whose corners stay open to change with 20 points', () => {
    for (const points of [8, 15, 16, 64]) {
      const f = newShape('ellipse', 'y', [0, 0, 0], { points, corner: 0.25 });
      expect(loop(f, 0)).toHaveLength(points);
      for (const [u, v] of loop(f, 0)) expect(Math.hypot(u, v - 1.5 * M)).toBeCloseTo(1.5 * M, 6);
    }
    for (const points of [8, 9, 10, 11, 16, 19, 20, 21, 64]) expect(loop(newShape('roundedBox', 'y', [0, 0, 0], { points, corner: 0.25 }), 0)).toHaveLength(points);
    const f = newShape('roundedBox', 'y', [0, 0, 0]);
    expect(f.corners).toHaveLength(2);
    expect(f.sections[0]!.radii.map((r) => +(r / M).toFixed(6))).toEqual([0.75, 0.75]);
    expect(newShape('roundedBox', 'y', [0, 0, 0], { points: ROUND_BOX_POINTS, corner: 0 }).sections[0]!.radii.every((r) => r === 0)).toBe(true);
    // Each start is as large along the other two ways, and one that lies flat has its place in the middle.
    near(meters(newShape('block', 'x', [0, 0, 0]), 1), [4, 3, 0]);
    near(meters(newShape('block', 'z', [0, 0, 0]), 1), [4, 3, -1.5]);
  });
});

describe('a corner moved', () => {
  it('moves in this section alone, in all, or in those near it with less the farther they are', () => {
    const by: api.Vec2 = [0.5 * M, 0.2 * M];
    const one = movedCorner(block, 0, 'c2', by, 'one');
    near(at(one, 0, 'c2'), [2.5, 3.2]);
    expect(one.sections[1]).toBe(block.sections[1]);
    const all = movedCorner(block, 0, 'c2', by, 'all');
    near(at(all, 1, 'c2'), [2.5, 3.2]);
    const three = withSection(withSection(block, 0)!.shape, 1 * M)!.shape;
    const some = movedCorner(three, 1, 'c2', by, 'near');
    near(at(some, 1, 'c2'), [2.5, 3.2]);
    const moved = at(some, 2, 'c2')[0]! - 2;
    expect(moved).toBeGreaterThan(0.2);
    expect(moved).toBeLessThan(0.5);
    // 6 m off is far.
    near(at(some, 0, 'c2'), [2, 3]);
    near(at(some, 3, 'c2'), [2, 3]);
  });

  it('stops at the middle of a half', () => {
    near(at(movedCorner(block, 0, 'c2', [-10 * M, 0], 'one'), 0, 'c2'), [0, 3]);
  });

  it('takes along what stands in one place with it', () => {
    const f = withCorner(block, 'c1', 1);
    expect(cornersOf(f.shape, 0)).toHaveLength(2);
    const moved = movedCorner(f.shape, 0, 'c2', [M, 0], 'one');
    near(at(moved, 0, f.corner), [3, 3]);
  });
});

describe('a corner added and taken out', () => {
  const { shape, corner } = withCorner(block, 'c1', 0.5);

  it('lies on the edge in every section, where it changes nothing', () => {
    expect(shape.corners).toEqual(['c1', corner, 'c2']);
    for (const i of [0, 1]) {
      near(at(shape, i, corner), [2, 1.5]);
      near(meters(shape, i), [4, 3, 0]);
      expect(cornersOf(shape, i)).toHaveLength(2);
      expect(cornersOf(shape, i, corner)).toHaveLength(3);
    }
  });

  it('stays on the line between its neighbors until it is moved itself', () => {
    near(at(movedCorner(shape, 1, 'c2', [-1 * M, 0], 'one'), 1, corner), [1.5, 1.5]);
    const out = movedCorner(shape, 0, corner, [0.5 * M, 0], 'one');
    near(at(movedCorner(out, 0, 'c2', [-1 * M, 0], 'one'), 0, corner), [2.5, 1.5]);
  });

  it('goes over a half\'s middle, too', () => {
    const f = withCorner(block, 'middle', 0.5);
    expect(f.shape.corners[0]).toBe(f.corner);
    near(at(f.shape, 0, f.corner), [1, 0]);
    const top = withCorner(block, 'c2', 0.5);
    expect(top.shape.corners.at(-1)).toBe(top.corner);
    near(at(top.shape, 0, top.corner), [1, 3]);
  });

  it('keeps clear of a rounding beside it', () => {
    const round = newShape('roundedBox', 'y', [0, 0, 0]);
    const f = withCorner(round, 'c1', 0);
    near(at(f.shape, 0, f.corner), [2, 0.75]);
    const now = loop(f.shape, 0);
    for (const p of loop(round, 0)) expect(Math.min(...now.map((q) => Math.hypot(q[0] - p[0], q[1] - p[1])))).toBeLessThan(1e-6);
  });

  it('leaves one section alone, prunes when straight everywhere, and never the last corners', () => {
    const out = movedCorner(shape, 0, corner, [0.5 * M, 0], 'all');
    const left = withoutCorner(out, 0, corner)!;
    near(at(left, 0, corner), [2, 1.5]);
    near(at(left, 1, corner), [2.5, 1.5]);
    expect(cornersOf(left, 0)).toHaveLength(2);
    expect(railCornersOf(left, 0).map((c) => c.id)).toEqual([corner]);
    expect([isActiveCorner(left, 0, corner), isActiveCorner(left, 1, corner)]).toEqual([false, true]);
    // Deleting it in the last section where it bends prunes the dead corner from the form.
    const pruned = withoutCorner(left, 1, corner)!;
    expect(pruned.corners).toEqual(['c1', 'c2']);
    expect(withoutCorner(block, 0, 'c2')).toBeNull();
  });

  it('reports neighbor places, edge previews, and 3D rails for every corner', () => {
    const out = movedCorner(shape, 0, corner, [0.5 * M, 0], 'one');
    near(cornerPlace(out, 0, corner)!.map((v) => v / M), [2.5, 1.5]);
    near(cornerPlace(out, 1, corner)!.map((v) => v / M), [2, 1.5]);
    near(edgePointInSection(block, 1, 'c1', 0.25)!.map((v) => v / M), [2, 0.75]);
    const rails = railWorld(out, corner);
    expect(rails).toHaveLength(2);
    expect(rails[0]!.map((p) => p.map((v) => +(v / M).toFixed(4)))).toEqual([[2.5, -6, 1.5], [2, 6, 1.5]]);
    expect(rails[1]!.map((p) => p.map((v) => +(v / M).toFixed(4)))).toEqual([[-2.5, -6, 1.5], [-2, 6, 1.5]]);
  });
});

describe('a radius', () => {
  it('is no larger than its sides have room for', () => {
    expect(radiusRoom(block, 0, 'c2') / M).toBeCloseTo(2, 6);
    expect(withRadius(block, 0, 'c2', 10 * M, 'one').sections[0]!.radii[1]! / M).toBeCloseTo(2, 6);
    const all = withRadius(block, 0, 'c2', 0.5 * M, 'all');
    expect(all.sections.map((s) => +(s.radii[1]! / M).toFixed(6))).toEqual([0.5, 0.5]);
    near(meters(all, 0), [4, 3, 0]);
  });

  it('pushes a corner that only lies on its side out of the way', () => {
    const { shape, corner } = withCorner(block, 'c1', 0.5);
    const f = withRadius(shape, 0, 'c2', 2 * M, 'one');
    expect(f.sections[0]!.radii[2]! / M).toBeCloseTo(2, 6);
    near(at(f, 0, corner), [2, 1]);
  });

  it('does nothing in a section where the corner lies on a straight line', () => {
    const { shape, corner } = withCorner(block, 'c1', 0.5);
    const out = movedCorner(shape, 0, corner, [0.5 * M, 0], 'one');
    const f = withRadius(out, 0, corner, 0.2 * M, 'all');
    expect(f.sections[0]!.radii[1]).toBeGreaterThan(0);
    expect(f.sections[1]).toBe(out.sections[1]);
  });
});

describe('a section', () => {
  it('moves between its neighbors, and close to one stands on its spot: a step', () => {
    const f = withSection(block, 0)!.shape;
    expect(movedSection(f, 1, 2 * M).sections[1]!.at).toBe(2 * M);
    expect(movedSection(f, 1, 20 * M).sections[1]!.at).toBe(6 * M);
    expect(movedSection(f, 1, 6 * M - 0.9 * STEP_FT).sections[1]!.at).toBe(6 * M);
    // Its corners go with it.
    for (const p of movedSection(f, 1, 2 * M).sections[1]!.places) expect(p[1]).toBeCloseTo(2 * M, 9);
  });

  it('at an end goes back past its neighbor when it is let: a dish', () => {
    const f = withSection(block, 4 * M)!.shape;
    expect(movedSection(f, 2, 1 * M).sections[2]!.at).toBe(4 * M);
    const dish = movedSection(f, 2, 1 * M, true);
    expect(dish.sections[2]!.at).toBe(1 * M);
    // In the dish it goes on being dragged, and stops at the rim.
    expect(movedSection(dish, 2, 2 * M).sections[2]!.at).toBe(2 * M);
    expect(movedSection(dish, 2, 9 * M).sections[2]!.at).toBe(4 * M);
  });

  it('is added on the form\'s own skin, between two others alone', () => {
    const wide = resized(block, 1, 'width', 8 * M, 'one');
    const f = withSection(wide, 3 * M)!;
    expect(f.section).toBe(1);
    expect(f.shape.sections.map((s) => s.id)).toEqual(['s1', 's3', 's2']);
    near(meters(f.shape, 1), [7, 3, 0]);
    expect(withSection(block, 7 * M)).toBeNull();
    expect(withSection(block, 6 * M)).toBeNull();
    const longer = withEnd(wide, 8 * M);
    expect([longer.section, longer.shape.sections.length]).toEqual([2, 3]);
    near(meters(longer.shape, 2), [8, 3, 0]);
    expect(withEnd(wide, -8 * M).section).toBe(0);
    // Outward end direction works on increasing, decreasing, and step-ended forms.
    expect([endAt(block, 'start', 2 * M) / M, endAt(block, 'end', 2 * M) / M]).toEqual([-8, 8]);
    const reversed: api.FormShape = { ...block, sections: [block.sections[1]!, block.sections[0]!] };
    expect([endAt(reversed, 'start', 2 * M) / M, endAt(reversed, 'end', 2 * M) / M]).toEqual([8, -8]);
    const revExt = withEnd(reversed, endAt(reversed, 'end', 2 * M), 'end');
    expect(revExt.section).toBe(2);
    expect(revExt.shape.sections.map((s) => +(s.at / M).toFixed(4))).toEqual([6, -6, -8]);
    const stepped = withEnd(block, 6 * M, 'end').shape;
    expect(endAt(stepped, 'end', 2 * M) / M).toBe(8);
  });

  it('on a smooth form lies on its curve, which never goes past a neighbor', () => {
    const f: api.FormShape = { ...resized(withSection(block, 0)!.shape, 0, 'width', 2 * M, 'one'), smooth: true };
    const widths = [0.25, 0.5, 0.75].map((t) => sizeOf({ ...f, sections: [sectionBetween(f, 0, t)] }, 0).width / M);
    expect(widths[1]).toBeGreaterThan(3);
    for (const w of widths) expect(w).toBeLessThanOrEqual(4 + 1e-9);
    // Between two alike it runs straight.
    for (const t of [0.25, 0.5, 0.75]) expect(sizeOf({ ...f, sections: [sectionBetween(f, 1, t)] }, 0).width / M).toBeCloseTo(4, 9);
  });

  it('is taken out, but for the last two', () => {
    expect(withoutSection(block, 0)).toBeNull();
    expect(withoutSection(withSection(block, 0)!.shape, 1)!.sections).toEqual(block.sections);
  });

  it('gets a width about its middle, a height from its lowest point, and is raised', () => {
    const f = resized(resized(shifted(block, 0, [0, 1 * M], 'one'), 0, 'width', 6 * M, 'one'), 0, 'height', 5 * M, 'one');
    near(meters(f, 0), [6, 5, 1]);
    near(meters(f, 1), [4, 3, 0]);
    // Lying flat it has no lowest point.
    near(meters(resized(newShape('block', 'z', [0, 0, 0]), 0, 'height', 5 * M, 'one'), 0), [4, 5, -2.5]);
    // In all sections each keeps its share.
    const both = resized(resized(block, 1, 'width', 8 * M, 'one'), 0, 'width', 6 * M, 'all');
    near([meters(both, 0)[0]!, meters(both, 1)[0]!], [6, 12]);
  });
});

describe('halves that differ', () => {
  const full = apart(block);
  /** Every place of one line within a millimeter of a place of the other, both ways. */
  const same = (a: readonly api.Vec2[], b: readonly api.Vec2[]): void => {
    for (const [l, m] of [[a, b], [b, a]] as const) for (const p of l) expect(Math.min(...m.map((q) => Math.hypot(q[0] - p[0], q[1] - p[1])))).toBeLessThan(1e-6);
  };

  it('a new form along the ship has both alike; one across it or lying flat has corners of its own all round', () => {
    expect((['y', 'x', 'z'] as const).map((axis) => newShape('block', axis, [0, 0, 0]).half)).toEqual([true, false, false]);
    expect(newShape('block', 'x', [0, 0, 0]).corners).toEqual(['c1', 'c2', '-c2', '-c1']);
    expect(newShape('ellipse', 'z', [0, 0, 0]).corners).toHaveLength(16);
  });

  it('apart, every corner has its twin and the shape is the same, roundings and the middle too', () => {
    expect([full.half, full.corners]).toEqual([false, ['c1', 'c2', '-c2', '-c1']]);
    const round = newShape('roundedBox', 'y', [0, 0, 0]);
    expect(loop(apart(round), 0)).toHaveLength(20);
    // One that is on the middle in every section has none.
    const ellipse = newShape('ellipse', 'y', [0, 0, 0]);
    expect(apart(ellipse).corners).toHaveLength(16);
    // And one that is there in this section alone, and round.
    const peak = withRadius(movedCorner(block, 0, 'c2', [-2 * M, 0], 'one'), 0, 'c2', 0.3 * M, 'one');
    for (const f of [block, round, ellipse, peak]) for (const i of [0, 1]) same(loop(apart(f), i), loop(f, i));
  });

  it('a corner moves by itself then', () => {
    const f = movedCorner(full, 0, '-c2', [-1 * M, 0], 'one');
    near(at(f, 0, '-c2'), [-3, 3]);
    near(at(f, 0, 'c2'), [2, 3]);
    // Another corner gets an id that neither half has.
    expect(withCorner(full, '-c2', 0.5).corner).toBe('c3');
  });

  it('alike again without a change, it is as it was, with the corners it had', () => {
    for (const f of [block, newShape('roundedBox', 'y', [0, 0, 0]), newShape('ellipse', 'y', [0, 0, 0])]) {
      const back = alike(apart(f))!;
      expect(back.changed).toBe(false);
      expect([back.shape.half, back.shape.corners]).toEqual([true, f.corners]);
      for (const i of [0, 1]) same(loop(back.shape, i), loop(f, i));
    }
    expect(alike(block)).toEqual({ shape: block, changed: false });
  });

  it('alike after a change, the starboard half is on both sides, and it says so', () => {
    const port = alike(movedCorner(full, 0, '-c2', [-1 * M, 0], 'one'))!;
    expect(port.changed).toBe(true);
    near(meters(port.shape, 0), [4, 3, 0]);
    const starboard = alike(movedCorner(full, 0, 'c2', [1 * M, 0], 'one'))!;
    expect(starboard.changed).toBe(true);
    near(meters(starboard.shape, 0), [6, 3, 0]);
    near(meters(starboard.shape, 1), [4, 3, 0]);
    // A slanted roof is cut at the middle: the starboard side of it stays where it was.
    const roof = alike(movedCorner(full, 0, '-c2', [0, -1 * M], 'one'))!.shape;
    expect(roof.corners).toHaveLength(3);
    near(at(roof, 0, roof.corners[2]!), [0, 2.5]);
    near(at(roof, 0, 'c2'), [2, 3]);
    near(at(roof, 1, roof.corners[2]!), [0, 3]);
  });

  it('takes the ship\'s starboard half where the frame is mirrored, and the middle of a form off to one side', () => {
    const copy: api.FormShape = { ...full, frame: [-1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] };
    // Its own c2 is to port in the ship.
    const f = alike(movedCorner(copy, 0, 'c2', [1 * M, 0], 'one'))!;
    expect([f.changed, f.shape.corners]).toEqual([true, ['c1', 'c2']]);
    near(meters(f.shape, 0), [4, 3, 0]);
    const aside = alike(shifted(full, 0, [5 * M, 0], 'all'))!;
    expect(aside.changed).toBe(false);
    expect(aside.shape.frame[3]! / M).toBeCloseTo(5, 6);
    near(at(aside.shape, 0, 'c2'), [2, 3]);
  });
});

describe('a section moved whole', () => {
  it('goes across and up, alone or with others: a wing gets its sweep', () => {
    const wing = newShape('block', 'x', [0, 0, 0]);
    const one = shifted(wing, 1, [-3 * M, 1 * M], 'one');
    const s = sizeOf(one, 1);
    near([s.center / M, s.low / M, s.width / M, s.height / M], [-3, 1, 4, 3]);
    expect(one.sections[0]).toBe(wing.sections[0]);
    const all = shifted(wing, 1, [-3 * M, 0], 'all');
    near([sizeOf(all, 0).center / M, sizeOf(all, 1).center / M], [-3, -3]);
    const near_ = shifted(withSection(wing, 5 * M)!.shape, 2, [0, 1 * M], 'near');
    expect(sizeOf(near_, 1).low / M).toBeGreaterThan(0.5);
    expect(sizeOf(near_, 1).low / M).toBeLessThan(1);
  });

  it('with both halves alike goes up and down alone', () => {
    near(meters(shifted(block, 0, [2 * M, 1 * M], 'one'), 0), [4, 3, 1]);
    expect(sizeOf(shifted(block, 0, [2 * M, 1 * M], 'one'), 0).center).toBeCloseTo(0, 9);
  });
});

describe('a form in the ship', () => {
  it('has a way back out of its frame, a mirrored and a scaled one too', () => {
    const frame: api.Mat4 = [0, -2, 0, 5, 1, 0, 0, 7, 0, 0, -3, 2, 0, 0, 0, 1];
    const p: api.Vec3 = [1.5, -2, 4];
    near(inShip({ frame: undone(frame) }, inShip({ frame }, p)), p);
  });

  it('counts as the ship does where its frame lies along it, turned round too', () => {
    const moved: api.FormShape = { ...block, frame: [-1, 0, 0, 5, 0, 1, 0, 7, 0, 0, 1, 2, 0, 0, 0, 1] };
    expect([toShip(moved, 0, 1), toShip(moved, 1, 1), toShip(moved, 2, 1)]).toEqual([4, 8, 3]);
    for (const k of [0, 1, 2] as const) expect(fromShip(moved, k, toShip(moved, k, 1.5))).toBeCloseTo(1.5, 9);
    // Turned out of it, it counts for itself.
    const turned: api.FormShape = { ...block, frame: [0, -1, 0, 5, 1, 0, 0, 7, 0, 0, 1, 2, 0, 0, 0, 1] };
    expect(toShip(turned, 1, 3)).toBe(3);
  });

  it('takes a resize of its part out of the frame, so that lengths are the ship\'s', () => {
    const large: api.FormShape = { ...block, frame: [2, 0, 0, 5, 0, 3, 0, 7, 0, 0, 2, 2, 0, 0, 0, 1] };
    const f = trueSize(large);
    near(meters(f, 0), [8, 6, 0]);
    expect(f.sections[1]!.at / M).toBeCloseTo(18, 6);
    large.sections.forEach((s, i) => s.places.forEach((p, k) => near(inShip(f, f.sections[i]!.places[k]!), inShip(large, p))));
    expect(trueSize(block)).toBe(block);
  });
});
