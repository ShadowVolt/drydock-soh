// SPDX-License-Identifier: MIT
// A corridor's bend by hand stops at the least radius core takes, half the corridor's width (rust/src/interior/runs.rs).
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { atLeastRadius, curveInto, endWay, roomToBend, runWith, startWay, type Flat } from '../src/renderer/interior/corridor-run';

const run = (chord: number, bulge?: number): api.Run => ({ start: [0, 0, 0], legs: [{ id: 'l1', to: [chord, 0, 0], ...(bulge ? { bulge } : {}) }], closed: false, width: 6.5, height: 10 });
const radius = (c: number, b: number): number => (c * (1 + b * b)) / (4 * Math.abs(b));
/** Whether core makes a corridor of the run. */
const taken = (r: api.Run): boolean => {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Bend') as never);
  try {
    doc.apply(api.commandOf(api.addCorridor({ run: r, frame: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4 })));
    return true;
  } catch {
    return false;
  }
};

describe('a bend dragged by hand', () => {
  it('stops where core would refuse one tighter, on either side, and says so', () => {
    for (const side of [-1, 1]) {
      const r = runWith(run(4), { kind: 'curve', leg: 'l1' }, [2, side * 9, 0]);
      const b = r.legs[0]!.bulge!;
      expect(radius(4, b)).toBeCloseTo(3.25, 4);
      expect(atLeastRadius(r, 0)).toBe(true);
      expect(taken(r)).toBe(true);
      expect(taken({ ...r, legs: [{ ...r.legs[0]!, bulge: b * 1.2 }] })).toBe(false);
    }
  });
  it('goes to a half circle where the ends are a corridor apart, and is not held short of its limit', () => {
    const wide = runWith(run(10), { kind: 'curve', leg: 'l1' }, [5, -9, 0]);
    expect([Math.abs(wide.legs[0]!.bulge!), atLeastRadius(wide, 0)]).toEqual([1, false]);
    expect(atLeastRadius(runWith(run(4), { kind: 'curve', leg: 'l1' }, [2, -0.2, 0]), 0)).toBe(false);
  });
  it('drawn on from a stretch, its end goes out as far as the bend needs', () => {
    const to = roomToBend([0, 0, 0], [1, 1, 2], 0.4, 6.5);
    expect(radius(Math.hypot(to[0], to[1]), 0.4)).toBeCloseTo(3.25, 4);
    expect([to[0] - to[1], to[2]]).toEqual([0, 2]);
    expect(roomToBend([0, 0, 0], [9, 0, 0], 0.4, 6.5)).toEqual([9, 0, 0]);
  });
});

describe('a curve into a doorway', () => {
  const A: api.Vec3 = [0, 0, 0];
  /** The way from A going +x into a door at `b`, checked: it leaves and arrives as asked with no corner between, and core makes it. */
  const smooth = (b: api.Vec3, into: Flat): void => {
    const w = curveInto(A, [1, 0], b, into, 6.5);
    if ('needsFt' in w) throw new Error(`no way, ${w.needsFt} ft needed`);
    let [at, way]: [api.Vec3, Flat] = [A, [1, 0]];
    for (const l of w.legs) {
      const out = startWay(at, l);
      expect(out[0] * way[0] + out[1] * way[1]).toBeCloseTo(1, 6);
      if (l.bulge) expect(radius(Math.hypot(l.to[0] - at[0], l.to[1] - at[1]), l.bulge)).toBeGreaterThanOrEqual(3.25);
      way = endWay(at, l);
      at = l.to;
    }
    expect(at).toEqual(b);
    expect(way[0] * into[0] + way[1] * into[1]).toBeCloseTo(1, 6);
    expect(taken({ start: A, legs: w.legs.map((l, i) => ({ id: `l${i + 1}`, to: l.to, ...(l.bulge ? { bulge: l.bulge } : {}) })), closed: false, width: 6.5, height: 10 })).toBe(true);
  };
  it('arrives square from beside it, from ahead a step aside, and from behind it', () => {
    smooth([20, 20, 0], [0, 1]);
    smooth([30, 8, 0], [1, 0]);
    smooth([0, 20, 0], [-1, 0]);
    smooth([30, 20, 0], [0, -1]);
    smooth([20, 30, 0], [0, -1]);
  });
  it('says how far it has to be where it is too near, and that is enough; and that there is none straight behind it or on the diagonal', () => {
    const near = curveInto(A, [1, 0], [2, 2, 0], [0, 1], 6.5);
    if (!('needsFt' in near)) throw new Error('2 ft is too near');
    const far = near.needsFt * 1.001 / Math.SQRT2;
    smooth([far, far, 0], [0, 1]);
    expect(curveInto(A, [1, 0], [20, 0, 0], [-1, 0], 6.5)).toEqual({ needsFt: Infinity });
    // As far ahead as aside, facing back across: every first arc ends in the doorway itself, which leaves the second no room.
    expect(curveInto(A, [1, 0], [20, 20, 0], [0, -1], 6.5)).toEqual({ needsFt: Infinity });
  });
});
