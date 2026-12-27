// SPDX-License-Identifier: MIT
// Edit mode on a body: what is picked, drawn and dragged (renderer/model/body/body-state.ts, body-topology.ts, body-drag.ts, coarse-part.ts, renderer/view/body-skin.ts). Over the
// page's host and a real document worker, with a camera and a scene and no canvas, so that everything in front of the eye or behind it counts as in sight. The topology's own
// rules go by nets written out here.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { questions } from '../src/shared/questions';
import { KEYMAP } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';
import type { Topology } from '../src/shared/packed-topology';
import type { MessageKind } from '../src/renderer/status-message';
import { worksOnNet } from '../src/renderer/model/body/body-state';
import { bodyTopology, cutEdges, drawnPlaces, isCutter, skinLines, storedOn, wayBetween } from '../src/renderer/model/body/body-topology';
import { coarsePart } from '../src/renderer/model/body/coarse-part';
import { confirmExtrude, edgeElements, endExtrude, extrudable, extrudedPoints, extrudeEdit, extrudeRun, pulledBy, showExtrude, type ExtrudeDrawn, type ExtrudeRun } from '../src/renderer/model/edge-extrude';
import { areasToHide, boxElements, boxShown, EditMode } from '../src/renderer/model/edit-mode';
import { EditSelection, edgesOfFace, inBox, nearestElement, pointsOfFace, topologyOf } from '../src/renderer/model/edit-selection';
import { elementEdit } from '../src/renderer/model/element-transform';
import { pickValue } from '../src/renderer/model/pick-rows';
import { bodyNow } from '../src/renderer/test-hooks';
import { EditOverlay } from '../src/renderer/view/edit-overlay';
import { ElementDrag } from '../src/renderer/view/element-drag';
import { pickNormal } from '../src/renderer/view/orientation';
import type { Selection } from '../src/renderer/view/picking';
import { ShipScene } from '../src/renderer/view/ship-scene';
import { LandingKeys } from '../src/renderer/view/landing-keys';
import { lockLines, TransformSession } from '../src/renderer/view/transform';
import { TransformChoices } from '../src/renderer/view/transform-choices';
import { ViewPane } from '../src/renderer/view/view-pane';
import { commitEditsOrReport } from '../src/renderer/workspaces';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { loopDoc } from './helpers/loop-host';

type V3 = api.Vec3;
type Px = [number, number];
const E = TEXT.model.body.edit;
const middle = (l: readonly (readonly number[])[]): V3 => [0, 1, 2].map((k) => l.reduce((s, p) => s + p[k]!, 0) / l.length) as unknown as V3;
const far = (a: readonly number[], b: readonly number[]): number => Math.hypot(...a.map((x, i) => x - b[i]!));

// ------------------------------------------------------------------ nets written out

/** What a body of flat areas looks like: points by id, areas by id with their rings counterclockwise from outside. A line's id is 100 and its place, unless `lines` has it; `bent` gives lines more places. */
function viewOf(points: Record<number, V3>, areas: Record<number, readonly number[]>, bent: Record<string, V3[]> = {}, soft: readonly string[] = []): api.BodyView {
  const [pointIds, areaIds] = [Object.keys(points).map(Number), Object.keys(areas).map(Number)];
  const at = (id: number): number => pointIds.indexOf(id);
  const pairs = [...new Set(areaIds.flatMap((a) => areas[a]!.map((p, i) => [p, areas[a]![(i + 1) % areas[a]!.length]!].sort((x, y) => x - y).join())))];
  const curves = pairs.map((k) => {
    const [a, b] = k.split(',').map(Number) as [number, number];
    return [points[a]!, ...(bent[k] ?? []), points[b]!];
  });
  const starts = (l: readonly { length: number }[]): Uint32Array => Uint32Array.from([0, ...l.map(((n) => (x) => (n += x.length))(0))]);
  // As stored faces, a triangle goes clockwise.
  const tris = areaIds.flatMap((a, f) => areas[a]!.slice(2).map((c, i) => ({ f, at: [areas[a]![0]!, c, areas[a]![i + 1]!].flatMap((p) => [...points[p]!]) })));
  return {
    positions: Float32Array.from(tris.flatMap((t) => t.at)), normals: new Float32Array(9 * tris.length), area: Uint32Array.from(tris.map((t) => t.f)),
    pointIds: Uint32Array.from(pointIds), points: Float64Array.from(pointIds.flatMap((p) => [...points[p]!])),
    lineIds: Uint32Array.from(pairs.map((k) => 100 + Number(k.replace(',', '')))), ends: Uint32Array.from(pairs.flatMap((k) => k.split(',').map((p) => at(Number(p))))),
    hard: Uint8Array.from(pairs.map((k) => (soft.includes(k) ? 0 : 1))), curves: Float64Array.from(curves.flat(2)), curveFrom: starts(curves),
    areaIds: Uint32Array.from(areaIds), rings: Uint32Array.from(areaIds.flatMap((a) => areas[a]!.map(at))), ringFrom: starts(areaIds.map((a) => areas[a]!)),
  };
}
const OWN = { part: 1, cut: null } as const;

/** Two squares side by side on the ground, looking up; the line between them, 2 to 3, bends upward by 1 ft in the middle. */
const flat: Record<number, V3> = { 1: [0, 0, 0], 2: [4, 0, 0], 3: [4, 4, 0], 4: [0, 4, 0], 5: [8, 0, 0], 6: [8, 4, 0] };
const twoAreas = { 11: [1, 2, 3, 4], 12: [2, 5, 6, 3] };
const two = bodyTopology(viewOf(flat, twoAreas, { '2,3': [[5, 1, 0], [5.5, 2, 0], [5, 3, 0]] }, ['2,3']), { of: OWN });
const line = (t: Topology, id: number): number => Array.from(t.ids!.lines).indexOf(id);
/** The ground seen from above, 10 px a foot. */
const above = (p: V3): Px => [10 * p[0], -10 * p[1]];

describe("a body's topology", () => {
  it('has a face for each area, an edge for each line, and is wound as stored faces are', () => {
    expect([two.points.length, two.edges.length, two.faces.length]).toEqual([6, 7, 2]);
    expect(two.areas).toEqual([11, 12]);
    expect(two.curves![line(two, 123)]).toHaveLength(5);
    expect(edgesOfFace(two, 0).map((e) => two.ids!.lines[e]).sort()).toEqual([112, 114, 123, 134]);
    expect([...pointsOfFace(two, 1)].map((p) => two.ids!.points[p]).sort()).toEqual([2, 3, 5, 6]);
    expect(pickNormal(two, 'faces', [0])).toEqual([0, 0, 1]);
    // The same square as stored faces: its normal is read the same way.
    expect(pickNormal(topologyOf(api.mesh([[0, 0, 0], [4, 0, 0], [4, 4, 0], [0, 4, 0]], [[0, 1, 2, 3]]) as api.Face[]), 'faces', [0])).toEqual([0, 0, 1]);
  });

  it('keeps an outline that a triangle of the area beside it crosses', () => {
    // A square with two triangles on its back, whose common line is the square's diagonal.
    const t = bodyTopology(viewOf({ 1: [0, 0, 0], 2: [4, 0, 0], 3: [4, 4, 1], 4: [0, 4, 0] }, { 11: [1, 2, 3, 4], 12: [1, 3, 2], 13: [1, 4, 3] }));
    expect(edgesOfFace(t, 0).map((e) => t.ids!.lines[e]).sort()).toEqual([112, 114, 123, 134]);
  });

  it('takes a line where it is drawn, by a click and by a box', () => {
    const near = (px: Px): number | null => {
      const e = nearestElement('edges', two, px, above, null, () => true, 6);
      return e === null ? null : two.ids!.lines[e]!;
    };
    expect(near([55, -20])).toBe(123);
    // Halfway between its points, where a straight one would be.
    expect(near([40, -20])).toBeNull();
    const box = (b: [number, number, number, number]): number[] => inBox('edges', two, b, above, () => true).map((e) => two.ids!.lines[e]!);
    expect(box([35, -45, 60, 5])).toEqual([123]);
    expect(box([35, -45, 52, 5])).toEqual([]);
    // One drawn across it takes it, where it crosses the curve.
    const crossing = (b: [number, number, number, number]): number[] => boxElements(new EditSelection(1, two, 'edges'), b, above, boxShown(true, new EditSelection(1, two, 'edges'), () => () => true)).map((e) => two.ids!.lines[e]!);
    expect(crossing([53, -22, 57, -18])).toEqual([123]);
    expect(crossing([38, -22, 42, -18])).toEqual([]);
  });

  it('takes a line in a box when more than half of it is in sight, and a straight one with both its ends', () => {
    const d = drawnPlaces(two)!;
    const [curve, straight] = [line(two, 123), line(two, 112)];
    const seen = (e: number, n: number): boolean => inBox('edges', two, [-10, -50, 90, 10], above, (i) => i < d.from[e]! + n && i >= d.from[e]!).includes(e);
    expect([seen(curve, 2), seen(curve, 3)]).toEqual([false, true]);
    expect([seen(straight, 1), seen(straight, 2)]).toEqual([false, true]);
  });

  it('takes an area in a box by its middle, whatever is in sight of its corners', () => {
    const d = drawnPlaces(two)!;
    const middles = (i: number): boolean => i >= d.middles;
    expect(inBox('faces', two, [0, -40, 40, 0], above, middles)).toEqual([0]);
    expect(inBox('faces', two, [0, -40, 40, 0], above, (i) => !middles(i))).toEqual([]);
  });

  it('names areas by their ids, and stored faces on them when asked', () => {
    const t = bodyTopology(viewOf(flat, twoAreas), { of: OWN, stored: () => [[4, 0], [2]] });
    const s = new EditSelection(1, t, 'faces');
    s.setMany([0], 'replace');
    expect(s.elements()).toEqual({ areas: [11] });
    expect(s.storedFaces()).toEqual([0, 4]);
    expect(s.ofStored([2, 7])).toEqual([1]);
    s.setMode('points');
    expect(s.elementsAs('faces')).toEqual({ areas: [11] });
    expect(s.storedFaces()).toEqual([0, 4]);
    // Hidden by areas.
    s.setMode('faces');
    expect(areasToHide(s, false)).toEqual([0]);
    expect(areasToHide(s, true)).toEqual([1]);
    // What works on nets gets the areas, any other tool what lies on them.
    const from = { edit: s, parts: [1], active: 1 };
    expect(pickValue('faces', { ...from, net: worksOnNet('pushPull') })).toEqual({ value: { areas: [11] }, words: TEXT.toolPanel.picked(1, 'face') });
    expect(pickValue('faces', { ...from, net: worksOnNet('shellPart') })).toEqual({ value: { faces: [0, 4] }, words: TEXT.toolPanel.picked(1, 'face') });
  });

  it('gives a curved line to a tool that knows no body as the edges it is drawn in', () => {
    const s = new EditSelection(1, two, 'edges');
    s.setMany([line(two, 123)], 'replace');
    const edges = (net: boolean): number => ((pickValue('edges', { edit: s, parts: [1], active: 1, net }) as { value: { edges: unknown[] } }).value.edges).length;
    expect([edges(true), edges(false)]).toEqual([1, 4]);
  });

  it('shows the sides of small faces that are on no line', () => {
    // Each square is two triangles: a diagonal each.
    expect(skinLines(bodyTopology(viewOf(flat, twoAreas))).length / 6).toBe(2);
    expect(skinLines(bodyTopology(viewOf(flat, twoAreas)), (f) => f === 0).length / 6).toBe(1);
  });

  it('draws a rail along its line', () => {
    expect(wayBetween(two, flat[3]!, flat[2]!)).toHaveLength(4);
    expect(wayBetween(two, flat[1]!, flat[3]!)).toEqual([[flat[1], flat[3]]]);
  });

  it('knows the faces of a cut and the edges round them', () => {
    const faces = api.box([0, 0, 0], [4, 4, 4]) as api.Face[];
    const t = topologyOf(faces);
    // One side is a cut's, the others lie on six areas.
    const on: api.BodyFaces = { area: Uint32Array.from(faces, (_, f) => (f === 2 ? 0 : 10 + f)), cut: Uint32Array.from(faces, (_, f) => (f === 2 ? 7 : 0)), cutArea: Uint32Array.from(faces, (_, f) => (f === 2 ? 5 : 0)) };
    const edges = cutEdges(t, on);
    expect(edges).toHaveLength(4);
    expect(new Set(edges.map((e) => e.step))).toEqual(new Set([7]));
    expect(storedOn(on, [12, 5, 10], null)).toEqual([[], [], [0]]);
    expect(storedOn(on, [5], 7)).toEqual([[2]]);
  });
});

describe('a pick on a body through a step', () => {
  it('stays by ids, wherever the step put it', () => {
    const lifted = bodyTopology(viewOf({ ...flat, 2: [4, 0, 9], 3: [4, 4, 9] }, twoAreas), { of: OWN });
    for (const [mode, i] of [['points', 1], ['edges', line(two, 123)], ['faces', 1]] as const) {
      const s = new EditSelection(1, two, mode);
      s.click(i, false);
      const id = (t: Topology, k: number): number => (mode === 'points' ? t.ids!.points : mode === 'edges' ? t.ids!.lines : t.areas!)[k]!;
      s.carryTo(lifted);
      expect(s.picked.map((k) => id(lifted, k))).toEqual([id(two, i)]);
      expect(s.active).toBe(s.picked[0]);
      s.carryTo(two);
      expect(s.picked).toEqual([i]);
    }
  });

  it('goes to the new line where the step says that its points went there', () => {
    const more = bodyTopology(viewOf({ ...flat, 7: [8, 0, 3], 8: [8, 4, 3] }, { ...twoAreas, 13: [5, 7, 8, 6] }), { of: OWN });
    const s = new EditSelection(1, two, 'edges');
    s.click(line(two, 156), false);
    s.carryTo(more, (p) => (p[0] === 8 ? [p[0], p[1], 3] : p));
    expect(s.picked.map((e) => more.ids!.lines[e])).toEqual([178]);
  });

  it('stays on the pieces of an area that was parted round its middle, and on no others', () => {
    const five: Record<number, V3> = { 1: [0, 0, 0], 2: [4, 0, 0], 3: [5, 3, 0], 4: [2, 5, 0], 5: [-1, 3, 0], 6: [2, -4, 0] };
    const was = bodyTopology(viewOf(five, { 11: [1, 2, 3, 4, 5], 12: [2, 1, 6] }), { of: OWN });
    const now = bodyTopology(viewOf({ ...five, 21: [2, 0, 0], 22: [4.5, 1.5, 0], 23: [3.5, 4, 0], 24: [0.5, 4, 0], 25: [-0.5, 1.5, 0], 26: [2, 2, 1] }, {
      31: [1, 21, 26, 25], 32: [2, 22, 26, 21], 33: [3, 23, 26, 22], 34: [4, 24, 26, 23], 35: [5, 25, 26, 24], 12: [2, 21, 1, 6],
    }), { of: OWN });
    const s = new EditSelection(1, was, 'faces');
    s.click(0, false);
    s.carryTo(now);
    expect(s.elements()).toEqual({ areas: [31, 32, 33, 34, 35] });
  });

  it('is not carried by ids to another body', () => {
    const other = bodyTopology(viewOf({ 1: [50, 0, 0], 2: [54, 0, 0], 3: [54, 4, 0], 4: [50, 4, 0] }, { 11: [1, 2, 3, 4] }), { of: { part: 1, cut: 9 } });
    expect(isCutter(other)).toBe(true);
    const s = new EditSelection(1, two, 'points');
    s.click(0, false);
    s.carryTo(other);
    expect(s.picked).toEqual([]);
  });
});

describe('the overlay on a body', () => {
  it('draws lines as curves, soft ones weaker, and fills an area on its skin', () => {
    const scene = new ShipScene({ texture: () => null, clear: () => {} });
    const overlay = new EditOverlay(scene);
    const s = new EditSelection(1, two, 'faces');
    s.setMany([1], 'replace');
    overlay.show(two, s, 'faces');
    expect(overlay.drawn).toEqual({ points: 0, edges: 7, faces: 2 });
    const lines = overlay.group.children.filter((o): o is THREE.LineSegments => o instanceof THREE.LineSegments);
    const drawn = lines.find((o) => o.geometry.getAttribute('color'))!.geometry;
    // Six straight lines, and one of four stretches.
    expect(drawn.getAttribute('position').count).toBe(2 * (6 + 4));
    s.none();
    overlay.show(two, s, 'faces');
    const color = (id: number): number => drawn.getAttribute('color').getX(2 * two.curves!.slice(0, line(two, id)).reduce((n, c) => n + c.length - 1, 0));
    expect(color(112)).toBeGreaterThan(color(123));
    // The small faces show with Show Triangles alone.
    const inner = (): number => lines.filter((o) => o.visible && !o.geometry.getAttribute('color')).reduce((n, o) => n + o.geometry.getAttribute('position').count / 2, 0);
    expect(inner()).toBe(0);
    overlay.show(two, s, 'faces', true);
    expect(overlay.group.children.filter((o) => o instanceof THREE.LineSegments && o.visible)).toHaveLength(2);
    overlay.dispose();
  });
});

// ------------------------------------------------------------------ over the host

describe('edit mode on a body', () => {
  let dom: ReturnType<typeof installFakeDom>;
  const rigs: { em: EditMode }[] = [];
  beforeEach(() => void (dom = installFakeDom()));
  afterEach(() => {
    for (const r of rigs.splice(0)) r.em.dispose();
    vi.unstubAllGlobals();
    dom.restore();
  });

  /** Edit mode on a new body (or on the part `edits` leave last), seen from `eye` toward `at`, 20 px a foot, 400 px square. */
  async function open(edits: readonly api.Edit[], o: { eye?: V3; at?: V3; part?: number } = {}) {
    const doc = loopDoc();
    const { host } = await doc.open(api.saveDesign(api.newDesign('spacecraft', 'T')), null);
    for (const e of edits) await host.edit('Add', [e]);
    const part = o.part ?? host.design.parts.at(-1)!.id;
    const scene = new ShipScene({ texture: () => null, clear: () => {} });
    scene.load(host.design);
    const size: Px = [400, 400];
    const camera = new THREE.OrthographicCamera(-10, 10, 10, -10, 0.1, 500);
    const look = (eye: V3, at: V3): void => {
      camera.up.set(0, 0, 1);
      camera.position.set(...eye);
      camera.lookAt(...at);
      camera.updateMatrixWorld(true);
    };
    look(o.eye ?? [2, -14, 29], o.at ?? [0, 0, 5]);
    const project = (p: readonly number[]): Px => {
      const v = new THREE.Vector3(p[0], p[1], p[2]).project(camera);
      return [((v.x + 1) / 2) * size[0], ((1 - v.y) / 2) * size[1]];
    };
    const viewport = {
      gl: null, cssSize: size, invalidate: () => undefined, placedCamera: () => camera, project, inFront: () => true,
      ray: (px: Px) => {
        const c = new THREE.Raycaster();
        c.setFromCamera(new THREE.Vector2((px[0] / size[0]) * 2 - 1, 1 - (px[1] / size[1]) * 2), camera);
        return c.ray.clone();
      },
    };
    const said: { text: string; kind: MessageKind }[] = [];
    const status = (text: string, kind: MessageKind = 'plain'): void => void said.push({ text, kind });
    const em = new EditMode({
      pane: { scene, viewport, element: new FakeEl('div'), pointer: null } as unknown as ConstructorParameters<typeof EditMode>[0]['pane'], host: () => host,
      parts: { ids: [part], active: part, click: () => undefined } as unknown as Selection, status, tell: () => undefined, units: () => 'm' as never, keymap: () => KEYMAP,
    });
    rigs.push({ em });
    host.onChange((_e, by, _said, record) => {
      scene.applyChange(host.design, record);
      em.onPartChanged(host.design, false, by);
    });
    em.toggle();
    expect(em.on).toBe(true);
    /** All that a drag asked for is drawn: the skin rests after a slow frame. */
    const drawn = (): Promise<void> => vi.waitFor(() => expect(em.bodyDrag['waiting']).toBeNull(), { timeout: 5_000 });
    const move = (by: V3): api.Edit[] => elementEdit(part, em.selection!.elements()!, api.translation(by) as api.Mat4, em.live(), 'keep', em.links());
    return { doc, viewport, host, scene, em, part, said, status, project, look, drawn, move, last: () => said.at(-1)! };
  }
  const cylinder = (): api.Edit => api.addBody(api.shapeBody('cylinder', [[0, 0, 0], 4, 10]));
  const box = (min: V3, max: V3): api.Edit => api.addBody(api.shapeBody('box', [min, max]));
  /** Places of the topology by number: its lines' and its areas' middles. */
  const placesOf = (t: Topology) => drawnPlaces(t)!;
  /** Of what `is` names, the one drawn lowest in the view, which is nearest to the eye that looks down. */
  const lowest = (is: readonly number[], px: (i: number) => Px): number => is.reduce((a, b) => (px(b)[1] > px(a)[1] ? b : a));

  it('picks points, lines and areas and not the faces between', async () => {
    const { em, project, part, host } = await open([cylinder()]);
    const t = em.selection!.topology;
    expect(em.body.subject).toEqual({ part, cut: null });
    expect([t.points.length, t.edges.length, t.faces.length]).toEqual([8, 12, 6]);
    expect(api.facesOf(host.design, part).length).toBeGreaterThan(6);
    const d = placesOf(t);
    // A place on a line between its points is no point.
    em.setMode('points');
    const curved = t.curves!.findIndex((c) => c.length > 4);
    em.clickAt(project(d.points[d.from[curved]! + Math.floor(t.curves![curved]!.length / 2)]!), false);
    expect(em.selection!.picked).toEqual([]);
    em.clickAt(project(t.points[0]!), false);
    expect(em.selection!.pickedCount).toBe(1);
    // The side in front is one area, whatever it is divided into.
    em.setMode('faces');
    const sides = [...t.faces.keys()].filter((f) => new Set(t.faces[f]!.map((p) => t.points[p]![2] > 5)).size === 2);
    expect(sides).toHaveLength(4);
    const side = lowest(sides, (f) => project(d.points[d.middles + f]!));
    em.clickAt(project(d.points[d.middles + side]!), false);
    expect(em.selection!.elements()).toEqual({ areas: [t.areas![side]] });
    expect(em.selection!.storedFaces().length).toBeGreaterThan(1);
    expect(bodyNow(em)).toMatchObject({ subject: { part, cut: null }, picked: { mode: 'faces', ids: [t.areas![side]] } });
    expect(bodyNow(em)!.points).toHaveLength(8);
  });

  it('a click near a curved line takes it where it is drawn', async () => {
    const { em, project } = await open([cylinder()]);
    const t = em.selection!.topology;
    em.setMode('edges');
    const mid = (e: number): V3 => t.curves![e]![Math.floor(t.curves![e]!.length / 2)]!;
    const curved = [...t.edges.keys()].filter((e) => t.curves![e]!.length > 4);
    expect(curved).toHaveLength(8);
    const e = lowest(curved, (i) => project(mid(i)));
    const [on, chord] = [project(mid(e)), project(middle(t.edges[e]!.map((i) => t.points[i]!)))];
    expect(far(on, chord)).toBeGreaterThan(14);
    em.clickAt([on[0], on[1] + 3], false);
    expect(em.selection!.picked).toEqual([e]);
    em.clickAt(chord, false);
    expect(em.selection!.picked).toEqual([]);
    // Alt+click takes the lines that run on into each other: the whole ring.
    em.loopAt(on, false);
    expect(em.selection!.pickedCount).toBe(4);
    expect(new Set(em.selection!.picked.flatMap((i) => t.edges[i]!.map((p) => t.points[p]![2])))).toEqual(new Set([t.points[t.edges[e]![0]]![2]]));
  });

  it('the pick is kept through an edit and its undo', async () => {
    const { em, host, move } = await open([cylinder()]);
    const t = em.selection!.topology;
    const top = t.points.flatMap((p, i) => (p[2] > 5 ? [i] : []));
    for (const mode of ['points', 'edges', 'faces'] as const) {
      em.setMode('points');
      em.selection!.setMany(top, 'replace');
      em.setMode(mode);
      const was = bodyNow(em)!;
      expect(was.picked.ids).toHaveLength(mode === 'faces' ? 1 : 4);
      // Nothing is said of where its points go, as with a step of Claude's.
      await host.edit('Move', move([1, 0, 2]));
      expect(bodyNow(em)!.picked).toEqual(was.picked);
      expect(bodyNow(em)!.points).not.toEqual(was.points);
      await host.undo();
      expect(bodyNow(em)).toEqual(was);
    }
  });

  it('a drag draws the skin the edit will make', async () => {
    const { em, host, scene, part, move, drawn } = await open([cylinder()]);
    em.setMode('points');
    em.selection!.click(em.selection!.topology.points.findIndex((p) => p[2] > 5), false);
    const before = em.body.view;
    for (const x of [0.2, 0.5, 1]) em.bodyDrag.to(() => move([x, 0, x]));
    await drawn();
    // In place of the part, which waits behind it; the net itself is as it was.
    expect(scene.behindPreview(part)).toBe(true);
    expect(em.body.view).toBe(before);
    const [shape, view] = [em.body.ahead!, em.body.aheadView!];
    expect(view.positions).not.toEqual(before!.positions);
    const edits = em.body.commits(move([1, 0, 1]));
    em.bodyDrag.end(true);
    expect(scene.behindPreview(part)).toBe(true);
    await host.edit('Move', edits);
    // It has landed: the part shows again, and is what was drawn.
    expect(scene.behindPreview(part)).toBe(false);
    expect(em.body.ahead).toBeNull();
    expect(em.body.shape!.points).toEqual(shape.points);
    expect(em.body.view!.positions).toEqual(view.positions);
    expect(em.body.view!.normals).toEqual(view.normals);
  });

  it('a frame that cannot be made leaves the last one', async () => {
    const { em, scene, part, move, drawn } = await open([cylinder()]);
    const warned = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    em.selection!.click(0, false);
    em.bodyDrag.to(() => move([0, 0, 1]));
    await drawn();
    const good = em.body.aheadView;
    expect(good).not.toBeNull();
    em.bodyDrag.to(() => elementEdit(part, { points: [[99, 99, 99]] }, api.translation([1, 0, 0]) as api.Mat4, {}, 'keep'));
    await drawn();
    expect(em.body.aheadView).toBe(good);
    expect(scene.behindPreview(part)).toBe(true);
    em.bodyDrag.end();
    expect([em.body.ahead, scene.behindPreview(part)]).toEqual([null, false]);
    warned.mockRestore();
  });

  it('a refused edit puts everything back and says why', async () => {
    const { em, host, scene, part, move, drawn, status, last } = await open([cylinder()]);
    em.selection!.click(0, false);
    const was = bodyNow(em);
    em.bodyDrag.to(() => move([0, 0, 1]));
    await drawn();
    em.bodyDrag.end(true);
    const bad = (): api.Edit[] => elementEdit(part, { points: [[99, 99, 99]] }, api.translation([1, 0, 0]) as api.Mat4, {}, 'keep');
    const refused = await commitEditsOrReport(host, em.body.step('Move'), () => em.body.commits(bad()), em.body.putBack(status));
    em.bodyDrag.end();
    expect(refused).not.toBeNull();
    expect(last().kind).toBe('problem');
    expect(last().text.startsWith(E.putBack(''))).toBe(true);
    expect(last().text.length).toBeGreaterThan(E.putBack('').length + 10);
    expect([bodyNow(em), em.body.ahead, scene.behindPreview(part)]).toEqual([was, null, false]);
  });

  it('extruded lines and a slide are drawn by the edit as well', async () => {
    const { em, part, drawn } = await open([cylinder()]);
    em.setMode('faces');
    const top = em.selection!.topology.faces.findIndex((c) => c.every((p) => em.selection!.topology.points[p]![2] > 5));
    await em.stepWithPickBack(em.selection!, 'Delete', () => api.handEdits([api.deleteElements(part, { areas: [em.selection!.topology.areas![top]!] })], { symmetry: {}, links: {} }));
    const s = em.selection!;
    em.setMode('edges');
    s.setMany(s.topology.edges.flatMap((e, i) => (e.every((p) => s.topology.points[p]![2] > 5) ? [i] : [])), 'replace');
    expect(s.pickedCount).toBe(4);
    em.bodyDrag.to(() => extrudeEdit(part, edgeElements(s.topology, s.picked.map((e) => s.topology.edges[e]!)), [0, 0, 2], em.live(), em.links()));
    await drawn();
    expect(em.body.aheadView!.areaIds.length).toBe(s.topology.areas!.length + 4);
    em.bodyDrag.end();
    // The rails go from point to point, not to the next of the small faces.
    const c = coarsePart(s.topology);
    expect([...c.points].sort((a, b) => a - b)).toEqual([...s.topology.points.keys()]);
    const up = s.topology.edges.findIndex(([a, b]) => s.topology.points[a]![2] !== s.topology.points[b]![2]);
    const [a, b] = s.topology.edges[up]!;
    const rails = questions.slide(c.on, c.part, { points: [[...s.topology.points[a]!] as V3] })!;
    expect(Array.from({ length: rails.to.length / 3 }, (_, i) => far(rails.to.subarray(3 * i, 3 * i + 3) as unknown as number[], s.topology.points[b]!)).some((x) => x < 1e-6)).toBe(true);
  });

  describe('E on picked faces', () => {
    const hull = api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [4, 10, 4]) });
    /** A session as the view begins one for `run`, seen from the right (+x): a pixel is a foot, y to the right and z up. */
    const session = (run: ExtrudeRun): TransformSession =>
      new TransformSession({
        mode: 'move', ids: [run.part], pivot: middle(extrudedPoints(run)), viewRight: [0, 1, 0], viewUp: [0, 0, 1], viewToward: [1, 0, 0], ftPerPx: 1, pivotPx: [0, 0], startPx: [0, 0],
        units: 'm', snapFt: 1, called: TEXT.extrude.step, ...('way' in run ? { along: run.way } : {}),
      });
    /** The end at y = 10 of a part, picked, and E pressed. */
    async function pressed(edit: api.Edit) {
      const rig = await open([edit]);
      const { em, host } = rig;
      const end = (): number => em.selection!.topology.faces.findIndex((f) => f.every((p) => em.selection!.topology.points[p]![1] > 9));
      em.setMode('faces');
      em.selection!.click(end(), false);
      const run = (): ExtrudeRun => extrudeRun(em.selection!, extrudable(em.selection!) as { faces: number[] });
      const asked: (readonly api.Edit[])[] = [];
      const log = { ended: 0 };
      const show: ExtrudeDrawn = { strip: { set: () => undefined }, ahead: { to: (edits) => void asked.push(edits()), end: () => void log.ended++ } };
      /** How far along y the part goes, how many points it has. */
      const now = () => {
        const faces = api.getPart(host.design, rig.part)!.faces as api.Face[];
        const ys = faces.flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos[1])));
        return { far: Math.max(...ys), points: em.selection!.topology.points.length };
      };
      const picked = (): number[][] => em.selection!.picked.flatMap((f) => pointsOfFace(em.selection!.topology, f)).map((p) => [...em.selection!.topology.points[p]!].map((x) => Math.round(x * 1e4) / 1e4));
      return { ...rig, run, asked, log, show, now, picked };
    }
    const FT = 1 / 0.3048;

    it.each([['a body', box([0, 0, 0], [4, 10, 4])], ['plain faces', hull]] as const)('%s: follows the pointer straight out, is one undo step with a new segment, and the end stays picked', async (_, edit) => {
      const { em, host, run, now, picked, status, last } = await pressed(edit);
      const s = session(run());
      s.pointer([3, -7], { ctrl: false, shift: false });
      // Up the screen counts nothing.
      expect(pulledBy(s)).toEqual({ offset: [0, 3, 0], out: true });
      expect(s.status()).toBe(TEXT.transform.free(TEXT.extrude.step, `${(3 / FT).toFixed(2)} m`));
      const before = host.mark;
      await confirmExtrude(em, run(), pulledBy(s), status);
      expect(last().text).toBe(TEXT.extrude.madeFaces(1));
      expect(now()).toEqual({ far: 13, points: 12 });
      expect(em.selection!.pickedCount).toBe(1);
      expect(picked().every((p) => p[1] === 13)).toBe(true);
      // E again goes on from there; each is a step of its own.
      await confirmExtrude(em, run(), { offset: [0, 1, 0], out: true }, status);
      expect(now()).toEqual({ far: 14, points: 16 });
      await host.undo();
      await host.undo();
      expect(host.mark).toBe(before);
      expect(now()).toEqual({ far: 10, points: 8 });
      expect(picked().every((p) => p[1] === 10)).toBe(true);
    });

    it('takes a typed length, an axis, and goes straight out again when the axis is let go', async () => {
      const { run } = await pressed(box([0, 0, 0], [4, 10, 4]));
      const s = session(run());
      s.pointer([3, -7], { ctrl: false, shift: false });
      for (const typed of ['2']) s.modal({ typed });
      const near = (o: api.Vec3): void => pulledBy(s).offset.forEach((x, i) => expect(x).toBeCloseTo(o[i]!, 9));
      near([0, 2 * FT, 0]);
      expect(s.status()).toBe(TEXT.transform.free(TEXT.extrude.step, '2 m'));
      // Z, though the way out is kept as the third axis of a frame of its own.
      s.modal('axisZ');
      near([0, 0, 2 * FT]);
      expect([pulledBy(s).out, lockLines(s.lock)]).toEqual([false, [{ axis: 2, dir: [0, 0, 1] }]]);
      s.modal({ typed: 'Backspace' });
      near([0, 0, 7]);
      s.modal('axisZ');
      expect(pulledBy(s)).toEqual({ offset: [0, 3, 0], out: true });
    });

    it('an axis pulls it that way, and a way along its own edge is refused with nothing changed', async () => {
      const { em, host, part, run, now, status, last } = await pressed(api.addBody(api.shapeBody('wedge', [[0, 0, 0], [4, 10, 4], 'y+'])));
      // The slope of a wedge faces up and along y: straight up it stays over its floor.
      const place = (p: number): V3 => em.selection!.topology.points[p]! as V3;
      const slope = em.selection!.topology.faces.findIndex((f) => f.length === 4 && f.some((p) => place(p)[1] < 1) && f.some((p) => place(p)[2] > 3));
      em.selection!.click(slope, false);
      await confirmExtrude(em, run(), { offset: [0, 0, 2], out: false }, status);
      expect(now().far).toBeCloseTo(10, 6);
      expect(Math.max(...em.selection!.topology.points.map((p) => p[2]!))).toBeCloseTo(6, 6);
      const mark = host.mark;
      await confirmExtrude(em, run(), { offset: [2, 0, 0], out: false }, status);
      expect([host.mark, last().kind, api.getPart(host.design, part) !== null]).toEqual([mark, 'problem', true]);
    });

    it('called off, or put down where it was, it leaves nothing behind', async () => {
      for (const edit of [box([0, 0, 0], [4, 10, 4]), hull]) {
        const { em, host, scene, part, run, asked, log, show, status, drawn, now } = await pressed(edit);
        const [mark, was] = [host.mark, now()];
        const r = run();
        showExtrude(em, r, { offset: [0, 3, 0], out: true }, show);
        await drawn();
        // What is drawn is what a click would make: on plain faces the worker is asked for it.
        if (em.bodyDrag.on) expect(em.body.aheadView!.areaIds.length).toBe(10);
        else expect(asked.at(-1)!.map((e) => e.op)).toEqual(['pushPull']);
        endExtrude(em, r, show);
        expect([em.body.ahead, scene.behindPreview(part), log.ended]).toEqual([null, false, 1]);
        await confirmExtrude(em, r, { offset: [0, 0, 0], out: true }, status);
        expect([host.mark, now(), em.selection!.pickedCount]).toEqual([mark, was, 1]);
      }
    });

    /** The view's own way of keys and steps over `rig`, without its canvas: E and S start as their actions do, and every key comes by the window. */
    function keyed(rig: Awaited<ReturnType<typeof pressed>>) {
      const { em, host, status, viewport, scene, show } = rig;
      const page = new EventTarget();
      (globalThis as unknown as { window: EventTarget }).window = page;
      for (const k of ['HTMLTextAreaElement', 'HTMLSelectElement', 'HTMLElement']) vi.stubGlobal(k, class {});
      const nothing = (): void => undefined;
      const view = Object.assign(Object.create(ViewPane.prototype) as object, {
        edit: em, host, scene, drawn: show, transform: null, elements: null, extruding: null, subject: null, dup: null, held: null, tiled: null, lastPx: null, named: false, ungrab: nothing,
        ctx: { status, units: () => 'm', keymap: () => KEYMAP, gridSnap: () => ({ snapFt: 1, gridFt: 1 }), choices: new TransformChoices() },
        viewport: { ...viewport, feetPerPixelAt: () => 0.05, basis: () => ({ right: [0, 1, 0], up: [0, 0, 1], toward: [1, 0, 0] }) },
        extras: { begin: () => ({}), show: nothing, end: nothing }, gizmo: { setHover: nothing }, tip: { hide: nothing }, marks: { userActed: nothing }, frames: () => undefined, grabPointer: nothing, tilesFor: nothing,
      }) as unknown as Pick<ViewPane, 'key' | 'extrude' | 'start'> & { transform: TransformSession | null; landingKeys: LandingKeys };
      view.landingKeys = new LandingKeys(() => view.transform !== null);
      const passed: string[] = [];
      page.addEventListener('keydown', (e) => {
        const k = e as KeyboardEvent;
        if (view.key(k)) return;
        passed.push(k.code);
        if (k.code === 'KeyE') view.extrude(extrudable(em.selection!) as { faces: number[] });
        if (k.code === 'KeyS') view.start('scale');
      });
      const press = (...codes: string[]): void => {
        for (const code of codes) page.dispatchEvent(Object.assign(new Event('keydown', { cancelable: true }), { code, ctrlKey: false, shiftKey: false, altKey: false, metaKey: false }));
      };
      return { view, press, passed };
    }
    const plainAlike = async () => {
      const rig = await pressed(hull);
      await rig.host.companionEdit(api.setLiveSymmetry(rig.part, { axis: 'y', at: 5, keep: 'positive' }));
      return { ...rig, ...keyed(rig) };
    };

    it('keys pressed before the step has landed wait for it, and then work on what it made', async () => {
      const { doc, em, press, passed, now, picked, host } = await plainAlike();
      const mark = host.mark;
      doc.holdPage();
      press('KeyE', 'Digit2', 'Enter', 'KeyS', 'Period', 'Digit5', 'Enter', 'KeyE', 'Digit1', 'Enter');
      expect([passed, host.mark]).toEqual([['KeyE'], mark]);
      doc.releasePage();
      // Each step but the first came of keys that were held, those of the third twice.
      await vi.waitFor(() => expect(now().far).toBeCloseTo(10 + 3 * FT, 3));
      expect(passed).toEqual(['KeyE', 'KeyS', 'KeyE']);
      const ends = em.selection!.topology.points.filter((p) => Math.abs(p[1]! - 5) > 5 + 2.5 * FT);
      // Both ends, each half as wide as the box was.
      expect(ends).toHaveLength(8);
      for (const p of ends) expect([Math.abs(p[0]! - 2), Math.abs(p[2]! - 2)].map((x) => Math.round(x * 1e4) / 1e4)).toEqual([1, 1]);
      expect(em.selection!.pickedCount).toBe(1);
      expect(picked().every((p) => p[1]! > 10)).toBe(true);
    });

    it('a refused step lets the keys go, and so do another design and a lost worker', async () => {
      const { doc, view, press, passed, host, last } = await plainAlike();
      const mark = host.mark;
      doc.holdPage();
      // Along its own edge.
      press('KeyE', 'KeyX', 'Digit2', 'Enter', 'KeyA', 'KeyB');
      expect(passed).toEqual(['KeyE']);
      doc.releasePage();
      await vi.waitFor(() => expect(passed).toEqual(['KeyE', 'KeyA', 'KeyB']));
      expect([last().kind, host.mark]).toEqual(['problem', mark]);
      press('KeyC');
      expect(passed.at(-1)).toBe('KeyC');
      // Another design is shown before the answer.
      doc.holdPage();
      press('KeyE', 'Digit2', 'Enter', 'KeyD');
      expect(passed.at(-1)).toBe('KeyE');
      view.landingKeys.forget();
      press('KeyF');
      expect(passed.slice(-2)).toEqual(['KeyE', 'KeyF']);
      doc.releasePage();
      await vi.waitFor(() => expect(host.mark).not.toBe(mark));
      doc.holdPage();
      press('KeyE', 'Digit2', 'Enter', 'KeyG');
      expect(passed.at(-1)).toBe('KeyE');
      doc.loseWorker('gone');
      await vi.waitFor(() => expect(passed.at(-1)).toBe('KeyG'));
    });

    it('sends nothing when the faces were numbered anew meanwhile', async () => {
      const { em, host, part, run, status, last } = await pressed(hull);
      const r = run();
      await host.edit('Other', [api.pushPull(part, { faces: [0] }, { distance: 1 })]);
      const mark = host.mark;
      await confirmExtrude(em, r, { offset: [0, 2, 0], out: true }, status);
      expect([host.mark, last().text]).toEqual([mark, TEXT.extrude.changed]);
    });

    it('with symmetry the other side follows', async () => {
      const rig = await open([api.addBody(api.shapeBody('box', [[-4, 0, 0], [4, 10, 4]]), { alike: true })]);
      const { em, host, part, status } = rig;
      em.setMode('faces');
      const side = em.selection!.topology.faces.findIndex((f) => f.every((p) => em.selection!.topology.points[p]![0] > 3));
      em.selection!.click(side, false);
      await confirmExtrude(em, extrudeRun(em.selection!, { faces: [...em.selection!.picked] }), { offset: [2, 0, 0], out: true }, status);
      const xs = api.getPart(host.design, part)!.faces.flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos[0])));
      expect([Math.min(...xs), Math.max(...xs)]).toEqual([-6, 6]);
      expect(em.selection!.topology.points.length).toBe(16);
    });
  });

  it('a proportional move reaches the points of the body', async () => {
    const { em, host, part } = await open([cylinder()]);
    em.selection!.click(0, false);
    const s = em.selection!;
    const el = new ElementDrag({
      part, t: s.topology, elements: s.elements()!, points: s.pointIndices(), flip: null, islands: null, edit: em, on: () => ({ design: host.design, companion: host.companion }),
      proportional: () => ({ on: true, reachFt: 100, shape: 'smooth', connected: false }),
    });
    const reached = el.reached({ slide: null, aimAgain: () => undefined } as never)!;
    expect(reached.count).toBe(8);
    expect(reached.shares[0]).toBe(1);
  });

  it("a cut's wall opens its cutter", async () => {
    // A block 12 ft wide and 4 high, with a pocket 4 ft wide and 2 deep in its top.
    const { em, host, part, project, last, move, drawn, scene } = await open([box([-6, -6, 0], [6, 6, 4]), box([-2, -2, 2], [2, 2, 6]), api.cutPart(1, { part: 2 }, { mode: 'pocket', keepCutter: false })], { eye: [0.5, -4, 40], at: [0, 0, 2], part: 1 });
    const [row] = api.cutsOf(host.design, host.companion, part);
    expect(row).toMatchObject({ open: true, fits: true });
    expect(em.selection!.topology.cuts!.length).toBeGreaterThan(7);
    em.setMode('faces');
    em.clickAt(project([0, 0, 2]), false);
    expect(em.body.subject).toEqual({ part, cut: row!.step });
    expect(last().text).toBe(E.cutOpened);
    // The floor that was clicked is picked: the cutter's lower side.
    const t = em.selection!.topology;
    expect(isCutter(t)).toBe(true);
    expect(em.selection!.pickedCount).toBe(1);
    for (const p of t.faces[em.selection!.picked[0]!]!) expect(t.points[p]![2]).toBeCloseTo(2, 6);
    // Its drag moves the see-through body, and the ship stays as it is until it is let go.
    em.bodyDrag.to(() => move([0, 0, -1]));
    await drawn();
    expect(scene.behindPreview(part)).toBe(false);
    const ahead = em.body.ahead!;
    const edits = em.body.commits(move([0, 0, -1]));
    expect(JSON.stringify(edits)).toContain('"setCutter"');
    expect(em.body.step('Move')).toBe(E.cutStep);
    await host.edit(em.body.step('Move'), edits);
    expect(em.body.subject).toEqual({ part, cut: row!.step });
    expect(em.body.shape!.points.map((p) => p.id)).toEqual(ahead.points.map((p) => p.id));
    expect(em.selection!.pickedCount).toBe(1);
    // The part has a deeper well now.
    expect(Math.min(...api.facesOf(host.design, part).flatMap((f) => f.tris.flat()).filter((c) => Math.abs(c.pos[0]) < 3 && Math.abs(c.pos[1]) < 3).map((c) => c.pos[2]))).toBeCloseTo(1, 4);
    // A click on the hull goes back.
    em.clickAt(project([5, 5, 4]), false);
    expect(em.body.subject).toEqual({ part, cut: null });
    expect(last().text).toBe(E.bodyAgain);
    expect(em.selection!.pickedCount).toBe(1);
    // In points and lines the rim opens it too.
    em.setMode('edges');
    em.clickAt(project([2, 0, 4]), false);
    expect(em.body.subject!.cut).toBe(row!.step);
    // The step is undone twice over: the cut goes, and with it what was open.
    await host.undo();
    await host.undo();
    expect(em.body.subject).toEqual({ part, cut: null });
  });

  it('opens from the list of cuts, and only what can be opened', async () => {
    const { em, host, part } = await open([box([-6, -6, 0], [6, 6, 4]), box([-2, -2, 2], [2, 2, 6]), api.cutPart(1, { part: 2 }, { mode: 'pocket', keepCutter: false })], { part: 1 });
    const step = api.cutsOf(host.design, host.companion, part)[0]!.step;
    const told: string[] = [];
    const off = em.body.onChange((what) => void told.push(what));
    expect(em.body.open({ part, cut: step })).toBe(true);
    expect(em.body.open({ part, cut: step })).toBe(true);
    expect(em.body.open({ part, cut: 99999 })).toBe(false);
    expect(em.body.subject).toEqual({ part, cut: step });
    expect(told).toEqual(['subject']);
    off();
    em.toggle();
    expect(em.body.subject).toBeNull();
  });

  it("a form's cut opens from the list too, is changed there, and the form is worked on by its faces again", async () => {
    const form = api.addSectionLoft({ axis: 'y', sections: [-10, 10].map((at) => ({ at, profile: [[0, -6], [4, -6], [4, 6], [0, 6]] })) } as api.SectionLoftSpec);
    const { em, host, part } = await open([form, box([-2, -2, 2], [2, 2, 6]), api.cutPart(1, { part: 2 }, { mode: 'pocket', keepCutter: false })], { part: 1 });
    expect(em.body.subject).toBeNull();
    const [row] = api.cutsOf(host.design, host.companion, part);
    expect(row).toMatchObject({ step: 1, open: true });
    expect(em.body.open({ part, cut: 1 })).toBe(true);
    expect([em.body.subject, isCutter(em.selection!.topology), em.selection!.topology.points.length]).toEqual([{ part, cut: 1 }, true, 8]);
    em.setMode('faces');
    const t = em.selection!.topology;
    em.selection!.click(t.faces.findIndex((f) => f.every((p) => Math.abs(t.points[p]![2] - 2) < 1e-6)), false);
    const lower = api.moveElements(part, em.selection!.elements()!, api.translation([0, 0, -1]));
    await host.edit(em.body.step('Move'), em.body.commits(api.handEdits([lower], host.companion)));
    expect(em.body.subject).toEqual({ part, cut: 1 });
    const floor = (): number => Math.min(...api.facesOf(host.design, part).flatMap((f) => f.tris.flat()).filter((c) => Math.abs(c.pos[0]) < 3 && Math.abs(c.pos[1]) < 3).map((c) => c.pos[2]));
    expect(floor()).toBeCloseTo(1, 4);
    // Back to the form, which has no net of its own.
    expect(em.body.open({ part, cut: null })).toBe(true);
    expect([em.body.subject, isCutter(em.selection!.topology)]).toEqual([null, false]);
    // Taken out while it is open, it closes.
    expect(em.body.open({ part, cut: 1 })).toBe(true);
    await host.edit('Remove Cut', [api.setCutter(part, 1, null)]);
    expect([em.body.subject, api.cutsOf(host.design, host.companion, part)]).toEqual([null, []]);
  });

  it('with both halves alike a click on either side takes what is under it', async () => {
    const { em, host, project, part } = await open([box([-3, -3, 0], [3, 3, 6])], { eye: [-30, 0, 3], at: [0, 0, 3] });
    await host.companionEdit(api.setLiveSymmetry(part, { axis: 'x', at: 0, keep: 'positive' }));
    em.setMode('faces');
    em.clickAt(project([-3, 0, 3]), false);
    const s = em.selection!;
    expect(s.pickedCount).toBe(1);
    expect(s.topology.faces[s.picked[0]!]!.map((i) => s.topology.points[i]![0])).toEqual([-3, -3, -3, -3]);
    expect(em.elementTarget(project([-3, 0, 3]))).toMatchObject({ picked: true, far: false });
    // Pulled out by its own side, both go.
    const edits = api.handEdits([api.pushPull(part, s.elements() as api.FaceSelector, { distance: 1 })], { symmetry: em.live(), links: em.links() });
    const xs = api.bodyAfter(em.body.shape!, edits[0]!).points.map((p) => api.applyPoint(em.body.shape!.frame, p.at)[0]);
    expect([Math.min(...xs), Math.max(...xs)].map((x) => +x.toFixed(6))).toEqual([-4, 4]);
  });

  it("loop cut's hover draws the ring that the cut will make", async () => {
    const { em, project } = await open([cylinder()]);
    const t = em.selection!.topology;
    const upright = [...t.edges.keys()].filter((e) => t.points[t.edges[e]![0]]![2] !== t.points[t.edges[e]![1]]![2]);
    const e = lowest(upright, (i) => project(middle(t.curves![i]!)));
    const drew = vi.spyOn(em['overlay'], 'cuts');
    em.hoverLoop(project(middle(t.curves![e]!)), { count: 1 });
    const lines = drew.mock.calls.at(-1)![0]!;
    expect(lines.length).toBeGreaterThan(8);
    for (const p of lines.flat()) {
      expect(p[2]).toBeCloseTo(5, 6);
      expect(Math.hypot(p[0], p[1])).toBeCloseTo(4, 1);
    }
    // Three of them, however slow this machine is.
    const clock = vi.spyOn(performance, 'now').mockReturnValue(0);
    em.redrawLoop({ count: 3 });
    clock.mockRestore();
    expect(new Set(drew.mock.calls.at(-1)![0]!.flat().map((p) => p[2].toFixed(3)))).toEqual(new Set(['2.500', '5.000', '7.500']));
  });

  it('a drag along a face seen at a slant goes out with its normal', async () => {
    const { em, project, look } = await open([api.addPartOfType('Hull', { faces: api.box([-2, -2, -2], [2, 2, 2]) })], { eye: [30, -30, 20], at: [0, 0, 0] });
    look([30, -30, 20], [0, 0, 0]);
    em.setMode('faces');
    em.clickAt(project([2, 0, 0]), false);
    const [from, to] = [project([2, 0, 0]), project([3, 0, 0])];
    const { along } = em.dragFrame()!;
    expect(along![0]).toBeCloseTo(to[0] - from[0], 3);
    expect(along![1]).toBeCloseTo(to[1] - from[1], 3);
  });

  it('a part without a net works as before', async () => {
    const { em, part, scene, move, host } = await open([api.addPartOfType('Hull', { faces: api.box([-2, -2, -2], [2, 2, 2]) })]);
    expect([em.body.subject, em.body.topology, em.body.shape, em.bodyDrag.on, bodyNow(em)]).toEqual([null, null, null, false, null]);
    const s = em.selection!;
    expect([s.topology.areas, s.topology.curves, s.topology.of]).toEqual([undefined, undefined, undefined]);
    em.setMode('faces');
    s.click(0, false);
    expect(s.elements()).toEqual({ faces: [0] });
    expect(s.storedFaces()).toEqual([0]);
    expect(em.elementsView()).toMatchObject({ part, mode: 'faces', selector: { faces: [0] }, count: 1 });
    const edits = move([0, 0, 1]);
    expect(em.body.commits(edits)).toBe(edits);
    expect(em.body.step('Move')).toBe('Move');
    const status = (): void => undefined;
    expect(em.body.putBack(status)).toBe(status);
    await host.edit('Move', edits);
    expect(s.pickedCount).toBe(0);
    expect(scene.behindPreview(part)).toBe(false);
  });
});
