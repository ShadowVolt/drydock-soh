// SPDX-License-Identifier: MIT
// The live symmetry switch without the DOM (renderer/model/symmetry-switch.ts): picks on the half the rebuild replaces
// mirrored onto the kept half, the plane's drawn rectangle, which half is kept when the halves differ, and what turning
// the switch on asks. Every expected index is found by position, never by assuming the welded view's order.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { EditSelection, topologyOf } from '../src/renderer/model/edit-selection';
import { axisLook, mirrorPick, PLANE_ALPHA, planeColour, planeQuad, switchOn, turnSymmetry } from '../src/renderer/model/symmetry-switch';
import { loopHost } from './helpers/loop-host';
import { VIEW_COLOURS } from '../src/renderer/theme';
import { TEXT } from '../src/shared/text';
import { partWords } from '../src/renderer/view/part-names';
import type { Topology } from '../src/shared/packed-topology';

type V3 = [number, number, number];

/** An n by m grid of unit quad faces on z = 0 from (x0, 0), facing +z. */
function grid(n: number, m: number, x0 = 0): api.Face[] {
  const vs: V3[] = [];
  for (let i = 0; i <= m; i++) for (let j = 0; j <= n; j++) vs.push([x0 + j, i, 0]);
  const polys: number[][] = [];
  for (let i = 0; i < m; i++) {
    for (let j = 0; j < n; j++) {
      const k = i * (n + 1) + j;
      polys.push([k, k + 1, k + n + 2, k + n + 1]);
    }
  }
  return api.mesh(vs, polys) as api.Face[];
}

const same = (p: readonly number[], q: readonly number[]): boolean => p.every((x, k) => Math.abs(x - q[k]!) < 1e-9);
const pointAt = (t: Topology, p: V3): number => {
  const i = t.points.findIndex((q) => same(q, p));
  if (i < 0) throw new Error(`no point at ${p}`);
  return i;
};
const edgeAt = (t: Topology, p: V3, q: V3): number => {
  const [i, j] = [pointAt(t, p), pointAt(t, q)];
  const e = t.edges.findIndex(([x, y]) => (x === i && y === j) || (x === j && y === i));
  if (e < 0) throw new Error(`no edge ${p} ${q}`);
  return e;
};
/** The face whose corners are all within [x0, x1] on x. */
const faceAt = (t: Topology, x0: number, x1: number): number => {
  const f = t.faces.findIndex((c) => c.every((i) => t.points[i]![0] >= x0 - 1e-9 && t.points[i]![0] <= x1 + 1e-9));
  if (f < 0) throw new Error(`no face in ${x0}..${x1}`);
  return f;
};
const mirrorX = (p: readonly number[]): V3 => [-p[0]!, p[1]!, p[2]!];

// A strip across x = 0 from x = -2 to 2, one row of four unit quads: symmetric about x = 0.
const symFaces = grid(4, 1, -2);
const symT = topologyOf(symFaces);
const leftCorner = pointAt(symT, [-2, 1, 0]);
const rightCorner = pointAt(symT, [2, 1, 0]);
const seamPoint = pointAt(symT, [0, 0, 0]);
const leftFace = faceAt(symT, -2, -1);
const rightFaceMirroringIt = faceAt(symT, 1, 2);

describe('mirrorPick', () => {
  it('a pick on the far half becomes its mirror on the kept half, and a seam pick stays', () => {
    const sym = { axis: 'x', at: 0, keep: 'positive' } as const;
    expect(symT.points[mirrorPick(symT, 'points', leftCorner, sym)]).toEqual(mirrorX(symT.points[leftCorner]!));
    expect(mirrorPick(symT, 'points', seamPoint, sym)).toBe(seamPoint); expect(mirrorPick(symT, 'points', rightCorner, sym)).toBe(rightCorner);
    expect(mirrorPick(symT, 'faces', leftFace, sym)).toBe(rightFaceMirroringIt);
  });

  it('of two kept points equally near the mirror, the first in grid-cell order wins, as before the shared lookup', () => {
    // The far point (-1, 0, 0) mirrors to (1, 0, 0). Two points sit 2^-8 ft either side of it, so equally near; the one
    // at 1 - 2^-8 is in the lower api.SNAP_FT cell but has the higher index. The app's old lookup scanned cells from low
    // to high and kept the first of equal distance, so it took that one.
    const s = 2 ** -8;
    const t = { points: [[-1, 0, 0], [1 + s, 0, 0], [1 - s, 0, 0]], edges: [], faces: [] } as unknown as Topology;
    expect(mirrorPick(t, 'points', 0, { axis: 'x', at: 0, keep: 'positive' })).toBe(2);
  });

  it('edges go to the edge between the mirrored ends; an edge on the seam stays; keep negative flips the halves', () => {
    const sym = { axis: 'x', at: 0, keep: 'positive' } as const;
    const left = edgeAt(symT, [-2, 0, 0], [-2, 1, 0]);
    expect(mirrorPick(symT, 'edges', left, sym)).toBe(edgeAt(symT, [2, 0, 0], [2, 1, 0]));
    const seam = edgeAt(symT, [0, 0, 0], [0, 1, 0]);
    expect(mirrorPick(symT, 'edges', seam, sym)).toBe(seam);
    // An edge from the seam out to the far half is on the far half.
    expect(mirrorPick(symT, 'edges', edgeAt(symT, [0, 0, 0], [-1, 0, 0]), sym)).toBe(edgeAt(symT, [0, 0, 0], [1, 0, 0]));
    const neg = { axis: 'x', at: 0, keep: 'negative' } as const;
    expect(mirrorPick(symT, 'points', rightCorner, neg)).toBe(leftCorner);
    expect(mirrorPick(symT, 'points', leftCorner, neg)).toBe(leftCorner);
  });

  it('a pick within api.SNAP_FT of the plane counts as on the seam, and a pick with no mirror stays as picked', () => {
    // The plane at x = -0.005: the points on x = 0 are within SNAP_FT of it, so they stay.
    expect(api.SNAP_FT).toBeGreaterThan(0.005);
    expect(mirrorPick(symT, 'points', seamPoint, { axis: 'x', at: -0.005, keep: 'positive' })).toBe(seamPoint);
    // A strip from x = -2 to 1: its corner at x = -2 has no mirror at x = 2.
    const lop = topologyOf(grid(3, 1, -2));
    const far = pointAt(lop, [-2, 0, 0]);
    expect(mirrorPick(lop, 'points', far, { axis: 'x', at: 0, keep: 'positive' })).toBe(far);
    expect(mirrorPick(lop, 'faces', faceAt(lop, -2, -1), { axis: 'x', at: 0, keep: 'positive' })).toBe(faceAt(lop, -2, -1));
    // The other axes: the strip is symmetric about y = 0.5 too.
    expect(mirrorPick(symT, 'points', pointAt(symT, [1, 0, 0]), { axis: 'y', at: 0.5, keep: 'positive' })).toBe(pointAt(symT, [1, 1, 0]));
  });

  it('through EditSelection, picks on the far half show on the kept half, each once', () => {
    const sym = { axis: 'x', at: 0, keep: 'positive' } as const;
    const s = new EditSelection(1, symT);
    s.setMirror((mode, i) => mirrorPick(symT, mode, i, sym));
    s.click(leftCorner, false);
    expect(s.picked).toEqual([rightCorner]);
    expect(s.active).toBe(rightCorner);
    // A box over both corners picks the kept one once.
    s.setMany([leftCorner, rightCorner], 'replace');
    expect(s.picked).toEqual([rightCorner]);
    // Off again: picks are taken as they come.
    s.setMirror(null);
    s.click(leftCorner, false);
    expect(s.picked).toEqual([leftCorner]);
  });
});

describe('planeQuad', () => {
  it('the plane covers the part\'s box on it', () => {
    expect(planeQuad({ min: [-2, -10, 0], max: [2, 10, 4] }, { axis: 'x', at: 0, keep: 'positive' })).toEqual([[0, -10.5, -0.1], [0, 10.5, -0.1], [0, 10.5, 4.1], [0, -10.5, 4.1]]);
  });

  it('a y or z plane spans the other two axes, at its own place', () => {
    const q = planeQuad({ min: [-2, -10, 0], max: [2, 10, 4] }, { axis: 'y', at: 3, keep: 'negative' });
    for (const c of q) expect(c[1]).toBe(3);
    expect(q.map((c) => [c[0], c[2]])).toEqual([[-2.1, -0.1], [2.1, -0.1], [2.1, 4.1], [-2.1, 4.1]]);
    const z = planeQuad({ min: [0, 0, 0], max: [20, 40, 4] }, { axis: 'z', at: 1, keep: 'positive' });
    expect(z.map((c) => c[2])).toEqual([1, 1, 1, 1]);
    expect(z[0]).toEqual([-0.5, -1, 1]);
  });

  it('is drawn in the axis colour at 12%, its outline at 60%', () => {
    expect(planeColour('x')).toBe(VIEW_COLOURS.axisX);
    expect(planeColour('y')).toBe(VIEW_COLOURS.axisY);
    expect(planeColour('z')).toBe(VIEW_COLOURS.axisZ);
    expect(PLANE_ALPHA).toEqual({ fill: 0.12, outline: 0.6 });
  });
});

describe('turning the switch on', () => {
  it('a symmetric part turns on at once; one whose halves differ asks first, naming both halves', () => {
    expect(switchOn(symFaces, 'x', 'Part 7')).toEqual({ sym: { axis: 'x', at: 0, keep: 'positive' }, ask: null });
    // A quad from x -2 to 1, taller at its -x end: it crosses x = 0, so its plane is there, and the -x side is bigger.
    const plan = switchOn(api.mesh([[-2, 0, 0], [1, 0, 0], [1, 1, 0], [-2, 2, 0]], [[0, 1, 2, 3]]) as api.Face[], 'x', 'Part 7');
    expect(plan.sym).toEqual({ axis: 'x', at: 0, keep: 'negative' });
    expect(plan.ask).toBe(TEXT.symmetry.halvesDiffer('Part 7', TEXT.ship.side('x', -1), TEXT.ship.side('x', 1)));
  });
});

describe('where the switch puts the plane', () => {
  it("a part off the centreline switches on about its own centre on the chosen axis; one on it gets 0", () => {
    // A strip from x 8 to 12: symmetric about x = 10, its own centre, so no question.
    expect(switchOn(grid(4, 1, 8), 'x', 'Part 3')).toEqual({ sym: { axis: 'x', at: 10, keep: 'positive' }, ask: null });
    // Its centre on y, the axis chosen: from 0 to 1.
    expect(switchOn(grid(4, 1, 8), 'y', 'Part 3').sym).toEqual({ axis: 'y', at: 0.5, keep: 'positive' });
    // On the centreline: 0, not a rounding of it.
    expect(switchOn(grid(4, 1, -2 + 1e-12), 'x', 'Part 3').sym.at).toBe(0);
  });

  it('a part across the centreline whose halves differ keeps the plane at 0, not at its box middle', () => {
    // A 12 ft wide hull on x = 0 with one -x corner pulled 1 ft out: its box runs from -7 to 6, its middle is -0.5.
    const d = api.applyEdits(api.newDesign('spacecraft', 'S'), [
      api.addPartOfType('Hull', { faces: api.box([-6, -2, -2], [6, 2, 2]) }),
      api.moveElements(1, { points: [[-6, -2, -2]] }, api.translation([-1, 0, 0])),
    ]).design;
    const plan = switchOn(api.facesOf(d, 1) as api.Face[], 'x', 'Part 1');
    expect(plan.sym).toEqual({ axis: 'x', at: 0, keep: 'negative' });
    expect(plan.ask).not.toBeNull();
  });
});

describe('the switch through the host', () => {
  const sym = { axis: 'x', at: 0, keep: 'positive' } as const;
  const bytesOf = (faces: api.Face[]): Uint8Array => api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'S'), api.addPartOfType('Hull', { faces })).design);
  const evenBytes = bytesOf(api.box([-2, -2, -2], [2, 2, 2]) as api.Face[]);
  // A box from x 1 to 5, wholly on the +x side, with one +x corner raised: its centre on x is 3, and it isn't
  // symmetric about it.
  const lopsided = api.applyEdits(api.newDesign('spacecraft', 'S'), [
    api.addPartOfType('Hull', { faces: api.box([1, -2, -2], [5, 2, 2]) }),
    api.moveElements(1, { points: [[5, 2, 2]] }, api.translation([0, 0, 1])),
  ]).design;
  const lopsidedBytes = api.saveDesign(lopsided);
  const lopSym = api.livePlaneFor(api.facesOf(lopsided, 1), 'x');
  const never = async (): Promise<number> => { throw new Error('asked'); };

  it('on a symmetric part it turns on at once, one step; off is one step too', async () => {
    const h = await loopHost(evenBytes);
    expect(await turnSymmetry(h, 1, 'x', never)).toBe('on');
    expect(h.companion.symmetry['1']).toEqual(sym);
    expect(await turnSymmetry(h, 1, null, never)).toBe('off');
    expect(h.companion.symmetry['1']).toBeUndefined();
    await h.undo(); expect(h.companion.symmetry['1']).toEqual(sym);
  });

  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('the question names the part once, as the status bar does', () => {
    expect(partWords(lopsided, api.EMPTY_COMPANION, 1)).toBe('Hull, starboard, middle');
  });

  it('on a part whose halves differ it asks; Cancel leaves it off, Turn on anyway leaves the shape, Make symmetric now is one step', async () => {
    const h = await loopHost(lopsidedBytes);
    const before = api.saveDesign(h.design);
    const asked: [string, string[]][] = [];
    const answer = (n: number) => async (message: string, buttons: string[]): Promise<number> => { asked.push([message, buttons]); return n; };
    expect(await turnSymmetry(h, 1, 'x', answer(2))).toBe('cancelled');
    const k = lopSym.keep === 'positive' ? 1 : -1;
    expect(asked[0]).toEqual([TEXT.symmetry.halvesDiffer(partWords(lopsided, api.EMPTY_COMPANION, 1)!, TEXT.ship.side('x', k), TEXT.ship.side('x', -k as 1 | -1)), [TEXT.symmetry.makeSymmetric, TEXT.symmetry.turnOnAnyway, TEXT.symmetry.cancel]]);
    expect(h.companion.symmetry['1']).toBeUndefined(); expect(h.undoLabel).toBeNull();
    expect(await turnSymmetry(h, 1, 'x', answer(1))).toBe('on');
    expect(h.companion.symmetry['1']).toEqual(lopSym); expect(api.saveDesign(h.design)).toEqual(before);
    await h.undo();
    expect(await turnSymmetry(h, 1, 'x', answer(0))).toBe('on');
    expect(h.companion.symmetry['1']).toEqual(lopSym); expect(h.undoLabel).toBe(TEXT.symmetry.makeSymmetricStep);
    // Made symmetric about its own centre, not about x = 0.
    expect(api.isMirrored(api.facesOf(h.design, 1) as api.Face[], lopSym)).toBe(true);
    await h.undo(); expect(h.companion.symmetry['1']).toBeUndefined(); expect(api.saveDesign(h.design)).toEqual(before);
  });

  it('Make symmetric now on a linked copy changes its mate in the same undo step, and both are kept symmetric', async () => {
    const h = await loopHost(lopsidedBytes);
    await h.edit('Duplicate linked', [api.duplicateLinked(1, api.translation([0, 20, 0]))]);
    const before = api.saveDesign(h.design);
    expect(await turnSymmetry(h, 1, 'x', async () => 0)).toBe('on');
    const mate = h.companion.symmetry['2'];
    expect(mate).toEqual(lopSym);
    expect(api.isMirrored(api.facesOf(h.design, 2) as api.Face[], mate!)).toBe(true);
    expect(h.undoLabel).toBe(TEXT.symmetry.makeSymmetricStep);
    await h.undo();
    expect(api.saveDesign(h.design)).toEqual(before);
    expect(h.companion.symmetry).toEqual({});
  });

  it('Make symmetric now on a centreline hull with one side pulled out keeps it on the centreline', async () => {
    // A 12 ft wide hull with one -x corner pulled 1 ft out: rebuilt about x = 0 from the -x half, it spans -7..7.
    const bumped = api.applyEdits(api.newDesign('spacecraft', 'S'), [
      api.addPartOfType('Hull', { faces: api.box([-6, -2, -2], [6, 2, 2]) }),
      api.moveElements(1, { points: [[-6, -2, -2]] }, api.translation([-1, 0, 0])),
    ]).design;
    const h = await loopHost(api.saveDesign(bumped));
    expect(await turnSymmetry(h, 1, 'x', async () => 0)).toBe('on');
    expect(h.companion.symmetry['1']).toEqual({ axis: 'x', at: 0, keep: 'negative' });
    const xs = (api.facesOf(h.design, 1) as api.Face[]).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos[0]!)));
    expect([Math.min(...xs), Math.max(...xs)]).toEqual([-7, 7]);
  });

  it('moving the part whole takes its plane along; undo brings it back', async () => {
    const h = await loopHost(evenBytes);
    expect(await turnSymmetry(h, 1, 'x', never)).toBe('on');
    await h.edit('Move', [api.transformParts([1], api.translation([20, 0, 0]))]);
    expect(h.companion.symmetry['1']).toEqual({ ...sym, at: 20 });
    // Turning it on again on the moved part finds it symmetric about its own centre: no question.
    expect(await turnSymmetry(h, 1, null, never)).toBe('off');
    expect(await turnSymmetry(h, 1, 'x', never)).toBe('on');
    expect(h.companion.symmetry['1']).toEqual({ ...sym, at: 20 });
    await h.undo(); await h.undo(); await h.undo();
    expect(h.companion.symmetry['1']).toEqual(sym);
  });

  it('a refusal reaches the status bar and changes nothing', async () => {
    const h = await loopHost(evenBytes);
    const said: [string, string?][] = [];
    expect(await turnSymmetry(h, 99, 'x', never, (t, k) => said.push([t, k]))).toBe('cancelled');
    expect(said).toEqual([[TEXT.symmetry.needsPart, 'problem']]);
    expect(h.undoLabel).toBeNull();
  });
});

describe('axisLook', () => {
  it('symmetry off: the chosen axis is chosen, the others nothing', () => {
    expect(axisLook(undefined, 'x', 'x')).toBe('chosen');
    expect(axisLook(undefined, 'x', 'y')).toBe(null);
    expect(axisLook(undefined, 'z', 'z')).toBe('chosen');
  });
  it('symmetry on: the live axis is on, whatever was chosen before', () => {
    const on: api.LiveSymmetry = { axis: 'y', at: 0, keep: 'positive' };
    expect(axisLook(on, 'x', 'y')).toBe('on');
    expect(axisLook(on, 'x', 'x')).toBe(null);
    expect(axisLook(on, 'y', 'z')).toBe(null);
  });
});
