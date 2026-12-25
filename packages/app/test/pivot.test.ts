// SPDX-License-Identifier: MIT
// The pivot point choice (renderer/view/pivot.ts): where G, R and S turn and resize about for parts (the selection's
// box center, each part's own center, the 3D cursor, the active part) and for edit mode's pick (the median, each island
// of picked faces about its own center, the cursor, the active element). Islands of picked faces are joined by a shared
// corner, so no point belongs to two of them and core takes each island's edit in turn.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { FEET_PER_METER } from '../src/renderer/core-root';
import { EditSelection, topologyOf } from '../src/renderer/model/edit-selection';
import { mirrorPick } from '../src/renderer/model/symmetry-switch';
import { elementsPivot, faceIslands, islandEdits, islandGroups, partsPivot, pivotKindFor } from '../src/renderer/view/pivot';
import { TransformSession, type TransformMode } from '../src/renderer/view/transform';
import { TEXT } from '../src/shared/text';
import type { Topology } from '../src/shared/packed-topology';

type V3 = [number, number, number];

const boxes = new Map<number, { min: V3; max: V3 }>([
  [1, { min: [0, 0, 0], max: [2, 2, 2] }],
  [2, { min: [10, 0, 0], max: [12, 2, 2] }],
]);
/** The union of the listed parts' boxes. */
const boxOf = (ids: readonly number[]): { min: number[]; max: number[] } | null => {
  const bs = ids.map((id) => boxes.get(id)).filter((b) => b !== undefined);
  if (!bs.length) return null;
  return { min: [0, 1, 2].map((k) => Math.min(...bs.map((b) => b.min[k]!))), max: [0, 1, 2].map((k) => Math.max(...bs.map((b) => b.max[k]!))) };
};

/** An n by m grid of unit quad faces on z = 0, facing +z. */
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

/** The faces of `t` (with a quad's tri partner) whose corners' mean is the center of the unit cell at (x, y). */
function cell(t: Topology, x: number, y: number): number[] {
  return t.faces.flatMap((f, i) => {
    const c = [0, 1].map((k) => f.reduce((s, p) => s + t.points[p]![k]!, 0) / f.length);
    return Math.floor(c[0]!) === x && Math.floor(c[1]!) === y ? [i] : [];
  });
}

/** A session started looking from the front, the pivot at the origin; typed `text` after `mode`'s key. */
function session(mode: TransformMode, text: string, pivot: V3 = [0, 0, 0]): TransformSession {
  const s = new TransformSession({
    mode,
    ids: [1],
    pivot,
    viewRight: [1, 0, 0],
    viewUp: [0, 0, 1],
    viewToward: [0, -1, 0],
    ftPerPx: 0.1,
    pivotPx: [100, 100],
    startPx: [150, 100],
    units: 'm',
    snapFt: 0.5 * FEET_PER_METER,
  });
  for (const c of text) s.modal({ typed: c });
  return s;
}

/** For each stored face, the other one of its face, or null. */
const mates = (t: Topology): (number | null)[] => t.face.map((n, i) => {
  const o = t.face.findIndex((m, j) => m === n && j !== i);
  return o < 0 ? null : o;
});

describe('the pivot for parts', () => {
  it('median is the box center of the selection; individual gives each part its own center', () => {
    expect(partsPivot('median', { ids: [1, 2], boxOf, active: 2, cursor: [0, 0, 0] })).toEqual({ center: [6, 1, 1], each: null });
    expect([...partsPivot('individual', { ids: [1, 2], boxOf, active: 2, cursor: [0, 0, 0] })!.each!]).toEqual([[1, [1, 1, 1]], [2, [11, 1, 1]]]);
  });

  it('cursor turns about the cursor; active about the active part, or the median with a note when none is active', () => {
    expect(partsPivot('cursor', { ids: [1, 2], boxOf, active: 2, cursor: [5, 5, 5] })!.center).toEqual([5, 5, 5]);
    expect(partsPivot('active', { ids: [1, 2], boxOf, active: 2, cursor: [0, 0, 0] })!.center).toEqual([11, 1, 1]);
    expect(partsPivot('active', { ids: [1, 2], boxOf, active: null, cursor: [0, 0, 0] })).toMatchObject({ center: [6, 1, 1], note: TEXT.pivot.noActive });
  });

  it('Individual Origins with one part turns it about its own center', () => {
    expect(partsPivot('individual', { ids: [1], boxOf, active: 1, cursor: [0, 0, 0] })!.each!.get(1)).toEqual([1, 1, 1]);
  });

  it('no box (nothing drawn) is no pivot', () => {
    expect(partsPivot('median', { ids: [7], boxOf, active: null, cursor: [0, 0, 0] })).toBeNull();
  });

  it('the cursor pivot scales about the cursor', () => {
    const s = session('scale', '2');
    expect(api.applyPoint(s.matrixAbout([5, 0, 0]), [6, 0, 0])).toEqual([7, 0, 0]);
  });

  it('a move takes the median whatever the choice, but a handle drag keeps the chosen place; per part only for a turn or resize', () => {
    expect(pivotKindFor('cursor', 'move', false)).toBe('median');
    expect(pivotKindFor('cursor', 'move', true)).toBe('cursor');
    expect(pivotKindFor('individual', 'move', true)).toBe('median');
    expect(pivotKindFor('individual', 'rotate', false)).toBe('individual');
    expect(pivotKindFor('active', 'scale', false)).toBe('active');
  });
});

describe('the pivot in edit mode', () => {
  it("faceIslands: two faces apart are two islands; a quad's tri pair and its neighbor are one", () => {
    const t = topologyOf(grid(3, 1));
    const ends = [...cell(t, 0, 0), ...cell(t, 2, 0)];
    expect(faceIslands(t, ends)).toHaveLength(2);
    expect(faceIslands(t, [...ends, ...cell(t, 1, 0)])).toHaveLength(1);
    // A bent quad stored as two tri faces stays in one island with its partner.
    const bent = topologyOf(api.mesh([[0, 0, 0], [1, 0, 0], [1, 1, 0.5], [0, 1, 0], [5, 0, 0], [6, 0, 0], [6, 1, 0]], [[0, 1, 2, 3], [4, 5, 6]]) as api.Face[]);
    const pair = bent.faces.flatMap((_, i) => (mates(bent)[i] !== null ? [i] : []));
    expect(pair).toHaveLength(2);
    expect(faceIslands(bent, [...bent.faces.keys()])).toEqual([pair, [bent.faces.length - 1]]);
  });

  it('faceIslands: two quads touching at one corner are one island', () => {
    const t = topologyOf(grid(2, 2));
    expect(faceIslands(t, [...cell(t, 0, 0), ...cell(t, 1, 1)])).toHaveLength(1);
  });

  it('Individual Origins on a checkerboard pick makes edits core accepts, no point moved twice', () => {
    const faces = grid(3, 3);
    const d = api.applyEdit(api.newDesign('spacecraft', 'Islands'), api.addPartOfType('Hull', { faces })).design;
    const part = 1;
    const t = topologyOf(api.getPart(d, part)!.faces as api.Face[]);
    const corners = [cell(t, 0, 0), cell(t, 2, 0), cell(t, 0, 2), cell(t, 2, 2)].flat();
    const sel = new EditSelection(part, t, 'faces');
    sel.setMany(corners, 'replace');
    const plan = elementsPivot('individual', { sel, cursor: [0, 0, 0] })!;
    expect(plan.islands).toHaveLength(4);
    expect(plan.islands!.map((i) => i.center).sort((a, b) => a[0] - b[0] || a[1] - b[1])).toEqual([[0.5, 0.5, 0], [0.5, 2.5, 0], [2.5, 0.5, 0], [2.5, 2.5, 0]]);
    const s = session('scale', '0.5');
    const edits = islandEdits(part, t, islandGroups(plan.islands!, s, null), {}, 'keep');
    expect(edits).toHaveLength(4);
    const after = api.applyEdits(d, edits).design;
    const moved = api.getPart(after, part)!.faces as api.Face[];
    expect(api.staleNormalCorners(moved)).toBe(0);
    // Each corner quad shrank about its own center: the first one's corners now run from 0.25 to 0.75.
    const near = api.meshTopology(moved).points.filter((p) => p[0] < 1 && p[1] < 1);
    expect(near.map((p) => [p[0], p[1]]).sort((a, b) => a[0]! - b[0]! || a[1]! - b[1]!)).toEqual([[0.25, 0.25], [0.25, 0.75], [0.75, 0.25], [0.75, 0.75]]);
    // The middle quad touches all four at a corner: one island.
    sel.setMany(cell(t, 1, 1), 'add');
    expect(elementsPivot('individual', { sel, cursor: [0, 0, 0] })!.islands).toHaveLength(1);
  });

  it('elementsPivot individual: islands in faces mode, the median with a note in points mode', () => {
    const t = topologyOf(grid(3, 1));
    const faces = new EditSelection(1, t, 'faces');
    faces.setMany([...cell(t, 0, 0), ...cell(t, 2, 0)], 'replace');
    const f = elementsPivot('individual', { sel: faces, cursor: [0, 0, 0] })!;
    expect(f.islands!.map((i) => i.center)).toEqual([[0.5, 0.5, 0], [2.5, 0.5, 0]]);
    expect(f.center).toEqual(faces.pivot());
    expect(f.note).toBeUndefined();
    const points = new EditSelection(1, t, 'points');
    points.setMany([0, 1], 'replace');
    expect(elementsPivot('individual', { sel: points, cursor: [0, 0, 0] })).toEqual({ center: points.pivot(), islands: null, note: TEXT.pivot.medianInMode });
  });

  it('elementsPivot: the cursor, the active element, or the median with a note when none is active; nothing picked is null', () => {
    const t = topologyOf(grid(3, 1));
    const sel = new EditSelection(1, t, 'faces');
    expect(elementsPivot('median', { sel, cursor: [0, 0, 0] })).toBeNull();
    sel.setMany([...cell(t, 0, 0), ...cell(t, 2, 0)], 'replace');
    expect(elementsPivot('cursor', { sel, cursor: [4, 5, 6] })!.center).toEqual([4, 5, 6]);
    expect(elementsPivot('active', { sel, cursor: [0, 0, 0] })).toMatchObject({ center: sel.pivot(), note: TEXT.pivot.noActive });
    sel.click(cell(t, 2, 0)[0]!, true);
    expect(elementsPivot('active', { sel, cursor: [0, 0, 0] })!.center).toEqual([2.5, 0.5, 0]);
  });

  it("islandGroups turns each island about its own center, and a far tweak's about its mirror, mirrored back", () => {
    const islands = [{ points: [0], center: [1, 0, 0] as V3 }, { points: [1], center: [5, 0, 0] as V3 }];
    const s = session('scale', '2');
    const g = islandGroups(islands, s, null);
    expect(g.map((x) => x.points)).toEqual([[0], [1]]);
    expect(api.applyPoint(g[1]!.m, [6, 0, 0])).toEqual([7, 0, 0]);
    const plane = { axis: 'x', at: 0 } as api.MirrorPlane;
    const far = islandGroups(islands, s, plane);
    // About the mirror of [5, 0, 0], then mirrored: the kept half grows about its own center.
    expect(api.applyPoint(far[1]!.m, [6, 0, 0])).toEqual([7, 0, 0]);
  });
});

describe('Individual Origins under live symmetry (carried from the Task 3 review)', () => {
  it('faces picked on the far half: each island turns about its own center and the part stays symmetric', () => {
    // A strip of eight unit quads from x = -4 to 4, facing +z, kept symmetric about x = 0 (the +x half kept).
    const vs: V3[] = [];
    for (let i = 0; i <= 1; i++) for (let x = -4; x <= 4; x++) vs.push([x, i, 0]);
    const polys: number[][] = [];
    for (let j = 0; j < 8; j++) polys.push([j, j + 1, j + 10, j + 9]);
    const faces = api.mesh(vs, polys) as api.Face[];
    const sym: api.LiveSymmetry = { axis: 'x', at: 0, keep: 'positive' };
    const live: api.Companion['symmetry'] = { '1': sym };
    const d = api.applyEdit(api.newDesign('spacecraft', 'Islands'), api.addPartOfType('Hull', { faces })).design;
    const t = topologyOf(api.getPart(d, 1)!.faces as api.Face[]);
    const sel = new EditSelection(1, t, 'faces');
    sel.setMirror((mode, i) => mirrorPick(t, mode, i, sym));
    // The cells at x -4..-3 and -2..-1, on the far half: the pick takes their mirrors, x 3..4 and 1..2.
    sel.setMany([...cell(t, -4, 0), ...cell(t, -2, 0)], 'replace');
    const plan = elementsPivot('individual', { sel, cursor: [0, 0, 0] })!;
    expect(plan.islands!.map((i) => i.center).sort((a, b) => a[0] - b[0])).toEqual([[1.5, 0.5, 0], [3.5, 0.5, 0]]);
    // R, 90 typed with no lock: a quarter turn about +y (the view axis looking from the front), each about its own center.
    const s = session('rotate', '90');
    const after = api.applyEdits(d, islandEdits(1, t, islandGroups(plan.islands!, s, null), live, 'keep')).design;
    const moved = api.getPart(after, 1)!.faces as api.Face[];
    expect(api.staleNormalCorners(moved)).toBe(0);
    expect(api.isMirrored(moved, sym)).toBe(true);
    // Each island stands up at its own center's x, its corners half a foot above and below: not about the median (x = 2.5).
    const pts = api.meshTopology(moved).points;
    for (const x of [1.5, 3.5, -1.5, -3.5]) {
      const at = pts.filter((p) => Math.abs(p[0] - x) < 1e-9).map((p) => [p[1], Math.round(p[2] * 1e9) / 1e9]);
      expect(at.sort((a, b) => a[0]! - b[0]! || a[1]! - b[1]!)).toEqual([[0, -0.5], [0, 0.5], [1, -0.5], [1, 0.5]]);
    }
  });
});
