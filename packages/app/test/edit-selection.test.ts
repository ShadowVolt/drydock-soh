// SPDX-License-Identifier: MIT
// Edit-mode selection without the DOM (renderer/model/edit-selection.ts): the select modes and Blender's conversions
// between them, Shift-click with an active element, loops, Select Similar through core's similarFaces, the selector the
// core edits take, carrying a pick across a change to the part, and picking the nearest element or a box of them.
// Every expected index is found by position (pointAt, edgeIndex, faceAt), never by assuming the welded view's order.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { Welded } from '../src/shared/packed-topology';
import { adoptTopology, EditSelection, inBox, nearestElement, topologyOf } from '../src/renderer/model/edit-selection';
import { TEXT } from '../src/shared/text';
import type { Topology } from '../src/shared/packed-topology';

type V3 = [number, number, number];

/** An n by m grid of unit quad faces on z = 0, facing +z: face i * n + j is the one at column j, row i. */
function grid(n: number, m: number): api.Face[] {
  const vs: V3[] = [];
  for (let i = 0; i <= m; i++) for (let j = 0; j <= n; j++) vs.push([j, i, 0]);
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
/** The index of the welded point at `p`. */
const pointAt = (t: Welded, p: V3): number => {
  const i = t.points.findIndex((q) => same(q, p));
  if (i < 0) throw new Error(`no point at ${p}`);
  return i;
};
/** The index of the edge between welded points i and j. */
const edgeIndex = (t: Welded, i: number, j: number): number => {
  const e = t.edges.findIndex(([x, y]) => (x === i && y === j) || (x === j && y === i));
  if (e < 0) throw new Error(`no edge ${i}-${j}`);
  return e;
};
const edgeRefOf = (t: Welded, i: number, j: number) => ({ a: [...t.points[i]!] as V3, b: [...t.points[j]!] as V3 });
const centre = (t: Welded, f: number): V3 => {
  const c = t.faces[f]!;
  return [0, 1, 2].map((k) => c.reduce((s, i) => s + t.points[i]![k]!, 0) / c.length) as V3;
};
/** The face whose centre is at `p`. */
const faceAt = (t: Welded, p: V3): number => {
  const f = t.faces.findIndex((_, i) => same(centre(t, i), p));
  if (f < 0) throw new Error(`no face at ${p}`);
  return f;
};
/** `faces` without every face that has a corner at `p`. */
const withoutPoint = (faces: readonly api.Face[], p: readonly number[]): api.Face[] =>
  faces.filter((f) => !f.tris.some((tri) => tri.some((v) => same(v.pos, p))));

/** Top-down, 100 px a foot. */
const project = (p: api.Vec3): readonly [number, number] => [p[0] * 100, p[1] * 100];
/** From the side (looking along x), 100 px a foot. */
const projectSide = (p: api.Vec3): readonly [number, number] => [p[1] * 100, -p[2] * 100];

// A three-section loft whose sides between sections 0 and 1 bend, so each is stored as two tri faces that pair as one
// quad (as core's hull-elements test builds it).
const ellipse = (n: number, a: number, b: number): [number, number][] =>
  Array.from({ length: n }, (_, i) => [a * Math.cos((2 * Math.PI * i) / n), b * Math.sin((2 * Math.PI * i) / n)]);
const tw = (10 * Math.PI) / 180;
const turned = { u: [Math.sin(tw), 0, Math.cos(tw)] as V3, v: [Math.cos(tw), 0, -Math.sin(tw)] as V3 };
const R = ellipse(16, 1.5, 1.5);
const loft = api.sectionLoft({
  frames: [
    { origin: [0, 0, 0], u: [0, 0, 1], v: [1, 0, 0], profile: R },
    { origin: [0, 6, 0], ...turned, profile: R },
    { origin: [0, 10, 0], ...turned, profile: ellipse(16, 1, 1) },
  ],
}) as api.Face[];
/** A screen box round face i of `t` and the face it pairs with. */
const boxAround = (t: Topology, i: number): [number, number, number, number] => {
  const ps = [...t.faces[i]!, ...t.faces[mates(t)[i]!]!].map((k) => projectSide(t.points[k]!));
  const xs = ps.map((p) => p[0]);
  const ys = ps.map((p) => p[1]);
  return [Math.min(...xs) - 1, Math.min(...ys) - 1, Math.max(...xs) + 1, Math.max(...ys) + 1];
};

const colour = (a: number, r: number, g: number, b: number) => ({ spec: 1, a: Math.round(a * 65535), r, g, b, pad: 0 });
/** A 3 by 2 grid with faces 0 and 4 red at alpha 0.5, face 1 red at alpha 1, the rest unpainted. */
const painted = ((): api.Face[] => {
  const d = api.applyEdits(api.newDesign('spacecraft', 'Edit selection test'), [
    api.addPartOfType('Mesh', { faces: grid(3, 2) }),
    api.setFaceAttributes(1, [0, 4], { paint: colour(0.5, 65535, 0, 0) }),
    api.setFaceAttributes(1, [1], { paint: colour(1, 65535, 0, 0) }),
  ]).design;
  return api.facesOf(d, 1) as api.Face[];
})();

const t = topologyOf(grid(3, 2));

/** For each stored face, the other one of its face, or null. */
const mates = (t: Topology): (number | null)[] => t.face.map((n, i) => {
  const o = t.face.findIndex((m, j) => m === n && j !== i);
  return o < 0 ? null : o;
});

/** A welded view as the worker's, apart from topologyOf's cache. */
const sent = (faces: api.Face[]): Topology => topologyOf([...faces]);

describe('EditSelection', () => {
  it('switching up keeps only whole elements; switching down gives every corner', () => {
    const [a, b, c] = [pointAt(t, [0, 0, 0]), pointAt(t, [1, 0, 0]), pointAt(t, [2, 1, 0])]; // a-b is an edge; c touches neither
    const s = new EditSelection(1, t);
    expect(s.mode).toBe('points');
    s.setMany([a, b, c], 'replace');
    s.setMode('edges');
    expect(s.picked).toEqual([edgeIndex(t, a, b)]);
    s.setMode('faces');
    expect(s.picked).toEqual([]);
    s.setMode('points');
    s.setMode('faces');
    s.setMany([0], 'replace');
    s.setMode('points');
    expect(s.picked.length).toBe(4);
    expect([...s.picked].sort((x, y) => x - y)).toEqual([...t.faces[0]!].sort((x, y) => x - y));
  });

  it('switching from faces to edges gives the faces\' edges, and back keeps the faces they close', () => {
    const s = new EditSelection(1, t, 'faces');
    const [f, g] = [faceAt(t, [0.5, 0.5, 0]), faceAt(t, [1.5, 0.5, 0])];
    s.setMany([f, g], 'replace');
    s.setMode('edges');
    expect(s.picked.length).toBe(7); // two neighbouring quads share one edge
    s.setMode('faces');
    expect([...s.picked].sort((x, y) => x - y)).toEqual([f, g].sort((x, y) => x - y));
  });

  it('shift-click as in Blender: a picked, inactive one becomes active and last; only the active one is removed', () => {
    const s = new EditSelection(1, t);
    s.click(5, false);
    s.click(2, true);
    s.click(7, true);
    expect(s.picked).toEqual([5, 2, 7]);
    expect(s.active).toBe(7);
    s.click(2, true);
    expect(s.picked).toEqual([5, 7, 2]);
    expect(s.active).toBe(2);
    s.click(2, true);
    expect(s.picked).toEqual([5, 7]);
    expect(s.active).toBe(7);
    expect(s.elements()).toEqual({ points: [t.points[5], t.points[7]] });
    expect(s.pointIndices()).toEqual([5, 7]);
    s.click(null, false);
    expect(s.picked).toEqual([]);
    expect(s.active).toBeNull();
    expect(s.elements()).toBeNull();
  });

  it('the pick order is known only for picks made one by one with clicks', () => {
    const s = new EditSelection(1, t);
    expect(s.orderKnown).toBe(false); // nothing picked
    s.click(5, false);
    s.click(2, true);
    s.click(7, true);
    expect(s.orderKnown).toBe(true);
    expect(s.elements()).toEqual({ points: [t.points[5], t.points[2], t.points[7]] });
    // Taking clicked points away with a box leaves the rest in click order.
    s.setMany([2], 'remove');
    expect(s.orderKnown).toBe(true);
    expect(s.active).toBe(7);
    // Adding with a box keeps the active point (Blender keeps its history) but the added ones have no order.
    s.setMany([0, 1], 'add');
    expect(s.orderKnown).toBe(false);
    expect(s.active).toBe(7);
    // Shift-click on the active point: the active one becomes the last one clicked, never a boxed one.
    s.click(7, true);
    expect(s.active).toBe(5);
    s.click(7, true);
    s.setMany([0, 1], 'remove');
    expect(s.orderKnown).toBe(true);
  });

  it('a box with replace, a mode switch, a loop, all and invert leave no pick order and no made-up active element', () => {
    const s = new EditSelection(1, t);
    s.click(5, false);
    s.setMany([0, 1, 2], 'replace');
    expect([s.orderKnown, s.active]).toEqual([false, null]);
    s.click(5, false);
    s.click(6, true);
    s.all();
    expect(s.orderKnown).toBe(false);
    s.click(5, false);
    s.click(6, true);
    s.invert();
    expect([s.orderKnown, s.active]).toEqual([false, null]);
    s.click(5, false);
    s.click(6, true);
    s.setMode('edges');
    expect([s.orderKnown, s.active]).toEqual([false, null]);
    s.setMode('points');
    expect([s.orderKnown, s.active]).toEqual([false, null]);
    const [p, q] = [pointAt(t, [1, 0, 0]), pointAt(t, [1, 1, 0])];
    const e = new EditSelection(1, t, 'edges');
    e.click(0, false);
    e.loop(edgeIndex(t, p, q), false);
    expect(e.orderKnown).toBe(false);
    expect(e.active).toBe(edgeIndex(t, p, q)); // Blender makes the clicked edge active in edges mode
    const f = new EditSelection(1, t, 'faces');
    f.click(0, false);
    f.loop(edgeIndex(t, p, q), false);
    expect(f.orderKnown).toBe(false);
    expect(f.active).toBeNull(); // a replacing loop doesn't keep the old active face
  });

  it('carryTo keeps the click order', () => {
    const s = new EditSelection(1, t);
    const [a, b] = [pointAt(t, [3, 2, 0]), pointAt(t, [0, 2, 0])];
    s.click(a, false);
    s.click(b, true);
    const next = topologyOf([...grid(3, 2)].reverse());
    s.carryTo(next);
    expect(s.orderKnown).toBe(true);
    expect(s.elements()).toEqual({ points: [[3, 2, 0], [0, 2, 0]] });
    expect(s.active).toBe(pointAt(next, [0, 2, 0]));
  });

  it('the selector for each mode is what the core edits take', () => {
    const s = new EditSelection(1, t, 'faces');
    s.setMany([2, 0], 'replace');
    expect(s.elements()).toEqual({ faces: [0, 2] });
    const e = new EditSelection(1, t, 'edges');
    e.click(3, false);
    expect(e.elements()).toEqual({ edges: [{ a: t.points[t.edges[3]![0]], b: t.points[t.edges[3]![1]] }] });
  });

  it('a loop in faces mode takes the face loop, in edges mode the edge loop', () => {
    const [p, q] = [pointAt(t, [1, 0, 0]), pointAt(t, [1, 1, 0])];
    const f = new EditSelection(1, t, 'faces');
    expect(f.loop(edgeIndex(t, p, q), false)).toBe(true);
    expect(f.picked).toEqual(api.faceLoop(grid(3, 2), edgeRefOf(t, p, q)));
    const e = new EditSelection(1, t, 'edges');
    e.loop(edgeIndex(t, p, q), false);
    expect(e.picked.length).toBe(api.edgeLoop(grid(3, 2), edgeRefOf(t, p, q)).length);
    expect(e.picked).toContain(edgeIndex(t, pointAt(t, [1, 1, 0]), pointAt(t, [1, 2, 0])));
    const v = new EditSelection(1, t, 'points');
    v.loop(edgeIndex(t, p, q), false);
    expect([...v.picked].sort((x, y) => x - y)).toEqual([p, q, pointAt(t, [1, 2, 0])].sort((x, y) => x - y));
  });

  it('a loop with no faces to cross leaves the selection as it was and says so', () => {
    // Two triangles meeting at one edge, neither a quad: no face loop runs through that edge.
    const tris = api.mesh(
      [
        [0, 0, 0],
        [1, 0, 0],
        [0, 1, 0],
        [1, 1, 1],
      ],
      [
        [0, 1, 2],
        [1, 3, 2],
      ],
    ) as api.Face[];
    const tt = topologyOf(tris);
    const f = new EditSelection(1, tt, 'faces');
    f.click(0, false);
    let told = 0;
    f.onChange(() => told++);
    expect(f.loop(edgeIndex(tt, pointAt(tt, [1, 0, 0]), pointAt(tt, [0, 1, 0])), false)).toBe(false);
    expect(f.picked).toEqual([0]);
    expect(told).toBe(0);
    expect(TEXT.model.noLoop.length).toBeGreaterThan(0); // the words the page says for it
  });

  it('pointIndices gives each corner of the picked edges or faces once', () => {
    const f = new EditSelection(1, t, 'faces');
    f.setMany([faceAt(t, [0.5, 0.5, 0]), faceAt(t, [1.5, 0.5, 0])], 'replace'); // two neighbouring quads share two corners
    expect(f.pointIndices().length).toBe(6);
    expect(f.pivot()).toEqual([1, 0.5, 0]);
  });

  it("activeCenter: the active point, an edge's middle, a face's mean corner; null with none active", () => {
    const p = new EditSelection(1, t, 'points');
    expect(p.activeCenter()).toBeNull();
    p.click(pointAt(t, [2, 1, 0]), false);
    expect(p.activeCenter()).toEqual([2, 1, 0]);
    const e = new EditSelection(1, t, 'edges');
    e.click(edgeIndex(t, pointAt(t, [0, 0, 0]), pointAt(t, [1, 0, 0])), false);
    expect(e.activeCenter()).toEqual([0.5, 0, 0]);
    const f = new EditSelection(1, t, 'faces');
    f.setMany([faceAt(t, [0.5, 0.5, 0])], 'replace');
    expect(f.activeCenter()).toBeNull();
    f.click(faceAt(t, [1.5, 0.5, 0]), true);
    expect(f.activeCenter()).toEqual([1.5, 0.5, 0]);
  });

  it("the pivot is the picked points' median point (their mean), Blender's default, not their box's centre", () => {
    const p = new EditSelection(1, t, 'points');
    // Three corners along y = 0 and one at (0, 1): the box's centre would be (1.5, 0.5, 0).
    p.setMany([pointAt(t, [0, 0, 0]), pointAt(t, [1, 0, 0]), pointAt(t, [3, 0, 0]), pointAt(t, [0, 1, 0])], 'replace');
    expect(p.pivot()).toEqual([1, 0.25, 0]);
  });

  it('in faces mode a face paired with another as one quad is picked with it', () => {
    const lt = topologyOf(loft);
    const i = mates(lt).findIndex((x) => x !== null);
    expect(i).toBeGreaterThanOrEqual(0);
    const f = new EditSelection(1, lt, 'faces');
    f.click(i, false);
    expect([...f.picked].sort()).toEqual([i, mates(lt)[i]!].sort());
    expect(inBox('faces', lt, boxAround(lt, i), projectSide, () => true)).toEqual(expect.arrayContaining([i, mates(lt)[i]!]));
    f.click(mates(lt)[i]!, true); // the pair is one face to the user, and it is the active one
    expect(f.picked).toEqual([]);
    f.setMany([mates(lt)[i]!], 'add');
    expect([...f.picked].sort()).toEqual([i, mates(lt)[i]!].sort());
    // A Shift-click on a picked, inactive pair moves both halves to the end and makes the clicked half active.
    const j = mates(lt).findIndex((x, k) => x !== null && k !== i && k !== mates(lt)[i]);
    f.click(i, false);
    f.click(j, true);
    f.click(mates(lt)[i]!, true);
    expect(f.picked.slice(0, 2).sort()).toEqual([j, mates(lt)[j]!].sort());
    expect(f.picked.slice(2).sort()).toEqual([i, mates(lt)[i]!].sort());
    expect(f.active).toBe(mates(lt)[i]);
  });

  it('carryTo keeps points by position and drops what is gone', () => {
    const s = new EditSelection(1, t);
    s.setMany([0, 5], 'replace');
    s.carryTo(topologyOf(withoutPoint(grid(3, 2), t.points[5]!)));
    expect(s.elements()).toEqual({ points: [t.points[0]] });
  });

  it('carryTo takes the lowest-index point within api.FUZZ, not the nearest, as core welds', () => {
    // Oracle: the new part has two points 1.5 FUZZ apart on x at y = 5 (too far to weld), the farther one first. The
    // picked point at 0.8 FUZZ is within FUZZ of both and nearer the second; the weld's rule gives the first.
    const F = api.FUZZ;
    const tri = (a: V3, b: V3, c: V3): api.Face[] => api.mesh([a, b, c], [[0, 1, 2]]) as api.Face[];
    const old = topologyOf(tri([0.8 * F, 5, 0], [-1, 4, 0], [-1, 6, 0]));
    const next = topologyOf([...tri([0, 5, 0], [-1, 4, 0], [-1, 6, 0]), ...tri([1.5 * F, 5, 0], [2, 6, 0], [2, 4, 0])]);
    const first = next.points.findIndex((p) => p[0] === 0 && p[1] === 5);
    const nearer = next.points.findIndex((p) => p[0] === 1.5 * F && p[1] === 5);
    expect(first).toBeGreaterThanOrEqual(0);
    expect(nearer).toBeGreaterThan(first);
    const s = new EditSelection(1, old);
    s.click(old.points.findIndex((p) => p[1] === 5), false);
    s.carryTo(next);
    expect(s.elements()).toEqual({ points: [next.points[first]] });
  });

  it('restore picks again what still exists, by position', () => {
    const s = new EditSelection(1, t);
    s.setMany([pointAt(t, [0, 0, 0]), pointAt(t, [2, 0, 0])], 'replace');
    const snap = s.snapshot();
    expect(snap).toEqual({ mode: 'points', points: [[0, 0, 0], [2, 0, 0]], edges: [], faces: [] });
    // A new topology where [2, 0, 0] is gone (merged to [1, 0, 0]), on a selection in faces mode.
    const next = topologyOf(withoutPoint(grid(3, 2), [2, 0, 0]));
    const r = new EditSelection(1, next, 'faces');
    r.restore(snap);
    expect(r.mode).toBe('points');
    expect(r.pointIndices()).toEqual([pointAt(next, [0, 0, 0])]);
    // Within api.FUZZ counts as the same place.
    r.restore({ mode: 'points', points: [[0.5 * api.FUZZ, 0, 0]], edges: [], faces: [] });
    expect(r.pointIndices()).toEqual([pointAt(next, [0, 0, 0])]);
    // A snapshot in faces mode restores faces mode and its faces; one in edges mode its edges.
    const f = new EditSelection(1, t, 'faces');
    const keep = faceAt(t, [0.5, 1.5, 0]);
    f.setMany([keep], 'replace');
    const fs = f.snapshot();
    expect(fs.mode).toBe('faces');
    const back = new EditSelection(1, t);
    back.restore(fs);
    expect(back.mode).toBe('faces');
    expect(back.picked).toEqual([keep]);
    const e = new EditSelection(1, t, 'edges');
    const edge = edgeIndex(t, pointAt(t, [0, 0, 0]), pointAt(t, [1, 0, 0]));
    e.setMany([edge], 'replace');
    const es = e.snapshot();
    expect(es.edges).toEqual([[[0, 0, 0], [1, 0, 0]]]);
    back.restore(es);
    expect(back.mode).toBe('edges');
    expect(back.picked).toEqual([edge]);
  });

  it('carryTo keeps faces whose corners all still exist, under their new index', () => {
    const f = new EditSelection(1, t, 'faces');
    const keep = faceAt(t, [0.5, 1.5, 0]);
    const lost = faceAt(t, [2.5, 0.5, 0]);
    f.setMany([keep, lost], 'replace');
    const next = topologyOf(withoutPoint(grid(3, 2), [3, 0, 0]).reverse());
    f.carryTo(next);
    expect(f.picked).toEqual([faceAt(next, [0.5, 1.5, 0])]);
  });

  it("a welded view the worker sent is taken as the faces' own, and one that does not fit them is refused (review I-5)", () => {
    const faces = api.box([0, 0, 0], [2, 3, 4]) as api.Face[];
    const t = sent(faces);
    expect(adoptTopology(faces, t)).toBe(true);
    expect(topologyOf(faces)).toBe(t);
    const s = new EditSelection(1, topologyOf(faces), 'edges');
    expect(s.loop(0, false)).toBe(true); // the faces are known to the loop, as for one topologyOf made
    // Another part's view, or one with a face fewer, is not these faces' view: topologyOf welds them itself.
    const other = api.box([0, 0, 0], [1, 1, 1]) as api.Face[];
    expect(adoptTopology(other, sent(api.mesh([[0, 0, 0], [1, 0, 0], [1, 1, 0]], [[0, 1, 2]]) as api.Face[]))).toBe(false);
    const fewer = { ...t, faces: t.faces.slice(1), corners: t.corners.slice(1), face: t.face.slice(1) };
    expect(adoptTopology(other, fewer)).toBe(false);
    expect(topologyOf(other)).toEqual(sent(other));
  });

  it('a welded view of the same shape from before a move is refused: every corner must sit on its point (Task 10 review m-1)', () => {
    // The same box 1 ft over: the same counts, faces and corners, only the places differ.
    const was = api.box([0, 0, 0], [2, 3, 4]) as api.Face[];
    const now = api.box([1, 0, 0], [3, 3, 4]) as api.Face[];
    const old = sent(was);
    expect(old.points.length).toBe(sent(now).points.length);
    expect(adoptTopology(now, old)).toBe(false);
    const t = topologyOf(now);
    expect(t).not.toBe(old);
    expect(t.points.some((p) => p[0] === 3)).toBe(true);
  });

  it('a topology not made by topologyOf is refused at once, not at the next loop', () => {
    const foreign = sent(grid(2, 2));
    const unknown = { ...foreign };
    expect(() => new EditSelection(1, unknown)).toThrow(/topologyOf/);
    const s = new EditSelection(1, t);
    expect(() => s.carryTo(unknown)).toThrow(/topologyOf/);
  });

  it('switching up from points needs every corner of a face, and a paired face needs its partner whole too', () => {
    const f = faceAt(t, [0.5, 0.5, 0]);
    const s = new EditSelection(1, t);
    s.setMany([pointAt(t, [0, 0, 0]), pointAt(t, [1, 0, 0]), pointAt(t, [1, 1, 0])], 'replace');
    s.setMode('faces');
    expect(s.picked).toEqual([]);
    s.setMode('points');
    s.setMany([pointAt(t, [0, 0, 0]), pointAt(t, [1, 0, 0]), pointAt(t, [1, 1, 0]), pointAt(t, [0, 1, 0])], 'replace');
    s.setMode('faces');
    expect(s.picked).toEqual([f]);
    const lt = topologyOf(loft);
    const i = mates(lt).findIndex((x) => x !== null);
    const half = new EditSelection(1, lt);
    half.setMany([...lt.faces[i]!], 'replace'); // one half's three corners; its partner's fourth isn't picked
    half.setMode('faces');
    expect(half.picked).toEqual([]);
  });

  it("elementsAs reads the pick in another mode as Blender converts it: a paired quad's four corners give its four sides and both its faces", () => {
    const lt = topologyOf(loft);
    const i = mates(lt).findIndex((x) => x !== null);
    const j = mates(lt)[i]!;
    const corners = [...new Set([...lt.faces[i]!, ...lt.faces[j]!])];
    expect(corners.length).toBe(4);
    const s = new EditSelection(1, lt);
    s.setMany(corners, 'replace');
    expect(s.elementsAs('points')).toEqual(s.elements());
    // Its four outline edges, never the diagonal between the two tri faces.
    const edges = s.elementsAs('edges') as { edges: { a: api.Vec3; b: api.Vec3 }[] };
    expect(edges.edges.length).toBe(4);
    const key = (e: { a: api.Vec3; b: api.Vec3 }): string => [pointAt(lt, e.a as V3), pointAt(lt, e.b as V3)].sort((x, y) => x - y).join(',');
    const outline = lt.edges.flatMap(([x, y], e) => (corners.includes(x) && corners.includes(y) ? [e] : []));
    expect(edges.edges.map(key).sort()).toEqual(outline.map((e) => [...lt.edges[e]!].sort((x, y) => x - y).join(',')).sort());
    expect(s.elementsAs('faces')).toEqual({ faces: [i, j].sort((x, y) => x - y) });
    // In the pick's own mode it is the pick itself.
    const f = new EditSelection(1, lt, 'faces');
    f.setMany([i], 'replace');
    expect(f.elementsAs('faces')).toEqual(f.elements());
    expect((f.elementsAs('points') as { points: api.Vec3[] }).points.length).toBe(4);
    expect((f.elementsAs('edges') as { edges: unknown[] }).edges.length).toBe(4);
  });

  it('elementsAs gives null when the conversion leaves nothing, and when nothing is picked', () => {
    const s = new EditSelection(1, t);
    expect(s.elementsAs('faces')).toBeNull();
    s.setMany([pointAt(t, [0, 0, 0]), pointAt(t, [2, 1, 0])], 'replace'); // two points with no edge between them
    expect(s.elementsAs('edges')).toBeNull();
    expect(s.elementsAs('faces')).toBeNull();
    // Faces from edges need every side picked, as switching to faces does: two opposite sides of a quad give no face.
    const e = new EditSelection(1, t, 'edges');
    e.setMany([edgeIndex(t, pointAt(t, [0, 0, 0]), pointAt(t, [1, 0, 0])), edgeIndex(t, pointAt(t, [0, 1, 0]), pointAt(t, [1, 1, 0]))], 'replace');
    expect(e.elementsAs('faces')).toBeNull();
    expect((e.elementsAs('points') as { points: unknown[] }).points.length).toBe(4);
  });

  it('a box round one half of a paired face takes both halves', () => {
    const lt = topologyOf(loft);
    const i = mates(lt).findIndex((x) => x !== null);
    const c = projectSide(centre(lt, i));
    const box: [number, number, number, number] = [c[0] - 0.5, c[1] - 0.5, c[0] + 0.5, c[1] + 0.5];
    expect(inBox('faces', lt, box, projectSide, () => true).sort((a, b) => a - b)).toEqual([i, mates(lt)[i]!].sort((a, b) => a - b));
  });

  it('a face with a hidden corner is not boxed, and an edge with a hidden end is not hovered', () => {
    const hidden = pointAt(t, [0, 0, 0]);
    expect(inBox('faces', t, [-1, -1, 101, 101], project, (p) => p !== hidden)).toEqual([]);
    expect(nearestElement('edges', t, [150, 4], project, null, (p) => p !== pointAt(t, [2, 0, 0]))).toBeNull();
  });

  it("with the drawn faces' test, a box takes the faces with any drawn pixel in it, Blender's rule", () => {
    const f = faceAt(t, [0.5, 0.5, 0]);
    // No face centre lies in this box; the view's buffer says face f shows a pixel in it.
    expect(inBox('faces', t, [-1, -1, 40, 40], project, () => true)).toEqual([]);
    expect(inBox('faces', t, [-1, -1, 40, 40], project, () => true, (g) => g === f)).toEqual([f]);
  });

  it('the pickers test the distance or the box before asking what is visible', () => {
    let asked = 0;
    const visible = (): boolean => (asked++, true);
    nearestElement('points', t, [104, 3], project, null, visible);
    expect(asked).toBe(1);
    asked = 0;
    nearestElement('edges', t, [150, 4], project, null, visible);
    expect(asked).toBe(2);
    asked = 0;
    inBox('points', t, [-1, -1, 101, 101], project, visible);
    expect(asked).toBe(4);
    asked = 0;
    inBox('faces', t, [-1, -1, 101, 101], project, visible);
    expect(asked).toBe(4);
  });

  it('a loop makes the end, edge or face nearest the pointer active, and Shift+Alt on a picked edge takes the loop away', () => {
    const [p, q] = [pointAt(t, [1, 0, 0]), pointAt(t, [1, 1, 0])];
    const e = edgeIndex(t, p, q);
    const v = new EditSelection(1, t);
    v.loop(e, false, [1, 0.9, 0]);
    expect(v.active).toBe(q);
    v.loop(e, false, [1, 0.1, 0]);
    expect(v.active).toBe(p);
    expect(v.loop(e, true, [1, 0.1, 0])).toBe(true); // both ends picked: the loop goes
    expect(v.picked).toEqual([]);
    const ed = new EditSelection(1, t, 'edges');
    ed.click(0, false);
    ed.loop(e, true);
    expect(ed.picked).toContain(e);
    ed.loop(e, true);
    expect(ed.picked).toEqual([0]);
    const f = new EditSelection(1, t, 'faces');
    f.loop(e, false, [0.6, 0.5, 0]);
    expect(f.active).toBe(faceAt(t, [0.5, 0.5, 0]));
    f.loop(e, false, [1.4, 0.5, 0]);
    expect(f.active).toBe(faceAt(t, [1.5, 0.5, 0]));
    f.loop(e, true);
    expect(f.picked).toEqual([]);
  });

  it('carryTo keeps a bent quad that is flattened into one quad face, and the reverse', () => {
    const corners: V3[] = [[0, 0, 0], [1, 0, 0], [1, 1, 0.3], [0, 1, 0]];
    const bent = topologyOf(api.mesh(corners, [[0, 1, 2, 3]]) as api.Face[]);
    expect(mates(bent)[0]).toBe(1); // stored as two tri faces that pair as one quad
    const flat = topologyOf(api.mesh(corners.map((c) => [c[0], c[1], 0] as V3), [[0, 1, 2, 3]]) as api.Face[]);
    expect(flat.faces.length).toBe(1);
    const f = new EditSelection(1, bent, 'faces');
    f.click(0, false);
    f.carryTo(flat, (p) => [p[0], p[1], 0]);
    expect(f.picked).toEqual([0]);
    f.carryTo(bent, (p) => (p[0] === 1 && p[1] === 1 ? [1, 1, 0.3] : p));
    expect([...f.picked].sort()).toEqual([0, 1]);
  });

  it('carryTo keeps the back face of a two-sided plate, not the front one', () => {
    const plate = api.mesh(
      [
        [0, 0, 0],
        [1, 0, 0],
        [1, 1, 0],
        [0, 1, 0],
      ],
      [
        [0, 1, 2, 3],
        [0, 3, 2, 1],
      ],
    ) as api.Face[];
    const f = new EditSelection(1, topologyOf(plate), 'faces');
    f.click(1, false);
    f.carryTo(topologyOf([...plate]));
    expect(f.picked).toEqual([1]);
    expect(f.active).toBe(1);
  });

  it('the nearest point wins within 12 px, a hidden one is skipped, nothing beyond', () => {
    expect(nearestElement('points', t, [104, 3], project, null, () => true)).toBe(pointAt(t, [1, 0, 0]));
    expect(nearestElement('points', t, [104, 3], project, null, (i) => i !== pointAt(t, [1, 0, 0]))).toBeNull();
    expect(nearestElement('points', t, [150, 50], project, null, () => true)).toBeNull();
    expect(nearestElement('edges', t, [150, 4], project, null, () => true)).toBe(edgeIndex(t, pointAt(t, [1, 0, 0]), pointAt(t, [2, 0, 0])));
    expect(nearestElement('faces', t, [150, 50], project, 4, () => true)).toBe(4);
  });

  it('a box takes visible points inside it, and edges with both ends inside', () => {
    expect(inBox('points', t, [-1, -1, 101, 101], project, () => true).length).toBe(4);
    expect(inBox('edges', t, [-1, -1, 101, 101], project, () => true).length).toBe(4);
    expect(inBox('points', t, [101, 101, -1, -1], project, (i) => i !== pointAt(t, [0, 0, 0])).length).toBe(3);
    expect(inBox('faces', t, [-1, -1, 101, 101], project, () => true)).toEqual([faceAt(t, [0.5, 0.5, 0])]);
  });

  it('one part object is welded once', () => {
    const f = grid(3, 2);
    expect(topologyOf(f)).toBe(topologyOf(f));
  });

  it('select similar adds the faces core calls alike, keeps the seed active, and gives the short selector until the next change', () => {
    const pt = topologyOf(painted);
    const f = new EditSelection(1, pt, 'faces');
    f.click(0, false);
    expect(f.similar('paint', painted)).toBe(true);
    expect([...f.picked].sort()).toEqual(api.similarFaces(painted, [0], 'paint'));
    expect(f.active).toBe(0);
    expect(f.elements()).toEqual({ like: [0], by: 'paint' });
    f.click(5, true);
    expect(f.elements()).toEqual({ faces: [...api.similarFaces(painted, [0], 'paint'), 5].sort((a, b) => a - b) });
    const p = new EditSelection(1, pt, 'points');
    p.click(0, false);
    expect(p.similar('paint', painted)).toBe(false);
    expect(p.picked).toEqual([0]);
    const none = new EditSelection(1, pt, 'faces');
    expect(none.similar('paint', painted)).toBe(false);
  });

  it('Select All and box select leave hidden faces, and points only they use, unpicked', () => {
    // The face at column 0, row 0 hidden: its corner (0, 0) and its sides along x = 0 and y = 0 are used by it alone.
    const hid = faceAt(t, [0.5, 0.5, 0]);
    const corner = pointAt(t, [0, 0, 0]);
    const s = new EditSelection(1, t, 'points');
    s.setHidden([hid]);
    expect(s.hiddenFaces).toEqual([hid]);
    expect(s.isHidden('faces', hid)).toBe(true);
    expect(s.isHidden('points', corner)).toBe(true);
    expect(s.isHidden('points', pointAt(t, [1, 1, 0]))).toBe(false);
    expect(s.isHidden('edges', edgeIndex(t, corner, pointAt(t, [1, 0, 0])))).toBe(true);
    expect(s.isHidden('edges', edgeIndex(t, pointAt(t, [1, 0, 0]), pointAt(t, [1, 1, 0])))).toBe(false);
    s.all();
    expect(s.picked.length).toBe(t.points.length - 1);
    expect(s.picked).not.toContain(corner);
    s.none();
    s.setMany(inBox('points', t, [-1, -1, 101, 101], project, () => true), 'replace');
    expect([...s.picked].sort((a, b) => a - b)).toEqual([pointAt(t, [1, 0, 0]), pointAt(t, [0, 1, 0]), pointAt(t, [1, 1, 0])].sort((a, b) => a - b));
    // A click on a hidden point picks nothing.
    s.click(corner, false);
    expect(s.picked).toEqual([]);
    s.invert();
    expect(s.picked).not.toContain(corner);
    expect(s.picked.length).toBe(t.points.length - 1);
    s.setMode('edges');
    s.all();
    expect(s.picked.length).toBe(t.edges.length - 2);
    s.setMode('faces');
    s.none();
    s.all();
    expect(s.picked.length).toBe(t.faces.length - 1);
    expect(s.picked).not.toContain(hid);
    s.none();
    s.setMany(inBox('faces', t, [-1, -1, 301, 201], project, () => true), 'replace');
    expect(s.picked.length).toBe(t.faces.length - 1);
    // Hiding what is picked takes it out of the pick; nothing hidden gives everything back to pick.
    s.all();
    const next = faceAt(t, [1.5, 0.5, 0]);
    s.setHidden([hid, next]);
    expect(s.picked).not.toContain(next);
    expect(s.picked.length).toBe(t.faces.length - 2);
    s.setHidden([]);
    expect(s.hiddenFaces).toEqual([]);
    s.all();
    expect(s.picked.length).toBe(t.faces.length);
  });

  it('with live symmetry, a pick whose mirror on the kept half is hidden picks nothing', () => {
    const far = pointAt(t, [0, 0, 0]);
    const kept = pointAt(t, [3, 0, 0]);
    const s = new EditSelection(1, t, 'points');
    s.setMirror((_mode, i) => (i === far ? kept : i));
    // The kept point is used by the corner face alone, so hiding that face hides it.
    s.setHidden([faceAt(t, [2.5, 0.5, 0])]);
    expect(s.isHidden('points', kept)).toBe(true);
    s.click(far, false);
    expect(s.picked).toEqual([]);
    s.setMany([far], 'replace');
    expect(s.picked).toEqual([]);
    s.all();
    expect(s.picked).not.toContain(kept);
  });

  it('a loop through hidden faces picks the shown runs on both sides of them (the walk itself does not stop there)', () => {
    // Row 0 of the 3 by 2 grid: the face loop through the edge x = 1 crosses faces (0, 0), (1, 0) and (2, 0).
    const s = new EditSelection(1, t, 'faces');
    const mid = faceAt(t, [1.5, 0.5, 0]);
    s.setHidden([mid]);
    const e = edgeIndex(t, pointAt(t, [1, 0, 0]), pointAt(t, [1, 1, 0]));
    expect(s.loop(e, false)).toBe(true);
    expect([...s.picked].sort((a, b) => a - b)).toEqual([faceAt(t, [0.5, 0.5, 0]), faceAt(t, [2.5, 0.5, 0])].sort((a, b) => a - b));
  });

  it('all, none and invert, each telling the listeners once', () => {
    const s = new EditSelection(1, t, 'faces');
    let told = 0;
    const off = s.onChange(() => told++);
    s.all();
    expect(s.picked.length).toBe(6);
    s.setMany([0, 1], 'remove');
    s.invert();
    expect([...s.picked].sort()).toEqual([0, 1]);
    s.none();
    expect(s.picked).toEqual([]);
    expect(told).toBe(4);
    s.none();
    expect(told).toBe(4);
    off();
    s.all();
    expect(told).toBe(4);
  });
});

describe('grow and shrink the pick (Ctrl+Numpad + and -)', () => {
  const g = topologyOf(grid(3, 3));
  const mid = faceAt(g, [1.5, 1.5, 0]);
  const corner = faceAt(g, [0.5, 0.5, 0]);
  const big = topologyOf(grid(5, 5));
  const bigFace = (c: number, r: number): number => faceAt(big, [c + 0.5, r + 0.5, 0]);
  const sorted = (a: readonly number[]): number[] => [...a].sort((x, y) => x - y);

  it('grow in faces mode adds the faces sharing a point with the pick, never hidden ones; shrink leaves a whole open grid as it is', () => {
    const s = new EditSelection(1, g, 'faces');
    s.click(mid, false);
    s.grow();
    expect(s.picked.length).toBe(9);
    // A hidden corner quad is never grown into.
    const h = new EditSelection(1, g, 'faces');
    h.setHidden([corner]);
    h.click(mid, false);
    h.grow();
    expect(h.picked.length).toBe(8);
    expect(h.picked).not.toContain(corner);
    // The open border alone takes nothing (Blender's Select Less): the full grid stays.
    s.shrink();
    expect(s.picked.length).toBe(9);
    // A middle-plus-ring pick on a larger grid shrinks to the middle.
    const b = new EditSelection(1, big, 'faces');
    b.click(bigFace(2, 2), false);
    b.grow();
    expect(b.picked.length).toBe(9);
    b.shrink();
    expect(b.picked).toEqual([bigFace(2, 2)]);
  });

  it('with Face Step, points grow to every point of the faces round them and edges to every edge of those faces; shrink undoes both', () => {
    const three = topologyOf(grid(2, 2));
    const centre = pointAt(three, [1, 1, 0]);
    const q = new EditSelection(1, three, 'points');
    q.click(centre, false);
    q.grow();
    expect(q.picked.length).toBe(9);
    // Every point of this small grid is picked and nothing is unpicked, so shrink leaves them.
    q.shrink();
    expect(q.picked.length).toBe(9);
    const p = new EditSelection(1, big, 'points');
    p.click(pointAt(big, [2, 2, 0]), false);
    p.grow();
    expect(p.picked.length).toBe(9);
    p.shrink();
    expect(p.picked).toEqual([pointAt(big, [2, 2, 0])]);
    const one = edgeIndex(big, pointAt(big, [2, 2, 0]), pointAt(big, [3, 2, 0]));
    const e = new EditSelection(1, big, 'edges');
    e.click(one, false);
    e.grow();
    expect(e.picked.length).toBe(17);
    e.shrink();
    expect(e.picked).toEqual([one]);
  });

  it('hidden faces are neither a neighbor nor a hole when shrinking', () => {
    // The left column hidden: the picked column next to it keeps its middle row, which touches only hidden faces there.
    const s = new EditSelection(1, big, 'faces');
    s.setHidden([0, 1, 2, 3, 4].map((r) => bigFace(0, r)));
    s.setMany([1, 2, 3].flatMap((c) => [1, 2, 3].map((r) => bigFace(c, r))), 'replace');
    s.shrink();
    expect(sorted(s.picked)).toEqual(sorted([bigFace(1, 2), bigFace(2, 2)]));
    // Hiding the middle face of a fully picked grid makes no rim: nothing leaves.
    const all = new EditSelection(1, big, 'faces');
    all.setHidden([bigFace(2, 2)]);
    all.all();
    expect(all.picked.length).toBe(24);
    all.shrink();
    expect(all.picked.length).toBe(24);
  });

  it('with live symmetry, a pick along the seam counts the far half as picked, so shrink leaves it', () => {
    const wide = topologyOf(grid(4, 3));
    // Mirror about x = 2: the kept half is x <= 2.
    const mirror = (mode: 'points' | 'edges' | 'faces', i: number): number => {
      const flip = (p: readonly number[]): V3 => [4 - p[0]!, p[1]!, p[2]!];
      const keep = (p: readonly number[]): boolean => p[0]! <= 2 + 1e-9;
      if (mode === 'points') return keep(wide.points[i]!) ? i : pointAt(wide, flip(wide.points[i]!));
      if (mode === 'edges') {
        const [a, b] = wide.edges[i]!;
        return keep(wide.points[a]!) && keep(wide.points[b]!) ? i : edgeIndex(wide, pointAt(wide, flip(wide.points[a]!)), pointAt(wide, flip(wide.points[b]!)));
      }
      const c = centre(wide, i);
      return c[0] <= 2 ? i : faceAt(wide, flip(c));
    };
    const s = new EditSelection(1, wide, 'faces');
    s.setMirror(mirror);
    s.setMany(wide.faces.map((_, f) => f), 'replace');
    const kept = s.picked.length;
    expect(kept).toBe(6);
    s.shrink();
    expect(s.picked.length).toBe(kept);
  });

  it('each tells listeners once, keeps the active element, and changes nothing with no pick or nothing to do', () => {
    const s = new EditSelection(1, big, 'faces');
    let told = 0;
    s.onChange(() => told++);
    s.grow();
    s.shrink();
    expect(told).toBe(0);
    const f = bigFace(2, 2);
    s.click(f, false);
    told = 0;
    s.grow();
    expect(told).toBe(1);
    expect(s.active).toBe(f);
    s.shrink();
    expect(told).toBe(2);
    // A full pick has nothing to grow into, and an open grid pick no rim: neither tells anyone.
    s.all();
    told = 0;
    s.grow();
    s.shrink();
    expect(told).toBe(0);
  });
});
