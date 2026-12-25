// SPDX-License-Identifier: MIT
// A tool's picked rows filled from the selection without the DOM (renderer/model/pick-rows.ts): faces, one edge,
// edges, a bridge end and parts, each in the form the edit takes, with its words; a pick the row can't take refused in
// words naming what is picked. Indices are found by position, never by assuming the welded view's order.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { EditSelection, topologyOf } from '../src/renderer/model/edit-selection';
import { cutFromSelection, keepsFollowing, pickValue, rowsFromPick, togglePick } from '../src/renderer/model/pick-rows';
import { formOf, type FormNode } from '../src/renderer/model/tool-form';
import { KEYMAP, withKeys } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';

type V3 = [number, number, number];

/** An n by m grid of unit quad faces on z = 0, facing +z: open all round its rim. */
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

const faces = grid(3, 2);
const t = topologyOf(faces);
const same = (p: readonly number[], q: readonly number[]): boolean => p.every((x, k) => Math.abs(x - q[k]!) < 1e-9);
const pointAt = (p: V3): number => t.points.findIndex((q) => same(q, p));
const edgeAt = (a: V3, b: V3): number => {
  const [i, j] = [pointAt(a), pointAt(b)];
  return t.edges.findIndex(([x, y]) => (x === i && y === j) || (x === j && y === i));
};
const none = { parts: [] as number[], active: null };
const R = TEXT.toolPanel.pickRefused;
const picked = TEXT.toolPanel.picked;
const noEdit_ = withKeys(R.noEdit('faces'), KEYMAP);

describe('pickValue', () => {
  it('pickValue gives the selection in the form the edit takes', () => {
    const f = new EditSelection(1, t, 'faces');
    f.setMany([2, 5], 'replace');
    expect(pickValue('faces', { edit: f, ...none })).toEqual({ value: { faces: [2, 5] }, words: picked(2, 'face') });

    const e = new EditSelection(1, t, 'edges');
    e.setMany([edgeAt([0, 0, 0], [1, 0, 0]), edgeAt([1, 1, 0], [2, 1, 0])], 'replace');
    const two = pickValue('edge', { edit: e, ...none });
    expect('refused' in two && two.refused).toBe(R.one(2));

    const open = new EditSelection(1, t, 'edges');
    open.setMany([edgeAt([0, 0, 0], [1, 0, 0])], 'replace');
    expect(pickValue('bridgeEnd', { edit: open, ...none })).toEqual({ value: { opening: { a: [0, 0, 0], b: [1, 0, 0] } }, words: picked(1, 'open edge') });
  });

  it('one edge as its ends, the edges as a list, and faces for a bridge end', () => {
    const e = new EditSelection(1, t, 'edges');
    const i = edgeAt([1, 0, 0], [1, 1, 0]);
    e.setMany([i], 'replace');
    expect(pickValue('edge', { edit: e, ...none })).toEqual({ value: e.edgeRef(i), words: picked(1, 'edge') });
    expect(pickValue('edges', { edit: e, ...none })).toEqual({ value: { edges: [e.edgeRef(i)] }, words: picked(1, 'edge') });
    // An edge with faces on both sides is no opening.
    const shut = pickValue('bridgeEnd', { edit: e, ...none });
    expect('refused' in shut && shut.refused).toBe(R.bridgeShut);

    const f = new EditSelection(1, t, 'faces');
    f.setMany([0, 1], 'replace');
    expect(pickValue('bridgeEnd', { edit: f, ...none })).toEqual({ value: { region: { faces: [0, 1] } }, words: picked(2, 'face') });
    // Faces read for an edges row: their sides, as Blender's switch down gives them.
    const sides = pickValue('edges', { edit: f, ...none });
    expect('value' in sides && (sides.value as { edges: unknown[] }).edges.length).toBe(7);
  });

  it('nothing picked, or no edit mode, is refused in words', () => {
    const f = new EditSelection(1, t, 'faces');
    const empty = pickValue('faces', { edit: f, ...none });
    expect('refused' in empty && empty.refused).toBe(R.none('face'));
    const noEdit = pickValue('faces', { edit: null, ...none });
    expect('refused' in noEdit && noEdit.refused).toBe(noEdit_);
    const noEdge = pickValue('edge', { edit: new EditSelection(1, t, 'edges'), ...none });
    expect('refused' in noEdge && noEdge.refused).toBe(R.one(0));
  });

  it("Select Similar's short form while its pick is unchanged, as get_selection gives it", () => {
    const d = api.applyEdits(api.newDesign('spacecraft', 'Pick rows test'), [
      api.addPartOfType('Mesh', { faces: grid(3, 2) }),
      api.setFaceAttributes(1, [0, 4], { paint: { spec: 1, a: 30000, r: 65535, g: 0, b: 0, pad: 0 } }),
    ]).design;
    const painted = api.facesOf(d, 1) as api.Face[];
    const f = new EditSelection(1, topologyOf(painted), 'faces');
    f.setMany([0], 'replace');
    f.similar('paint', painted);
    expect(pickValue('faces', { edit: f, ...none })).toEqual({ value: { like: [0], by: 'paint' }, words: picked(2, 'face') });
  });

  it('a part is the active one, parts the selection, each named', () => {
    const label = (id: number): string => `Hull #${id}`;
    expect(pickValue('part', { edit: null, parts: [2, 3], active: 3, label })).toEqual({ value: 3, words: 'Hull #3' });
    expect(pickValue('parts', { edit: null, parts: [2, 3], active: 3, label })).toEqual({ value: [2, 3], words: TEXT.toolPanel.parts(2) });
    expect(pickValue('parts', { edit: null, parts: [3], active: 3, label })).toEqual({ value: [3], words: 'Hull #3' });
    const nothing = pickValue('part', { edit: null, parts: [], active: null, label });
    expect('refused' in nothing).toBe(true);
  });

  it("a row following edit mode's pick stops following when edit mode closes, so it keeps what it holds", () => {
    // Edit mode closing (Tab to judge the preview in object mode): the faces, edges and bridge-end rows stop following.
    for (const kind of ['faces', 'edge', 'edges', 'bridgeEnd'] as const) expect(keepsFollowing(kind, { was: true, now: false })).toBe(false);
    // A parts row isn't filled from edit mode's pick: it follows on.
    for (const kind of ['part', 'parts'] as const) expect(keepsFollowing(kind, { was: true, now: false })).toBe(true);
    // Edit mode opening, staying open or staying closed changes nothing.
    expect(keepsFollowing('faces', { was: false, now: true })).toBe(true);
    expect(keepsFollowing('faces', { was: true, now: true })).toBe(true);
    expect(keepsFollowing('faces', { was: false, now: false })).toBe(true);
  });

  describe('Pick in view pressed on a row', () => {
    it("takes the row alone, and pressed again on a Cut row sends both rows back to following the selection", () => {
      const both = { following: null, cutFollows: true };
      const alone = togglePick(both, 'cutter', true);
      expect(alone).toEqual({ following: 'cutter', cutFollows: false });
      expect(togglePick(alone, 'cutter', true)).toEqual({ following: null, cutFollows: true });
      // Pressed on the other row instead: it takes that row alone
      expect(togglePick(alone, 'id', true)).toEqual({ following: 'id', cutFollows: false });
    });

    it("on another tool's row, pressed again, just lets go", () => {
      const on = togglePick({ following: null, cutFollows: false }, 'edges', false);
      expect(on).toEqual({ following: 'edges', cutFollows: false });
      expect(togglePick(on, 'edges', false)).toEqual({ following: null, cutFollows: false });
    });
  });

  describe("Cut's rows follow the selection while its panel is open, as Blender's Boolean takes the other selected object", () => {
    const from = (parts: number[], active: number | null) => ({ edit: null, parts, active });
    const auto = { now: 1 as const, chosen: false };

    it('both rows: the active part is cut, the other selected part is the cutter, and the cutter turns to Part', () => {
      // The user's steps from the hint: the cutter (2) selected, then the part to cut (1) Shift+clicked, so active
      expect(cutFromSelection(from([2], 2), 'both', 1, auto)).toEqual({ id: { value: 2, words: '#2' }, cutter: { refused: TEXT.toolPanel.pickRefused.noCutter }, form: 1 });
      expect(cutFromSelection(from([2, 1], 1), 'both', 2, auto)).toEqual({ id: { value: 1, words: '#1' }, cutter: { value: { part: 2 }, words: '#2' }, form: 0 });
      // One part, not active: it is the one cut, never its own cutter
      expect(cutFromSelection(from([1], null), 'both', null, { now: 0, chosen: false })).toMatchObject({ id: { value: 1 }, cutter: { refused: expect.any(String) }, form: 1 });
      // Three parts: no cutter to take, so a form left to the panel goes back to Shape
      expect(cutFromSelection(from([1, 2, 3], 1), 'both', 1, { now: 0, chosen: false })).toMatchObject({ cutter: { refused: TEXT.toolPanel.pickRefused.cutters(2) }, form: 1 });
    });

    it('a form the user chose stays as it is', () => {
      expect(cutFromSelection(from([2, 1], 1), 'both', 1, { now: 1, chosen: true }).form).toBe(1);
      expect(cutFromSelection(from([1], 1), 'both', 1, { now: 0, chosen: true })).toMatchObject({ cutter: { refused: expect.any(String) }, form: 0 });
    });

    it('Pick in view on one row: that row alone takes the selected part, the other keeps its value and the form stays', () => {
      expect(cutFromSelection(from([3], 3), 'cutter', 1, { now: 0, chosen: false })).toEqual({ cutter: { value: { part: 3 }, words: '#3' }, form: 0 });
      // The part being cut can't be its own cutter
      expect(cutFromSelection(from([1], 1), 'cutter', 1, { now: 0, chosen: false })).toEqual({ cutter: { refused: TEXT.toolPanel.pickRefused.cutterIsCut }, form: 0 });
      expect(cutFromSelection(from([4], 4), 'id', 1, { now: 0, chosen: false })).toEqual({ id: { value: 4, words: '#4' }, form: 0 });
    });
  });

  it("the rows a tool's key retakes from the pick, as its panel opening does: the first of each kind, never a second end", () => {
    const keys = (op: Parameters<typeof formOf>[0], mode: 'faces' | 'edges' = 'faces'): string[] => {
      const walk = (n: FormNode): Extract<FormNode, { kind: 'picked' }>[] =>
        n.kind === 'picked' ? [n] : n.kind === 'group' ? n.children.flatMap(walk) : n.kind === 'forms' ? walk(n.forms[0]!.node) : [];
      return rowsFromPick(formOf(op, mode).flatMap(walk)).map((r) => r.path.join('.'));
    };
    expect(keys('pushPull')).toEqual(['id', 'region']);
    expect(keys('inset')).toEqual(['id', 'region']);
    expect(keys('bevelEdges', 'edges')).toEqual(['id', 'edges.edges']);
    // Bridge's End B, picked on its own, keeps what it holds
    expect(keys('bridge')).toEqual(['id', 'endA']);
    // A new pick is what the row takes
    const f = new EditSelection(1, t, 'faces');
    f.setMany([0, 1], 'replace');
    expect(pickValue('faces', { edit: f, ...none })).toMatchObject({ words: picked(2, 'face') });
    f.setMany([4], 'replace');
    expect(pickValue('faces', { edit: f, ...none })).toMatchObject({ value: { faces: [4] }, words: picked(1, 'face') });
  });
});
