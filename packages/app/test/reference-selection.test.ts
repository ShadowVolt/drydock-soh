// SPDX-License-Identifier: MIT
// The selected reference picture beside the part selection, and what a confirmed G, R, S or handle drag does to it.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../src/shared/text';
import { bindExclusive, planeAfterTransform, planeOnView, planeTurnedTo, ReferenceSelection } from '../src/renderer/model/reference-selection';
import { aboutPivot, TransformSession } from '../src/renderer/view/transform';
import { Selection } from '../src/renderer/view/picking';

/** A left plane, unlocked, 10 ft by 5 ft, centred at (0, 2, 3). */
const p: api.ReferencePlane = {
  id: 'ref-1', file: 'references/side.png', view: 'left', origin: [0, 2, 3], u: [0, -1, 0], v: [0, 0, 1],
  widthFt: 10, heightFt: 5, opacity: 0.5, locked: false, shown: true,
};
const aboutPivotZ = (c: api.Vec3, deg: number): api.Mat4 => aboutPivot(c, api.rotation([0, 0, 1], deg));

describe('reference selection', () => {
  it('a handle move keeps the view; a turn makes it a chosen plane; a zero drag makes no step', () => {
    const moved = planeAfterTransform(p, api.translation([0, 1, 0]))!;
    expect(moved.view).toBe('left');
    expect(moved.origin).toEqual([0, 3, 3]);
    const turned = planeAfterTransform(p, aboutPivotZ(p.origin, 15))!;
    expect(turned.view).toBeNull();
    expect(turned.origin[0]).toBeCloseTo(0, 9);
    expect(turned.origin[1]).toBeCloseTo(2, 9);
    expect(planeAfterTransform(p, api.identity())).toBeNull();
  });

  it('picking a plane clears the parts and picking a part clears the plane', () => {
    const parts = new Selection();
    const refs = new ReferenceSelection();
    const off = bindExclusive(parts, refs);
    parts.set([1]);
    refs.set('ref-1');
    expect(parts.ids).toEqual([]);
    expect(refs.id).toBe('ref-1');
    parts.set([2]);
    expect(refs.id).toBeNull();
    // clearing one leaves the other alone
    refs.set('ref-1');
    refs.set(null);
    parts.set([3]);
    parts.set([]);
    expect(refs.id).toBeNull();
    off();
    refs.set('ref-2');
    parts.set([4]);
    expect(refs.id).toBe('ref-2');
  });

  it('tells its listeners once per change', () => {
    const refs = new ReferenceSelection();
    let n = 0;
    const off = refs.onChange(() => n++);
    refs.set('ref-1');
    refs.set('ref-1');
    refs.set(null);
    off();
    refs.set('ref-2');
    expect(n).toBe(2);
  });

  it('a plane scales evenly only: a scale handle along one axis grows width and height together', () => {
    // Looking from the port side (camera at -x): right is -y, up is +z, toward the viewer is -x.
    const s = new TransformSession({
      mode: 'scale', ids: [], pivot: p.origin, viewRight: [0, -1, 0], viewUp: [0, 0, 1], viewToward: [-1, 0, 0],
      ftPerPx: 0.1, pivotPx: [100, 100], startPx: [100, 50], units: 'm', snapFt: 1, lock: { kind: 'axis', axis: 2 }, scaleRefFt: 5, even: true,
    });
    s.pointer([100, 25], { ctrl: false, shift: false }); // 2.5 ft up the z arrow of 5 ft: a factor of 1.5
    const m = s.matrix();
    expect([m[0], m[5], m[10]]).toEqual([1.5, 1.5, 1.5]);
    const r = planeAfterTransform(p, m)!;
    expect([r.widthFt, r.heightFt]).toEqual([15, 7.5]);
    expect(r.origin).toEqual(p.origin);
    expect(r.view).toBe('left');
    // a lock to a plane scales evenly too, and the status line says so without an axis
    s.modal('planeZ');
    s.pointer([100, 0], { ctrl: false, shift: false });
    const m2 = s.matrix();
    expect(m2[0]).toBe(m2[5]);
    expect(m2[5]).toBe(m2[10]);
    expect(s.status()).toMatch(new RegExp(`^${TEXT.transform.free(TEXT.transform.scale, '\u0001').split('\u0001')[0]!.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}`));
  });

  it('a locked plane is refused by core, naming it', () => {
    expect(() => planeAfterTransform({ ...p, locked: true }, api.translation([1, 0, 0]))).toThrow(/ref-1 is locked/);
  });

  it("a plane put on another view turns about its centre onto that view's frame; Align to view faces the camera", () => {
    const top = planeOnView(p, 'top')!;
    expect(top.view).toBe('top');
    expect([top.u, top.v]).toEqual([api.referenceFrame('top').u, api.referenceFrame('top').v]);
    top.origin.forEach((x, i) => expect(x).toBeCloseTo(p.origin[i]!, 9));
    expect([top.widthFt, top.heightFt]).toEqual([10, 5]);
    expect(planeOnView(p, 'left')).toBeNull(); // already there: no step
    // a camera looking along +y (right +x, up +z): the plane faces it, keeping its centre
    const faced = planeTurnedTo(p, [1, 0, 0], [0, 0, 1])!;
    faced.u.forEach((x, i) => expect(x).toBeCloseTo([1, 0, 0][i]!, 9));
    faced.v.forEach((x, i) => expect(x).toBeCloseTo([0, 0, 1][i]!, 9));
    faced.origin.forEach((x, i) => expect(x).toBeCloseTo(p.origin[i]!, 9));
    expect(faced.view === null || faced.view === 'back').toBe(true);
    expect(() => planeOnView({ ...p, locked: true }, 'top')).toThrow(/locked/);
  });
});
