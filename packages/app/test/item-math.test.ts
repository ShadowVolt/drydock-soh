// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { boxFaces } from '../../../tools/test/parts';
import { FEET_PER_METER } from '../src/renderer/core-root';
import { elementEntryEdit, entryEdit, pickScope, pickEntries, headingOf, heldBack, locationOf, moveTo, partEntries, planeEntry, shownBox, turnAboutZ, turnToHeading } from '../src/renderer/view/item-math';
import { elementEdit } from '../src/renderer/model/element-transform';
import { TEXT } from '../src/shared/text';
import { loopHost } from './helpers/loop-host';
import { sampleBytes } from './helpers/sample';

const v = (pos: api.Vec3) => ({ pos: [...pos], uv: [0, 0], normal: [0, 0, 0], extra: new Uint8Array([0]) });
const cross = (a: api.Vec3, b: api.Vec3): api.Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];

/** One square face whose drawn side faces `n` (a unit vector): the corners run clockwise seen from there. */
function plate(n: api.Vec3): api.Face[] {
  const u = cross(n, Math.abs(n[2]) < 0.9 ? [0, 0, 1] : [1, 0, 0]);
  const len = Math.hypot(...u);
  const uu: api.Vec3 = [u[0] / len, u[1] / len, u[2] / len];
  const vv = cross(n, uu); // uu × vv = n
  const p = [[0, 0, 0], vv, [vv[0] + uu[0], vv[1] + uu[1], vv[2] + uu[2]], uu] as api.Vec3[];
  const tri = (a: number, b: number, c: number) => [v(p[a]!), v(p[b]!), v(p[c]!)];
  return [{ type: 1, attr: new Uint8Array([0]), tris: [tri(0, 1, 2), tri(0, 2, 3)], edges: [] }] as unknown as api.Face[];
}
const designWith = (faces: readonly api.Face[]): api.Design =>
  api.applyEdits(api.newDesign('spacecraft', 'T'), [api.addPartOfType('Mesh', { faces })]).design;

describe('item math', () => {
  it('landing gear stored Retracted with no faces still has a box: the faces of all its stored states, so Location and Apply work', () => {
    const made = api.applyEdits(api.newDesign('spacecraft', 'G'), [api.addLandingGear(api.box([10, 0, 0], [12, 2, 3]))]).design;
    const gear = made.parts.find((p) => p.type === api.PART_TYPES.LandingGear)!.id;
    // New gear is stored Extended.
    const d = api.applyEdit(made, api.setPartState(gear, api.GEAR_STATES.Retracted)).design;
    expect(api.storedStates(d, gear)!.current).toBe(api.GEAR_STATES.Retracted);
    const box = shownBox(d, [gear]);
    expect(box).not.toBeNull();
    expect([...box!.min]).toEqual([10, 0, 0]);
    expect([...box!.max]).toEqual([12, 2, 3]);
  });

  it('a hidden ordinary part gets no Location box', () => {
    const d = designWith(api.box([0, 0, 0], [2, 2, 2]) as unknown as api.Face[]);
    const id = d.parts.at(-1)!.id;
    expect(shownBox(d, [id])).not.toBeNull();
    const hidden = api.applyEdits(d, [api.setPartFlags([id], { hidden: true })]).design;
    expect(shownBox(hidden, [id])).toBeNull();
  });

  it('typing a location moves the selection there', () => {
    const d = api.loadDesign(sampleBytes());
    const zs = (x: api.Design) => api.getPart(x, 2)!.faces.flatMap((f) => f.tris.flat().map((c) => c.pos[2]));
    const after = api.applyEdits(d, [moveTo([2], [13, 0, 0], [13, 0, 3.28083989501312])]).design;
    zs(after).forEach((z, i) => expect(z - zs(d)[i]!).toBeCloseTo(3.28083989501312, 9));
    expect(locationOf({ min: [12, -2, -2], max: [14, 2, 2] })).toEqual([13, 0, 0]);
  });
  it('turn about Z goes counter-clockwise seen from above, about the pivot', () => {
    const m = (turnAboutZ([1], [1, 0, 0], 90) as unknown as { args: [number[], api.Mat4] }).args[1];
    const p = api.applyPoint(m, [2, 0, 0]);
    expect(p[0]).toBeCloseTo(1, 9);
    expect(p[1]).toBeCloseTo(1, 9);
    expect(p[2]).toBeCloseTo(0, 9);
  });
  it('a plate facing the bow reads 0, starboard 90, and a floor has no heading', () => {
    const heading = (faces: readonly api.Face[]) => headingOf(designWith(faces), 1);
    expect(heading(plate([0, 1, 0]))).toBeCloseTo(0, 6);
    expect(heading(plate([1, 0, 0]))).toBeCloseTo(90, 6);
    expect(heading(plate([0, 0, 1]))).toBeNull();
    expect(heading(boxFaces([0, 0, 0], [1, 1, 1]) as unknown as api.Face[])).toBeNull();
  });
  it('typing a heading turns the plate to it', () => {
    const d = designWith(plate([0, 1, 0]));
    const after = api.applyEdits(d, [turnToHeading([1], [0, 0, 0], 0, 90)]).design;
    expect(headingOf(after, 1)).toBeCloseTo(90, 6);
  });
  it('junk in a field edits nothing; a value equal to the present one adds no undo step', () => {
    const at = { ids: [2], location: [13, 0, 0] as api.Vec3, heading: null, units: 'ft' as const };
    expect(entryEdit({ kind: 'location', axis: 0 }, 'twelve', at)).toBe('bad');
    expect(entryEdit({ kind: 'turn' }, '9x', at)).toBe('bad');
    expect(entryEdit({ kind: 'location', axis: 0 }, '13', at)).toBeNull();
    expect(entryEdit({ kind: 'moveBy', axis: 1 }, '0', at)).toBeNull();
    expect(entryEdit({ kind: 'turn' }, '0', at)).toBeNull();
  });
  it('feet shown means typed numbers are feet, metres shown means metres', () => {
    const at = { ids: [2], location: [0, 0, 0] as api.Vec3, heading: null };
    expect(entryEdit({ kind: 'moveBy', axis: 2 }, '1', { ...at, units: 'ft' })).toEqual({ label: 'Move', edit: api.transformParts([2], api.translation([0, 0, 1])) });
    expect(entryEdit({ kind: 'moveBy', axis: 2 }, '1', { ...at, units: 'm' })).toEqual({ label: 'Move', edit: api.transformParts([2], api.translation([0, 0, FEET_PER_METER])) });
    expect(FEET_PER_METER).toBeCloseTo(1 / 0.3048, 12); // the app's constant, one rounding step from 1 / 0.3048
  });
  it('two Location fields edited together are one undo step', async () => {
    const host = await loopHost(sampleBytes());
    const at = { ids: [2], location: [13, 0, 0] as api.Vec3, heading: null, units: 'ft' as const };
    const edits = ([['location', 0, '15'], ['location', 2, '4']] as const).map(([kind, axis, text]) => {
      const r = entryEdit({ kind, axis }, text, at);
      if (r === null || r === 'bad') throw new Error('the entry should edit');
      return r.edit;
    });
    const before = host.design;
    await host.edit('Move', edits);
    const x = (d: api.Design) => api.getPart(d, 2)!.faces[0]!.tris[0]![0]!.pos;
    expect(x(host.design)[0]! - x(before)[0]!).toBeCloseTo(2, 9);
    expect(x(host.design)[2]! - x(before)[2]!).toBeCloseTo(4, 9);
    expect(host.undoLabel).toBe('Move');
    await host.undo();
    expect(host.undoLabel).toBeNull(); // one undo took both back
    expect(x(host.design)).toEqual(x(before));
  });

  it('Apply with a turn and a location typed lands where typed in x, y and z', () => {
    // A lopsided triangle: its box centre moves when it turns by anything but a multiple of 90°.
    const tri = [v([0, 0, 0]), v([0, 1, 0]), v([4, 0, 2])];
    const d = designWith([{ type: 1, attr: new Uint8Array([0]), tris: [tri], edges: [] }] as unknown as api.Face[]);
    const start = locationOf(shownBox(d, [1])!);
    const typed = [
      { field: { kind: 'turn' } as const, text: '30' },
      { field: { kind: 'location', axis: 0 } as const, text: '10' },
      { field: { kind: 'location', axis: 1 } as const, text: '-3' },
      { field: { kind: 'location', axis: 2 } as const, text: '5' },
    ];
    const r = partEntries(d, [1], typed, 'ft');
    expect(r.bad).toEqual([]);
    expect(r.label).toBe('Move');
    const after = api.applyEdits(d, r.edits).design;
    const at = locationOf(shownBox(after, [1])!);
    expect(at[0]).toBeCloseTo(10, 9);
    expect(at[1]).toBeCloseTo(-3, 9);
    expect(at[2]).toBeCloseTo(5, 9);
    expect(start).not.toEqual(at);
    // junk in one field marks that field and edits nothing
    const junk = partEntries(d, [1], [typed[0]!, { field: { kind: 'location', axis: 0 }, text: 'ten' }], 'ft');
    expect(junk.bad).toEqual([1]);
  });

  it("the item panel's entries on a plane go through core and keep its aspect", () => {
    // a left plane, unlocked, 10 ft by 5 ft, centred at (0, 2, 3)
    const p: api.ReferencePlane = {
      id: 'ref-1', file: 'references/side.png', view: 'left', origin: [0, 2, 3], u: [0, -1, 0], v: [0, 0, 1],
      widthFt: 10, heightFt: 5, opacity: 0.5, locked: false, shown: true,
    };
    expect(planeEntry(p, { kind: 'location', axis: 2 }, 6).origin).toEqual([0, 2, 6]);
    expect(planeEntry(p, { kind: 'moveBy', axis: 0 }, 1).origin).toEqual([1, 2, 3]);
    expect(planeEntry(p, { kind: 'moveBy', axis: 0 }, 1).view).toBe('left');
    const w = planeEntry(p, { kind: 'width' }, 20);
    expect([w.widthFt, w.heightFt]).toEqual([20, 10]);
    expect(w.origin).toEqual([0, 2, 3]);
    expect(w.view).toBe('left');
    const t = planeEntry(p, { kind: 'turn' }, 90);
    expect(t.view).toBeNull();
    t.origin.forEach((x, i) => expect(x).toBeCloseTo(p.origin[i]!, 9));
    // turned 90° about Z, counter-clockwise from above: its right, -y, becomes +x
    t.u.forEach((x, i) => expect(x).toBeCloseTo([1, 0, 0][i]!, 9));
    expect(() => planeEntry({ ...p, locked: true }, { kind: 'width' }, 20)).toThrow(/locked/);
    expect(() => planeEntry(p, { kind: 'width' }, 0)).toThrow();
  });

  it('a locked picture greys out its rows and says it is locked', () => {
    expect(heldBack('parts', false)).toBeNull();
    expect(heldBack('plane', false)).toBeNull();
    expect(heldBack('plane', true)).toBe(TEXT.reference.lockedTip);
  });

  it('elementEntryEdit moves the pick by the difference to the typed median', () => {
    const elements: api.MeshElements = { points: [[0, 0, 0], [2, 0, 0]] };
    const at = { part: 1, elements, median: [1, 0, 0] as api.Vec3, units: 'm' as const, live: {}, uv: 'keep' as const };
    const moved = (by: api.Vec3, o: { live?: api.Companion['symmetry']; uv?: 'keep' | 'correct' } = {}) => ({
      label: 'Move',
      edits: elementEdit(1, elements, api.translation(by), o.live ?? {}, o.uv ?? 'keep'),
    });
    const r = elementEntryEdit({ kind: 'median', axis: 0 }, '2', at);
    expect(r).toEqual(moved([2 * FEET_PER_METER - 1, 0, 0]));
    expect(r !== null && r !== 'bad' && r.edits).toHaveLength(1);
    expect(r !== null && r !== 'bad' && r.edits[0]!.op).toBe('moveElements');
    expect(elementEntryEdit({ kind: 'median', axis: 0 }, 'abc', at)).toBe('bad');
    // The same value: no step.
    expect(elementEntryEdit({ kind: 'median', axis: 0 }, String(1 / FEET_PER_METER), at)).toBeNull();
    expect(elementEntryEdit({ kind: 'moveBy', axis: 2 }, '0.5', at)).toEqual(moved([0, 0, 0.5 * FEET_PER_METER]));
    expect(elementEntryEdit({ kind: 'moveBy', axis: 2 }, '0', at)).toBeNull();
    // Live symmetry and Correct UVs go through elementEdit, as G does.
    const live: api.Companion['symmetry'] = { '1': { axis: 'x', at: 0, keep: 'positive' } };
    expect(elementEntryEdit({ kind: 'moveBy', axis: 1 }, '1 ft', { ...at, live, uv: 'correct' })).toEqual(moved([0, 1, 0], { live, uv: 'correct' }));
  });

  it('several edit-mode entries make one move, each worked out on the median the one before left', () => {
    const elements: api.MeshElements = { points: [[0, 0, 0], [2, 0, 0]] };
    const at = { part: 1, elements, median: [1, 0, 0] as api.Vec3, units: 'ft' as const, live: {}, uv: 'keep' as const };
    // Median x to 5, then Move by x 1: the median goes to 6, in one translation of 5 ft.
    const r = pickEntries([{ field: { kind: 'median', axis: 0 }, text: '5' }, { field: { kind: 'moveBy', axis: 0 }, text: '1' }, { field: { kind: 'moveBy', axis: 2 }, text: '2' }], at);
    expect(r.bad).toEqual([]);
    expect(r.edit).toEqual({ label: 'Move', by: [5, 0, 2], edits: elementEdit(1, elements, api.translation([5, 0, 2]), {}, 'keep') });
    expect(pickEntries([{ field: { kind: 'median', axis: 1 }, text: 'x' }, { field: { kind: 'moveBy', axis: 0 }, text: '1' }], at)).toEqual({ edit: null, bad: [0] });
    expect(pickEntries([{ field: { kind: 'median', axis: 0 }, text: '1' }], at)).toEqual({ edit: null, bad: [] });
  });
});

describe('pickScope', () => {
  it('names the part the pick is on, so a new pick on the same part keeps typed text', () => {
    expect(pickScope(true, 4)).toBe(pickScope(true, 4));
  });
  it('differs for another part, for no pick, and for leaving edit mode', () => {
    expect(pickScope(true, 4)).not.toBe(pickScope(true, 5));
    expect(pickScope(true, 4)).not.toBe(pickScope(true, undefined));
    expect(pickScope(true, 4)).not.toBe(pickScope(false, 4));
  });
});
