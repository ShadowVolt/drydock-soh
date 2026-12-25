// SPDX-License-Identifier: MIT
// The measure tool without the DOM: the points picked, the facts core's measureDesign gives for them (the same body as
// Claude's measure tool), where a click lands with and without Ctrl, and the readout's words.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { MeasureTool, boxNearPointer, facingAt, gridSnap, groundAt, measureCandidates, measurePoint, missedText } from '../src/renderer/model/measure-tool';
import { FEET_PER_METER } from '../src/renderer/core-root';
import { gridSnapOf } from '../src/shared/grid-snap';
import { TEXT } from '../src/shared/text';
import { sampleBytes } from './helpers/sample';
import { snapSkip } from '../src/renderer/view/part-flags';

const sampleDesign = api.loadDesign(sampleBytes());
/** Looking straight down at 100 px a foot, x to the right and y down the screen. */
const top100 = (p: api.Vec3): readonly [number, number] => [p[0] * 100, p[1] * 100];

describe('the measure tool', () => {
  it('two points give the distance and its parts, a third the angle at the second, a fourth starts over', () => {
    const m = new MeasureTool();
    expect(m.facts(sampleDesign)).toBeNull();
    m.click([0, 0, 0]);
    expect(m.facts(sampleDesign)).toBeNull();
    m.click([0, 4, 0]);
    expect(m.facts(sampleDesign)!.distance).toEqual(api.measureDesign(sampleDesign, { from: [0, 0, 0], to: [0, 4, 0] }).distance);
    expect(m.facts(sampleDesign)!.angle).toBeUndefined();
    m.click([3, 4, 0]);
    // the first leg's distance stays; the angle is at the second point
    expect(m.facts(sampleDesign)!.distance).toEqual(api.measureDesign(sampleDesign, { from: [0, 0, 0], to: [0, 4, 0] }).distance);
    expect(m.facts(sampleDesign)!.angle!.deg).toBeCloseTo(90, 9);
    expect(m.facts(sampleDesign)!.angle!.corner).toEqual([0, 4, 0]);
    m.click([1, 1, 1]);
    expect(m.points).toEqual([[1, 1, 1]]);
    // a click on nothing keeps the points; Esc (clear) is what empties them
    m.click(null);
    expect(m.points).toEqual([[1, 1, 1]]);
  });

  it('an angle with two points in one place gives the distance and no angle', () => {
    const m = new MeasureTool();
    m.click([0, 0, 0]);
    m.click([0, 4, 0]);
    m.click([0, 4, 0]);
    const f = m.facts(sampleDesign)!;
    expect(f.distance!.ft).toBe(4);
    expect(f.angle).toBeUndefined();
    m.clear();
    expect(m.points).toEqual([]);
  });

  it('with Ctrl the click snaps to the nearest point, then an edge, then a plane mark; without it, to the surface', () => {
    const near = { points: [[1, 0, 0]] as api.Vec3[], edges: [[[0, 2, 0], [4, 2, 0]]] as [api.Vec3, api.Vec3][], planeMarks: [[9, 9, 0]] as api.Vec3[] };
    const hit = { part: 1, point: [1.05, 0.02, 0] as api.Vec3, face: 0 };
    expect(measurePoint(hit, true, near, top100, [105, 2])).toEqual([1, 0, 0]);
    expect(measurePoint(hit, false, near, top100, [105, 2])).toEqual([1.05, 0.02, 0]);
    expect(measurePoint({ part: 1, point: [2.5, 1.97, 0], face: 0 }, true, { ...near, points: [] }, top100, [250, 197])).toEqual([2.5, 2, 0]); // onto the edge
    expect(measurePoint({ plane: 'ref-1', point: [8.95, 9.02, 0] }, true, { points: [], edges: [], planeMarks: [[9, 9, 0]] }, top100, [895, 902])).toEqual([9, 9, 0]);
    // nothing within 12 px: the surface point stays
    expect(measurePoint({ part: 1, point: [3, 5, 0], face: 0 }, true, near, top100, [300, 500])).toEqual([3, 5, 0]);
    expect(measurePoint(null, true, near, top100, [500, 500])).toBeNull();
    // with Ctrl from empty space just off the part: the nearest point, else the edge, still within 12 px
    expect(measurePoint(null, true, near, top100, [92, -6])).toEqual([1, 0, 0]);
    expect(measurePoint(null, true, { ...near, points: [] }, top100, [250, 208])).toEqual([2.5, 2, 0]);
    expect(measurePoint(null, false, near, top100, [92, -6])).toBeNull();
  });

  it("a part's box counts for Ctrl's snap when its screen box comes within 12 px of the pointer", () => {
    const box = { min: [0, 0, 0] as api.Vec3, max: [1, 1, 1] as api.Vec3 };
    const ahead = () => true;
    expect(boxNearPointer(box, top100, ahead, [50, 50])).toBe(true);
    expect(boxNearPointer(box, top100, ahead, [111, 50])).toBe(true); // 11 px off the right side
    expect(boxNearPointer(box, top100, ahead, [113, 50])).toBe(false);
    expect(boxNearPointer(box, top100, ahead, [-20, -20])).toBe(false);
    // a box partly behind the eye can't be put on screen: it counts
    expect(boxNearPointer(box, top100, (p) => p[0] < 1, [900, 900])).toBe(true);
  });

  it('measureCandidates asks for one sight test per press, whatever the candidates', () => {
    // 40 points on a circle 5 px round (100, 100), fanned from the first into one polygon face
    const ring = Array.from({ length: 40 }, (_, i) => [1 + 0.05 * Math.cos((i * Math.PI) / 20), 1 + 0.05 * Math.sin((i * Math.PI) / 20), 0] as api.Vec3);
    const vert = (pos: api.Vec3) => ({ pos: [...pos], uv: [0, 0], normal: [0, 0, 1], extra: new Uint8Array([0]) });
    const tris = ring.slice(1, -1).map((_, i) => [vert(ring[0]!), vert(ring[i + 2]!), vert(ring[i + 1]!)]);
    const faces = [{ type: 3, attr: new Uint8Array([0]), tris, edges: [] }] as unknown as api.Face[];
    const parts = [{ id: 1, faces, box: { min: [0.95, 0.95, 0] as api.Vec3, max: [1.05, 1.05, 0] as api.Vec3 } }];
    const calls: (readonly api.Vec3[])[] = [];
    const base = { parts, skip: new Set<number>(), references: [], px: [100, 100] as const, project: top100, inFront: () => true };
    const all = measureCandidates({ ...base, sight: (pts) => (calls.push(pts), () => true) });
    expect(calls.length).toBe(1);
    expect(all.points.length).toBe(40);
    for (const q of ring) expect(calls[0]!.some((c) => c[0] === q[0] && c[1] === q[1] && c[2] === q[2])).toBe(true);
    // a sight test hiding index 0 drops that point
    const some = measureCandidates({ ...base, sight: (pts) => (i) => i !== 0 || pts.length === 0 });
    expect(some.points.length).toBe(39);
    expect(some.points).not.toContainEqual(calls[0]![0]);
    // the edge and mark indices follow the points: keeping only the first edge's index keeps that edge alone
    const nEdges = all.edges.length;
    const nMarks = 5;
    expect(nEdges).toBeGreaterThan(1);
    const ref = { id: 'ref-1', file: 'a.png', view: null, origin: [1, 1, 0], u: [1, 0, 0], v: [0, 1, 0], widthFt: 0.02, heightFt: 0.02, shown: true } as unknown as api.ReferencePlane;
    const withRef = measureCandidates({ ...base, references: [ref], sight: () => () => true });
    const seeOnly = (k: number) => measureCandidates({ ...base, references: [ref], sight: () => (i) => i === k });
    const firstEdge = seeOnly(40);
    expect(firstEdge.points).toEqual([]);
    expect(firstEdge.planeMarks).toEqual([]);
    expect(firstEdge.edges).toEqual([withRef.edges[0]]);
    const lastEdge = seeOnly(40 + nEdges - 1);
    expect(lastEdge.edges).toEqual([withRef.edges[nEdges - 1]]);
    const firstMark = seeOnly(40 + nEdges);
    expect(firstMark.edges).toEqual([]);
    expect(firstMark.planeMarks).toEqual([withRef.planeMarks[0]]);
    expect(seeOnly(40 + nEdges + nMarks - 1).planeMarks).toEqual([withRef.planeMarks[nMarks - 1]]);
    expect(withRef.planeMarks.length).toBe(nMarks);
    // nothing near the pointer: no sight test at all
    let asked = 0;
    const none = measureCandidates({ ...base, px: [900, 900], sight: () => (asked++, () => true) });
    expect(asked).toBe(0);
    expect(none).toEqual({ points: [], edges: [], planeMarks: [] });
  });

  it("a hidden part's corner is no snap candidate; a locked part's is", () => {
    // Part 1 hidden, part 2 locked: two unit boxes side by side, 3 ft apart.
    const d = api.applyEdits(api.newDesign('spacecraft', 'T'), [
      api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) }),
      api.addPartOfType('Mesh', { faces: api.box([3, 0, 0], [4, 1, 1]) }),
      api.setPartFlags([1], { hidden: true }),
      api.setPartFlags([2], { locked: true }),
    ]).design;
    const parts = [1, 2].map((id) => ({ id, faces: api.getPart(d, id)!.faces as readonly api.Face[], box: { min: [id === 1 ? 0 : 3, 0, 0] as api.Vec3, max: [id === 1 ? 1 : 4, 1, 1] as api.Vec3 } }));
    const skip = snapSkip(d, null);
    const at = (px: readonly [number, number]) => measureCandidates({ parts, skip, references: [], px, project: top100, inFront: () => true, sight: () => () => true });
    // Over the hidden box's corner (1, 1): nothing to snap to.
    expect(at([100, 100])).toEqual({ points: [], edges: [], planeMarks: [] });
    // Over the locked box's corner (4, 1): its corner is a candidate.
    expect(at([400, 100]).points).toContainEqual([4, 1, 1]);
    // With nothing skipped the hidden box's corner would be one.
    expect(measureCandidates({ parts, skip: new Set(), references: [], px: [100, 100], project: top100, inFront: () => true, sight: () => () => true }).points).toContainEqual([1, 1, 1]);
  });

  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('the readout text is plain, in the shown unit', () => {
    for (const part of ['4.20 m', 'x 0.00', 'y 4.20', 'z 0.00']) expect(TEXT.measure.distance('4.20 m', '0.00', '4.20', '0.00')).toContain(part);
    expect(TEXT.measure.angle(90)).toBe('90.0°');
  });

  it("a click that found nothing says so: a plain one points to Ctrl, a Ctrl click doesn't offer Ctrl again", () => {
    expect(missedText(false)).toBe(TEXT.measure.missed);
    expect(missedText(true)).toBe(TEXT.measure.missedSnap);
  });

  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('only the plain click is pointed to Ctrl', () => {
    expect(missedText(false)).toMatch(/Ctrl/);
    expect(missedText(true)).not.toMatch(/Ctrl/);
  });
});

describe('the measure tool over empty space', () => {
  it('a ray that meets the ground lands there (z = 0); one that misses it lands on the plane through the target, facing the camera', () => {
    expect(groundAt([0, 0, 10], [0, 0.6, -0.8])).toEqual([0, 7.5, 0]);
    // looking up, or level, it never meets the ground
    expect(groundAt([0, 0, 10], [0, 0.6, 0.8])).toBeNull();
    expect(groundAt([0, 0, 10], [0, 1, 0])).toBeNull();
    // under the ground looking down it meets nothing ahead either
    expect(groundAt([0, 0, -5], [0, 0, -1])).toBeNull();
    // the target plane: the camera looks along -toward; the point is where the ray crosses the plane through the target
    const p = facingAt([0, -20, 5], [0, 1, 0], [0, 0, 5], [0, -1, 0]);
    expect(p).toEqual([0, 0, 5]);
    const q = facingAt([0, -20, 5], [0.6, 0.8, 0], [0, 0, 5], [0, -1, 0])!;
    expect(q[1]).toBeCloseTo(0, 12);
    expect(q[0]).toBeCloseTo(15, 12);
  });

  it('a click on nothing lands on the ground, else on the target plane; null only when both fail', () => {
    const none = { points: [], edges: [], planeMarks: [] };
    const empty = { ground: [2.3, 4.1, 0] as api.Vec3, facing: [9, 9, 9] as api.Vec3, step: 1 };
    expect(measurePoint(null, false, none, top100, [230, 410], empty)).toEqual([2.3, 4.1, 0]);
    expect(measurePoint(null, false, none, top100, [230, 410], { ...empty, ground: null })).toEqual([9, 9, 9]);
    expect(measurePoint(null, false, none, top100, [230, 410], { ...empty, ground: null, facing: null })).toBeNull();
    // a part or picture under the pointer wins over the ground
    expect(measurePoint({ part: 1, point: [1, 1, 1], face: 0 }, false, none, top100, [100, 100], empty)).toEqual([1, 1, 1]);
  });

  it('with Ctrl over the ground and nothing else in range, it snaps to the nearest grid crossing, however far', () => {
    const none = { points: [], edges: [], planeMarks: [] };
    // 100 px a foot: the crossing (2, 4) is 10 px from (2.06, 4.08)
    expect(measurePoint(null, true, none, top100, [206, 408], { ground: [2.06, 4.08, 0], facing: null, step: 1 })).toEqual([2, 4, 0]);
    // 30 px off any crossing and 4 px off the line x = 2: still the crossing, as Blender's increment snap rounds
    expect(measurePoint(null, true, none, top100, [204, 430], { ground: [2.04, 4.3, 0], facing: null, step: 1 })).toEqual([2, 4, 0]);
    // halfway between lines both ways: still a crossing
    expect(measurePoint(null, true, none, top100, [245, 455], { ground: [2.45, 4.55, 0], facing: null, step: 1 })).toEqual([2, 5, 0]);
    // a part's point in range still wins over the grid
    expect(measurePoint(null, true, { ...none, points: [[2.1, 4.1, 0]] }, top100, [206, 408], { ground: [2.06, 4.08, 0], facing: null, step: 1 })).toEqual([2.1, 4.1, 0]);
    // the target plane is never snapped to the grid
    expect(measurePoint(null, true, none, top100, [206, 408], { ground: null, facing: [2.06, 4.08, 3], step: 1 })).toEqual([2.06, 4.08, 3]);
  });

  it('a Ctrl-drag between two places off the grid measures a whole number of steps', () => {
    const none = { points: [], edges: [], planeMarks: [] };
    const m = FEET_PER_METER;
    const at = (p: api.Vec3): readonly [number, number] => [p[0] * 50 / m, p[1] * 50 / m];
    const land = (g: api.Vec3): api.Vec3 => measurePoint(null, true, none, at, at(g), { ground: g, facing: null, step: m })!;
    const tool = new MeasureTool();
    tool.drag(land([0.4 * m, -0.3 * m, 0]), land([8.3 * m, 0.35 * m, 0]));
    const ft = tool.facts(sampleDesign)!.distance!.ft;
    const a = tool.points[0]!;
    const b = tool.points[1]!;
    for (const v of [...a, ...b]) expect(v / m).toBeCloseTo(Math.round(v / m), 9);
    expect(ft / m).toBeCloseTo(8, 9);
  });

  it('a ground point lands on the grid size, not the snap step', () => {
    const none = { points: [], edges: [], planeMarks: [] };
    // The view pane passes gridSnap().gridFt as the step (never snapFt): grid 2 ft, so (2.9, 1.2) lands on (2, 2).
    const grid = gridSnapOf({ units: 'ft', grid: { sizeFt: 2, snapFt: 0.25 } });
    expect(measurePoint(null, true, none, top100, [290, 120], { ground: [2.9, 1.2, 0], facing: null, step: grid.gridFt })).toEqual([2, 2, 0]);
    const m = FEET_PER_METER;
    expect(gridSnap([1.02 * m, 2.01 * m, 0], m)).toEqual([m, 2 * m, 0]);
    expect(gridSnap([1.45 * m, 2.55 * m, 0], m)).toEqual([m, 3 * m, 0]);
  });

  it('a drag measures from the press to the release, and starts over from what was there', () => {
    const m = new MeasureTool();
    m.click([5, 5, 5]);
    m.drag([0, 0, 0], [0, 3, 4]);
    expect(m.points).toEqual([[0, 0, 0], [0, 3, 4]]);
    expect(m.facts(sampleDesign)!.distance!.ft).toBe(5);
    // a click after it gives the angle at the drag's end, as a third click does
    m.click([3, 3, 4]);
    expect(m.facts(sampleDesign)!.angle!.deg).toBeCloseTo(90, 9);
  });

  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('the status bar says both ways when the tool is picked', () => {
    expect(TEXT.measure.start).toMatch(/\bCtrl\b/); // it names the snap; the drag and the clicks are the words' to say
  });
});
