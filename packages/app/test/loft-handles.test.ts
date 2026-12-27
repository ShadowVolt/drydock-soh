// SPDX-License-Identifier: MIT
// A new form's handles in the view without the DOM (renderer/model/loft-handles.ts): where each cross-section's ring and dots fall, which one is under the
// pointer, what a drag on each does to the form (Shift fine, Ctrl on the grid), and where along the form a click lands.
import { describe, expect, it } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import { alongAtRay, dragAlong, draggedBy, grabbedValue, grabDirection, loftHandleAt, ringWorld, sectionHandles, type LoftGrab } from '../src/renderer/model/loft-handles';
import { LEAST_FT, newShape, resized, shifted, sizeOf } from '../src/renderer/model/form/form-shape';
import { FEET_PER_METER } from '../src/shared/grid-snap';

/** Two ellipses of 16 points at `at` along the form, each with its width, height and the height of its middle. */
function form(rows: readonly { readonly at: number; readonly width: number; readonly height: number; readonly middle: number }[], axis: 'y' | 'x' = 'y'): api.FormShape {
  let f = newShape('ellipse', axis, [0, 0, 0]);
  const k = axis === 'y' ? 1 : 0;
  f = { ...f, sections: f.sections.map((s, i) => ({ ...s, at: rows[i]!.at, places: s.places.map((p): api.Vec3 => (k === 1 ? [p[0], rows[i]!.at, p[2]] : [rows[i]!.at, p[1], p[2]])) })) };
  rows.forEach((r, i) => {
    f = resized(resized(f, i, 'width', r.width, 'one'), i, 'height', r.height, 'one');
    f = shifted(f, i, [0, r.middle - sizeOf(f, i).middle], 'one');
  });
  return f;
}
const two = form([{ at: 0, width: 4, height: 2, middle: 1 }, { at: 10, width: 6, height: 4, middle: 2 }]);
/** From the left side (looking along +x) at 10 px a foot: y to the right, z up the screen. */
const left10 = (p: api.Vec3): readonly [number, number] => [500 + p[1] * 10, 500 - p[2] * 10];
/** From the front-ish: x to the right, z up, y a little to the right as it goes back, so every handle is apart. */
const front10 = (p: api.Vec3): readonly [number, number] => [500 + p[0] * 10 + p[1] * 4, 500 - p[2] * 10 + p[1] * 1.5];
const near = (a: api.Vec3, b: api.Vec3): void => a.forEach((v, i) => expect(v).toBeCloseTo(b[i]!, 9));

describe("a new form's handles", () => {
  it('place a ring and four dots on each cross-section, the middle one at its center', () => {
    const h = sectionHandles(two, 1);
    near(h.centre, [0, 10, 2]);
    near(h.side[0], [3, 10, 2]);
    near(h.side[1], [-3, 10, 2]);
    near(h.top[0], [0, 10, 4]);
    near(h.top[1], [0, 10, 0]);
    // along x the width runs on y
    const hx = sectionHandles(form([{ at: 5, width: 4, height: 2, middle: 0 }, { at: 9, width: 4, height: 2, middle: 0 }], 'x'), 0);
    near(hx.side[0], [5, 2, 0]);
    near(hx.side[1], [5, -2, 0]);
    const ring = ringWorld(two, 0);
    expect(ring).toHaveLength(16);
    for (const p of ring) {
      expect(p[1]).toBe(0);
      expect((p[0] / 2) ** 2 + (p[2] - 1) ** 2).toBeCloseTo(1, 9);
    }
  });

  it('find the dot under the pointer first, then the ring', () => {
    const at = (p: api.Vec3): [number, number] => [front10(p)[0], front10(p)[1]];
    expect(loftHandleAt(two, front10, at([3, 10, 2]))).toEqual({ kind: 'side', index: 1, sign: 1 });
    expect(loftHandleAt(two, front10, at([-3, 10, 2]))).toEqual({ kind: 'side', index: 1, sign: -1 });
    expect(loftHandleAt(two, front10, at([0, 10, 4]))).toEqual({ kind: 'top', index: 1, sign: 1 });
    expect(loftHandleAt(two, front10, at([0, 10, 0]))).toEqual({ kind: 'top', index: 1, sign: -1 });
    expect(loftHandleAt(two, front10, at([0, 0, 1]))).toEqual({ kind: 'centre', index: 0, sign: 1 });
    // On the first ring, up to starboard, away from every dot. The ring begins at the bottom, and its place 2 lies under a side dot of the second one, which goes first.
    expect(loftHandleAt(two, front10, at(ringWorld(two, 0)[2]!))).toEqual({ kind: 'side', index: 1, sign: -1 });
    expect(loftHandleAt(two, front10, at(ringWorld(two, 0)[6]!))).toEqual({ kind: 'ring', index: 0, sign: 1 });
    expect(loftHandleAt(two, front10, [5, 5])).toBeNull();
  });

  it('a ring dragged along the form moves its cross-section, never past a neighbor', () => {
    const g: LoftGrab = { kind: 'ring', index: 0, sign: 1 };
    near(grabDirection(two, g), [0, 1, 0]);
    expect(draggedBy(two, g, 3, 'one', {}).sections[0]!.at).toBe(3);
    expect(draggedBy(two, g, 30, 'one', {}).sections[0]!.at).toBe(10);
    expect(draggedBy(two, g, -4, 'one', {}).sections[0]!.at).toBe(-4);
    expect(draggedBy(two, g, 3, 'one', {}).sections[1]).toBe(two.sections[1]);
  });

  it('side dots set the width, top and bottom the height about the same middle, the middle dot its height', () => {
    const size = (g: LoftGrab, ft: number) => sizeOf(draggedBy(two, g, ft, 'one', {}), g.index);
    expect(size({ kind: 'side', index: 1, sign: 1 }, 1).width).toBeCloseTo(8, 9);
    expect(size({ kind: 'side', index: 1, sign: -1 }, 1).width).toBeCloseTo(8, 9);
    near(grabDirection(two, { kind: 'side', index: 1, sign: -1 }), [-1, 0, 0]);
    const taller = size({ kind: 'top', index: 0, sign: 1 }, 0.5);
    expect(taller.height).toBeCloseTo(3, 9);
    expect(taller.middle).toBeCloseTo(1, 9);
    near(grabDirection(two, { kind: 'top', index: 0, sign: -1 }), [0, 0, -1]);
    expect(size({ kind: 'centre', index: 0, sign: 1 }, -2).middle).toBeCloseTo(-1, 9);
    // never to nothing
    expect(size({ kind: 'side', index: 0, sign: 1 }, -50).width).toBeCloseTo(LEAST_FT, 9);
  });

  it('Ctrl puts the value on the grid step, whatever its size, and Shift with it on a tenth of a step', () => {
    const g: LoftGrab = { kind: 'side', index: 0, sign: 1 };
    const width = (ft: number, o: Parameters<typeof draggedBy>[4]): number => grabbedValue(draggedBy(two, g, ft, 'one', o), g);
    expect(width(1.5, { snap: true, step: 2 })).toBeCloseTo(8, 9); // 4 + 3 = 7: step 1 would stay 7
    expect(width(1.5, { snap: true, step: 1 })).toBeCloseTo(7, 9);
    expect(width(1.1, { snap: true, step: FEET_PER_METER })).toBeCloseTo(2 * FEET_PER_METER, 9);
    expect(width(1.1, { snap: true, fine: true, step: 1 })).toBeCloseTo(6.2, 9);
  });

  it('a pointer move becomes feet along the handle, a tenth with Shift; none when the handle points at the camera', () => {
    // from the left, z runs up the screen at 10 px a foot: 20 px up is 2 ft
    expect(dragAlong(left10, [0, 0, 1], [0, 0, 1], [500, 500], [500, 480], false)).toBeCloseTo(2, 9);
    expect(dragAlong(left10, [0, 0, 1], [0, 0, 1], [500, 500], [500, 480], true)).toBeCloseTo(0.2, 9);
    // across the line, nothing
    expect(dragAlong(left10, [0, 0, 1], [0, 0, 1], [500, 500], [530, 500], false)).toBeCloseTo(0, 9);
    // x points straight at the eye from the left: no way to drag along it
    expect(dragAlong(left10, [0, 0, 1], [1, 0, 0], [500, 500], [530, 500], false)).toBeNull();
  });

  it('a click from the side or the top lands at the pointer along the form', () => {
    // From the left side, whatever the depth.
    expect(alongAtRay(two, [-50, 7, 3], [1, 0, 0])).toBeCloseTo(7, 9);
    // From above.
    expect(alongAtRay(two, [2, -4, 60], [0, 0, -1])).toBeCloseTo(-4, 9);
    const x = form([{ at: 5, width: 4, height: 2, middle: 0 }, { at: 9, width: 4, height: 2, middle: 0 }], 'x');
    expect(alongAtRay(x, [12, 3, 60], [0, 0, -1])).toBeCloseTo(12, 9);
    // One along the form gives no place.
    expect(alongAtRay(two, [0, -50, 0], [0, 1, 0])).toBeNull();
    // A slanted one meets the plane that faces it most: here the one through x = 0.
    expect(alongAtRay(two, [-10, 0, 1], [1, 1, 0])).toBeCloseTo(10, 9);
    // The place is the form's own: one that stands elsewhere in the ship counts from there.
    expect(alongAtRay({ ...two, frame: [1, 0, 0, 0, 0, 1, 0, 20, 0, 0, 1, 0, 0, 0, 0, 1] }, [-50, 27, 3], [1, 0, 0])).toBeCloseTo(7, 9);
  });
});
