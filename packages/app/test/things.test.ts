// SPDX-License-Identifier: MIT
// What a click takes (view/things.ts), what comes with a selection, and what Delete then takes out.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { deleteEdits } from '../src/renderer/view/context-menu';
import { Selection } from '../src/renderer/view/picking';
import { Things, wholeGroups } from '../src/renderer/view/things';
import { byPivot } from '../src/renderer/view/transform';

/** Hull 1 with a decal (2) on its top, a Mesh part (3) aside; hulls 4 and 5 side by side with one Mesh part of lines (6) over both.
 * Lines on an unmarked Mesh part are faces over the hull and nothing else: a box's bottom would lie on no hull. */
const lineOver = (x0: number, x1: number): api.Face[] => (api.box([x0, 1, 4], [x1, 2, 4.02]) as api.Face[]).filter((f) => f.tris.every((t) => t.every((c) => c.pos[2] > 4.01)));
const design = api.applyEdits(api.newDesign('spacecraft', 'Things'), [
  api.addPartOfType('Hull', { faces: api.box([-5, -5, 0], [5, 5, 4]) }),
  api.addPartOfType('Decal', { faces: api.box([-2, -2, 4], [2, 2, 4.02]) }),
  api.addPartOfType('Mesh', { faces: api.box([10, 0, 0], [12, 2, 2]) }),
  api.addPartOfType('Hull', { faces: api.box([20, 0, 0], [24, 4, 4]) }),
  api.addPartOfType('Hull', { faces: api.box([24, 0, 0], [28, 4, 4]) }),
  api.addPartOfType('Mesh', { faces: [...lineOver(22, 23), ...lineOver(25, 26)] }),
]).design;
const plain = api.EMPTY_COMPANION;
const grouped: api.Companion = { ...plain, groups: { 'group-1': { name: 'Nacelle', parts: [1, 3] } } };
const things = (companion: api.Companion): Things => new Things(() => ({ design, companion }));

describe('what a click takes', () => {
  it("panel lines are their hull's thing, one thing is listed once, and a double click takes the lines alone", () => {
    const t = things(plain);
    expect(t.at(2)).toEqual({ ids: [1], group: null });
    expect(t.all([2, 3, 1])).toEqual([3, 1]);
    expect(t.under([2, 1, 3]).map((x) => x.ids)).toEqual([[1], [3]]);
    expect(t.into(t.at(1), 2)).toEqual({ ids: [2], alone: true });
    expect(t.into(t.at(3), 3)).toBeNull();
  });

  it('user collections do not lock 3D clicks together; clicking a part selects only that part', () => {
    const t = things(grouped);
    const hit = t.at(1);
    expect(hit).toEqual({ ids: [1], group: null });
    expect(t.all([1, 3])).toEqual([1, 3]);
    expect(t.under([1, 3]).map((x) => x.ids)).toEqual([[1], [3]]);
    // Hull 1 carries decal 2, so double-clicking takes Hull 1 alone; Mesh 3 has nothing attached.
    expect(t.into(hit, 1)).toEqual({ ids: [1], alone: true });
    expect(t.into(t.at(3), 3)).toBeNull();
    expect(t.out()).toBeNull();
    expect(t.within).toBeNull();
  });

  it('lines over two hulls go with neither alone, and with one once the other is out of the way', () => {
    const t = things(plain);
    expect(t.linesOf([4])).toEqual([]);
    expect(t.linesOf([4, 5])).toEqual([6]);
    expect(t.linesOf([4], new Set([5]))).toEqual([6]);
  });
});

describe('parts that turn about middles of their own', () => {
  it('what lies on one of them goes with it, in the same edit', () => {
    expect([...things(plain).leads([1, 2, 3])]).toEqual([[2, 1]]);
    expect([...things(plain).leads([2, 3])]).toEqual([]);
    const [at, other]: api.Vec3[] = [[0, 0, 2], [11, 1, 1]];
    expect(byPivot([1, 2, 3], new Map([[1, at!], [2, at!], [3, other!]]), [0, 0, 0])).toEqual([[at, [1, 2]], [other, [3]]]);
  });
});

describe('a selection and Delete', () => {
  const picked = (): Selection => {
    const s = new Selection();
    s.bringing(things(plain));
    s.click(1);
    return s;
  };

  it('brings the lines along, but leaves them out of a move and of a part taken alone', () => {
    const s = picked();
    expect([s.ids, s.along, s.whole, s.moving]).toEqual([[1], [2], [2, 1], [1]]);
    s.set([2], true);
    expect(s.along).toEqual([]);
  });

  it('deletes the lines with their hull, and takes only the faces on it from lines another hull keeps', () => {
    expect(deleteEdits(design, plain, picked())).toEqual([api.deletePart(2), api.deletePart(1)]);
    const s = picked();
    s.click(4);
    const edits = deleteEdits(design, plain, s);
    expect(edits.map((e) => e.op)).toEqual(['deleteElements', 'deletePart']);
  });
});

describe('hidden and locked parts', () => {
  /** A Things with parts `off` set aside, and a Selection it brings to. */
  const aside = (companion: api.Companion, off: readonly number[]): { t: Things; s: Selection } => {
    const t = things(companion);
    t.keepOut(() => new Set(off));
    const s = new Selection();
    s.bringing(t);
    return { t, s };
  };

  it('a 3D click on a member ignores hidden siblings while wholeGroups still tracks collection membership', () => {
    const three: api.Companion = { ...plain, groups: { 'group-1': { name: 'Nacelle', parts: [1, 3, 4] } } };
    const { t, s } = aside(three, [3]);
    expect(t.at(1)).toEqual({ ids: [1], group: null });
    expect(t.all([4, 1])).toEqual([4, 1]);
    s.set([4, 1]);
    expect(s.moving).toEqual([4, 1]);
    expect(wholeGroups(three.groups!, s.ids, t.off())).toEqual(['group-1']);
    expect(t.leftOfGroups(s.ids, 'changed')).toContain('Nacelle');
    expect(t.leftOfGroups([1], 'changed')).toBeNull();
  });

  it('lines of a locked hull are taken alone, and a locked line comes along with nothing', () => {
    expect(aside(plain, [1]).t.at(2)).toEqual({ ids: [2], group: null });
    expect(aside(plain, [1]).t.all([2])).toEqual([2]);
    const { s } = aside(plain, [2]);
    s.click(1);
    expect([s.along, s.whole, s.moving]).toEqual([[], [1], [1]]);
    // Delete leaves it too, and the faces of a locked part over two hulls.
    expect(deleteEdits(design, plain, s)).toEqual([api.deletePart(1)]);
    const both = aside(plain, [6]).s;
    both.click(4);
    expect(deleteEdits(design, plain, both)).toEqual([api.deletePart(4)]);
  });
});
