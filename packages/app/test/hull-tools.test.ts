// SPDX-License-Identifier: MIT
// Slice, cut and plates by hand without the DOM: the edits each tool's panel makes from what the user does in the view
// (a line drawn across it, a second part picked as the cutter, clicks on the skin), run through core as the preview
// runs them. Each result has the faces it should and no stale normals.
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { HULL_SNAP_DIVISOR, HULL_TOOLS, ValueDrag, retakeStarts, stepDirection, axisDir, axisValue, CREASE_WEIGHT_KEY, defaultKeepCutter, extentAlong, frameOn, hullTool, notMirrored, planeOfFrame, plateAt, plateUnder, sectionOf, shownRow } from '../src/renderer/model/hull-tools';
import { EditSelection, topologyOf } from '../src/renderer/model/edit-selection';
import { EditRows, pairFromSelection, pickValue, rowValue, samePick, StepGate } from '../src/renderer/model/pick-rows';
import { argsOf, formOf, niceFeet, useEntries } from '../src/renderer/model/tool-form';
import { ARROW_LEN, planeFromLine } from '../src/renderer/view/plane-gizmo';
import { hullToolsOf } from '../src/shared/hull-tool-list';
import { placedNotes } from '../src/renderer/model/model-workspace';
import { placesIn } from '../src/renderer/units';
import { planeColour } from '../src/renderer/model/symmetry-switch';
import { TEXT } from '../src/shared/text';
import { loopHost } from './helpers/loop-host';
import type { Welded } from '../src/shared/packed-topology';

const ctx = { session: { host: { companion: { symmetry: {} } } } } as never;

/** A design holding `boxes` as Hull parts, and their ids. */
function design(...boxes: [api.Vec3, api.Vec3][]): { d: api.Design; ids: number[] } {
  const d = api.applyEdits(api.newDesign('spacecraft', 'T'), boxes.map(([lo, hi]) => api.addPartOfType('Hull', { faces: api.box(lo, hi) }))).design;
  return { d, ids: d.parts.map((p) => p.id) };
}

/** A view looking straight down -z, a pixel a foot, screen y down being world -y. */
const top = { ray: (px: readonly [number, number]) => new THREE.Ray(new THREE.Vector3(px[0], -px[1], 100), new THREE.Vector3(0, 0, -1)) };

/** The changed parts after `edits`: each with its faces, checked for stale normals. */
function run(d: api.Design, edits: api.Edit[]): api.Design {
  const after = api.applyEdits(d, edits).design;
  for (const p of after.parts) expect(api.staleNormalCorners(api.getPart(after, p.id)!.faces), `stale normals in part ${p.id}`).toBe(0);
  return after;
}

/** Task 15's tools, plus Conform to surface, after the others. */
const LAST = ['decimateParts', 'shellPart', 'deformPart', 'arrayPart', 'symmetrizePart', 'filletParts', 'conformToSurface'];

const xs = (f: readonly api.Face[]): number[] => f.flatMap((x) => x.tris.flatMap((t) => t.map((c) => c.pos[0])));

describe('the hull tools: slice, cut and plates by hand', () => {
  it('each tool is listed in its modes: Slice in both, Cut and Plates in object mode', () => {
    expect(HULL_TOOLS.map((t) => t.op)).toEqual(['subdivideParts', 'slicePart', 'cutPart', 'addPlates', 'loopCut', 'pushPull', 'inset', 'bevelEdges', 'knifeCut', 'bridge', ...LAST, 'smoothParts']);
    // Smooth by angle is shading, so it isn't among the shaping tools.
    expect(hullToolsOf('object').map((t) => t.op)).toEqual(['subdivideParts', 'slicePart', 'cutPart', 'addPlates', 'bridge', ...LAST]);
    expect(hullToolsOf('edit').map((t) => t.op)).toEqual(['slicePart', 'loopCut', 'pushPull', 'inset', 'bevelEdges', 'knifeCut', 'bridge', 'conformToSurface']);
    expect(hullTool('slicePart').hint).toBe(TEXT.toolPanel.hints.slicePart);
    expect(HULL_TOOLS.map((t) => t.icon)).toEqual(['grid-2x2', 'slice', 'scissors', 'layers', 'columns-2', 'arrow-up-from-line', 'square-square', 'square-round-corner', 'knife', 'cylinder', 'triangle-dashed', 'box', 'spline', 'copy', 'square-axis-dashed-vertical', 'squircle', 'conform', 'smooth-angle']);
  });

  it('a line drawn across the view slices a box: the trimmed box has 6 faces and ends at the line', () => {
    const { d, ids } = design([[-5, -5, -5], [5, 5, 5]]);
    // Drawn down the screen at x = 1: the normal points left of the line as drawn (+x), the side a trim removes.
    const plane = planeFromLine([1, -10], [1, 10], top, [0, 0, 0]);
    expect(plane.normal.map((x) => Math.round(x * 1e9) / 1e9 + 0)).toEqual([1, 0, 0]);
    const after = run(d, hullTool('slicePart').edits([ids[0], plane], ctx));
    const faces = api.getPart(after, ids[0]!)!.faces;
    expect(faces.length).toBe(6);
    expect(Math.max(...xs(faces))).toBeCloseTo(1, 6);
    // Split adds the cut's edges and removes nothing: the four sides it crosses become two each.
    const split = run(d, hullTool('slicePart').edits([ids[0], plane, { mode: 'split' }], ctx));
    expect(api.getPart(split, ids[0]!)!.faces.length).toBe(10);
  });

  it("slice's rectangle shows only for a split, and its values are left out of a trim", () => {
    const slice = hullTool('slicePart');
    const values = new Map<string, unknown>([['opts.within.halfU', 2]]);
    expect(shownRow(slice, 'opts.within', values)).toBe(false);
    expect(shownRow(slice, 'opts.within.halfU', values)).toBe(false);
    expect(shownRow(slice, 'opts.mode', values)).toBe(true);
    values.set('opts.mode', 'split');
    expect(shownRow(slice, 'opts.within', values)).toBe(true);
    // The trim side is drawn shaded; a split has none
    const plane = { point: [1, 0, 0] as api.Vec3, normal: [1, 0, 0] as api.Vec3 };
    expect(slice.shade?.(new Map<string, unknown>([['plane', plane]]))).toEqual(plane);
    expect(slice.shade?.(new Map<string, unknown>([['plane', plane], ['opts.mode', 'split']]))).toBeNull();
  });

  it('a second selected part is the cutter, the active one cut: a hole through a box', () => {
    const { d, ids } = design([[-5, -5, -5], [5, 5, 5]], [[-1, -1, -10], [1, 1, 10]]);
    const [box, bar] = ids as [number, number];
    const cutter = pickValue('cutter', { edit: null, parts: [bar, box], active: box });
    expect(cutter).toEqual({ value: { part: bar }, words: `#${bar}` });
    expect(pickValue('cutter', { edit: null, parts: [box], active: box })).toEqual({ refused: TEXT.toolPanel.pickRefused.noCutter });
    expect(pickValue('cutter', { edit: null, parts: [box, bar, 9], active: box })).toEqual({ refused: TEXT.toolPanel.pickRefused.cutters(2) });
    const after = run(d, hullTool('cutPart').edits([box, (cutter as { value: unknown }).value, { mode: 'hole' }], ctx));
    // The cutter is kept after a hole; the box keeps its four sides and gains the hole's walls, its top and bottom
    // each one face with a hole, stored as few triangles: 24.
    expect(api.getPart(after, bar)).not.toBeNull();
    expect(api.getPart(after, box)!.faces.length).toBe(24);
  });

  it('a shape cutter: a rounded box on a frame from the gizmo, cutting a pocket', () => {
    const { d, ids } = design([[-5, -5, -5], [5, 5, 5]]);
    const frame = frameOn({ point: [0, 0, 5], normal: [0, 0, 1] });
    // u × v is the plane's normal, both unit length and square
    expect(planeOfFrame(frame).normal.map((x) => Math.round(x * 1e9) / 1e9 + 0)).toEqual([0, 0, 1]);
    expect(planeOfFrame(frameOn(planeOfFrame(frame), frame.u))).toEqual(planeOfFrame(frame));
    const cutter = { profile: sectionOf('roundedBox', 4, 3, 0.5), frame, depth: 2 };
    expect(cutter.profile).toEqual({ roundedRect: { width: 4, height: 3, radius: 0.5 } });
    expect(sectionOf('ellipse', 4, 3)).toEqual({ ellipse: { width: 4, height: 3 } });
    const after = run(d, hullTool('cutPart').edits([ids[0], cutter, { mode: 'pocket' }], ctx));
    // The pocket's rounded walls and floor, and the top round its rim
    expect(api.getPart(after, ids[0]!)!.faces.length).toBe(70);
  });

  it('two clicks on the top of a box make two plates there, each on the face, its u along the longer side', () => {
    const { d, ids } = design([[-5, -8, -5], [5, 8, 5]]);
    const host = api.getPart(d, ids[0]!)!;
    const topFace = host.faces.find((f) => f.tris.every((t) => t.every((c) => c.pos[2] === 5)))!;
    const box = { min: [-5, -8, -5], max: [5, 8, 5] };
    const a = plateAt(topFace, [-2, -3, 5], box);
    const b = plateAt(topFace, [2, 3, 5], box);
    expect(a.frame.origin).toEqual([-2, -3, 5]);
    // The top's longer side runs along y; u × v is the face's outward normal, +z
    expect(a.frame.u.map((x) => Math.abs(Math.round(x * 1e9) / 1e9))).toEqual([0, 1, 0]);
    expect(planeOfFrame(a.frame).normal.map((x) => Math.round(x * 1e9) / 1e9 + 0)).toEqual([0, 0, 1]);
    expect(a.lift).toBeGreaterThan(0);
    expect(a.kind).toBe('plate');
    const after = run(d, hullTool('addPlates').edits([ids[0], [a, b]], ctx));
    const added = after.parts.filter((p) => !ids.includes(p.id));
    expect(added.length).toBe(1);
    // Each plate a closed shell of 80 faces round its rounded corners; the host is left as it was
    expect(api.getPart(after, added[0]!.id)!.faces.length).toBe(160);
    expect(api.getPart(after, ids[0]!)!.faces.length).toBe(6);
    // A quarter of the face each way on the metric steps: 1 m square; lift 2 % of the diagonal, 0.1 m
    const r = (a.outline as { roundedRect: { width: number; height: number; radius: number } }).roundedRect;
    expect([r.width, r.height, r.radius].map((x) => Math.round(x * 0.3048 * 1e9) / 1e9)).toEqual([1, 1, 0.1]);
    expect(a.lift).toBeCloseTo(0.1 / 0.3048, 12);
    expect(() => hullTool('addPlates').edits([ids[0]], ctx)).toThrow(TEXT.toolPanel.hints.addPlates);
    // Plates aren't one of live symmetry's edits: the panel says the other half stays as it is
    expect(api.LIVE_SYMMETRY_OPS).not.toContain('addPlates');
  });

  it('Plates with no plate yet is waiting for a click, not refused: its hint, shown as a note; with one, nothing', () => {
    const plates = hullTool('addPlates');
    expect(plates.idle?.(new Map())).toBe(TEXT.toolPanel.hints.addPlates);
    const one = new Map<string, unknown>([['plates.0.lift', 0.3], ['plates.0.frame', frameOn({ point: [0, 0, 5], normal: [0, 0, 1] })]]);
    expect(plates.idle?.(one)).toBeNull();
    // The other tools always have something to make
    expect(hullTool('slicePart').idle).toBeUndefined();
  });

  it('a click within a placed plate picks that plate instead of adding one: inside its outline, between its sink and its lift', () => {
    const frame = frameOn({ point: [0, 0, 5], normal: [0, 0, 1] });
    const box = { outline: sectionOf('roundedBox', 4, 2, 0.5), frame, lift: 0.3, kind: 'plate' as const };
    const oval = { outline: sectionOf('ellipse', 2, 2), frame: frameOn({ point: [10, 0, 5], normal: [0, 0, 1] }), lift: 0.3, sink: 0.2, kind: 'block' as const };
    const plates = [box, oval];
    // On the host's skin under the plate (as the host's hit gives it), and on its top
    expect(plateUnder(plates, [1.9, 0.9, 5])).toBe(-1); // in the rounded corner's cut-away
    expect(plateUnder(plates, [1.4, 0.9, 5])).toBe(0);
    expect(plateUnder(plates, [-1.9, 0, 5.3])).toBe(0);
    expect(plateUnder(plates, [0, 0, 5.4])).toBe(-1); // above it
    expect(plateUnder(plates, [2.1, 0, 5])).toBe(-1); // past its side
    // An ellipse: inside its curve only; a sunk plate reaches down by its sink
    expect(plateUnder(plates, [10.6, 0.6, 5])).toBe(1);
    expect(plateUnder(plates, [10.8, 0.8, 5])).toBe(-1);
    expect(plateUnder(plates, [10, 0, 4.85])).toBe(1);
    // Overlapping plates: the one placed last, which sits over the other
    expect(plateUnder([box, { ...box, frame: frameOn({ point: [1, 0, 5], normal: [0, 0, 1] }) }], [1.5, 0, 5])).toBe(1);
    expect(plateUnder([], [0, 0, 5])).toBe(-1);
  });

  it("the plates and cutter rows are picked rows in each tool's form", () => {
    expect(formOf('cutPart').find((n) => n.path[0] === 'cutter')).toMatchObject({ kind: 'picked', pick: 'cutter' });
    expect(formOf('addPlates').find((n) => n.path[0] === 'plates')).toMatchObject({ kind: 'picked', pick: 'plates' });
  });
});

// ------------------------------------------------------------------ Task 14: loop cut, push-pull, inset, bevel, bridge

/** A lofted tube, part 1: 16 points round (3 ft across), along y from 0 to 8 ft in two rows of faces. */
const TUBE: api.SectionLoftSpec = {
  frames: [0, 4, 8].map((y) => ({ origin: [0, y, 0] as api.Vec3, u: [0, 0, 1] as api.Vec3, v: [1, 0, 0] as api.Vec3, profile: api.ellipseProfile(6, 6, 16) })),
  caps: 'none',
};
/** A square loft, capped, 4 ft across along y from 0 to 8: its four long corners are creases. */
const SQUARE: api.SectionLoftSpec = {
  frames: [0, 4, 8].map((y) => ({ origin: [0, y, 0] as api.Vec3, u: [0, 0, 1] as api.Vec3, v: [1, 0, 0] as api.Vec3, profile: [[-2, -2], [2, -2], [2, 2], [-2, 2]] as [number, number][] })),
  caps: 'both',
};

/** A design with `specs` lofted, each its own part, live symmetry on part 1 about x, and its edit-mode pick. */
function lofted(...specs: api.SectionLoftSpec[]): { d: api.Design; live: Record<string, api.LiveSymmetry>; ctx: never; sel: EditSelection } {
  const d = api.applyEdits(api.newDesign('spacecraft', 'L'), specs.map((s) => api.addSectionLoft(s))).design;
  const faces = api.facesOf(d, 1) as api.Face[];
  const live = { '1': api.livePlaneFor(faces, 'x') };
  return { d, live, ctx: { session: { host: { companion: { symmetry: live } } } } as never, sel: new EditSelection(1, topologyOf(faces)) };
}

/** Part 1 after `edits`: mirrored about its live plane, no stale normals, and both halves changed from `before`. */
function bothHalves(d: api.Design, live: Record<string, api.LiveSymmetry>, edits: api.Edit[]): api.Face[] {
  expect(edits).toHaveLength(1);
  expect(edits[0]!.op).toBe('withSymmetry');
  const after = run(d, edits);
  const faces = api.facesOf(after, 1) as api.Face[];
  expect(api.isMirrored(faces, live['1']!)).toBe(true);
  const before = api.facesOf(d, 1) as api.Face[];
  const corners = (f: readonly api.Face[], side: 1 | -1): string[] =>
    [...new Set(f.flatMap((x) => x.tris.flatMap((t) => t.filter((c) => side * c.pos[0] > 1e-6).map((c) => c.pos.map((v) => v.toFixed(5)).join(',')))))].sort();
  expect(corners(faces, 1)).not.toEqual(corners(before, 1));
  expect(corners(faces, -1)).not.toEqual(corners(before, -1));
  return faces;
}

const cw = (t: Welded, f: (p: api.Vec3) => boolean): number[] => t.faces.flatMap((c, i) => (c.every((p) => f(t.points[p] as api.Vec3)) ? [i] : []));
const valueOf = (r: ReturnType<typeof pickValue>): unknown => {
  if ('refused' in r) throw new Error(r.refused);
  return r.value;
};

describe('the hull tools: loop cut, push-pull, inset, bevel and bridge by hand, with live symmetry', () => {
  it('a loop cut through a long edge on one half cuts a ring round the whole tube, both halves, as the pick names it', () => {
    const { d, live, ctx, sel } = lofted(TUBE);
    const t = sel.topology;
    const rail = t.edges.findIndex(([a, b]) => t.points[a]![0] > 2 && t.points[b]![0] > 2 && Math.min(t.points[a]![1], t.points[b]![1]) === 0 && Math.max(t.points[a]![1], t.points[b]![1]) === 4);
    sel.setMode('edges');
    sel.click(rail, false);
    const edge = valueOf(pickValue('edge', { edit: sel, parts: [1], active: 1 }));
    const faces = bothHalves(d, live, hullTool('loopCut').edits([1, edge], ctx));
    expect(faces.length).toBe(48);
    expect(bothHalves(d, live, hullTool('loopCut').edits([1, edge, { count: 2 }], ctx)).length).toBe(64);
    // Waiting for an edge: the hint as a note, and no edit
    expect(hullTool('loopCut').idle?.(new Map())).toBe(TEXT.toolPanel.hints.loopCut);
    expect(hullTool('loopCut').idle?.(new Map([['edge', edge]]))).toBeNull();
    expect(() => hullTool('loopCut').edits([1], ctx)).toThrow(TEXT.toolPanel.hints.loopCut);
  });

  it('push-pull, inset and bevel on faces and edges of one half change both', () => {
    const { d, live, ctx, sel } = lofted(TUBE);
    sel.setMode('faces');
    sel.setMany(cw(sel.topology, (p) => p[0] > 2.5).slice(0, 2), 'replace');
    const region = valueOf(pickValue('faces', { edit: sel, parts: [1], active: 1 }));
    expect(bothHalves(d, live, hullTool('pushPull').edits([1, region, { distance: 1 }], ctx)).length).toBe(40);
    expect(bothHalves(d, live, hullTool('inset').edits([1, region, { width: 0.2 }], ctx)).length).toBe(44);
    const sq = lofted(SQUARE);
    bothHalves(sq.d, sq.live, hullTool('bevelEdges').edits([1, { sharperThanDeg: 30 }, { width: 0.2 }], sq.ctx));
  });

  it("picked edges fill bevel's list of edges as a list (and subdivide's sharp edges), while an elements row keeps { edges }", () => {
    const { d, ids } = design([[8, 8, -2], [12, 12, 2]]);
    const sel = new EditSelection(ids[0]!, topologyOf(api.getPart(d, ids[0]!)!.faces as api.Face[]));
    const t = sel.topology;
    sel.setMode('edges');
    sel.click(t.edges.findIndex(([a, b]) => t.points[a]![1] === 12 && t.points[b]![1] === 12 && t.points[a]![2] === 2 && t.points[b]![2] === 2), false);
    const picked = pickValue('edges', { edit: sel, parts: ids, active: ids[0]! });
    const row = (op: Parameters<typeof formOf>[0], key: string) => {
      const find = (ns: readonly ReturnType<typeof formOf>[number][]): ReturnType<typeof formOf>[number] | undefined => {
        for (const n of ns) {
          if (n.path.join('.') === key && n.kind === 'picked') return n;
          const inner = n.kind === 'group' ? find(n.children) : n.kind === 'forms' ? find(n.forms.map((f) => f.node)) : undefined;
          if (inner) return inner;
        }
        return undefined;
      };
      return find(formOf(op, 'edges')) as Extract<ReturnType<typeof formOf>[number], { kind: 'picked' }>;
    };
    const bevelRow = row('bevelEdges', 'edges.edges');
    const list = rowValue(bevelRow, valueOf(picked));
    expect(Array.isArray(list)).toBe(true);
    expect(Array.isArray(rowValue(row('subdivideParts', 'opts.creases'), valueOf(picked)))).toBe(true);
    expect(rowValue(row('deleteElements', 'elements'), valueOf(picked))).toEqual(valueOf(picked));
    run(d, hullTool('bevelEdges').edits([ids[0], { edges: list }, { width: 0.5 }], ctx));
  });

  it("a bevel far too wide is refused with the widest that fits, and that width builds", () => {
    const sq = lofted(SQUARE);
    let suggest: api.Suggestion | undefined;
    try {
      api.applyEdits(sq.d, hullTool('bevelEdges').edits([1, { sharperThanDeg: 30 }, { width: 200 }], sq.ctx));
    } catch (e) {
      suggest = (e as { suggest?: api.Suggestion }).suggest;
    }
    expect(suggest?.path).toEqual(['opts', 'width']);
    bothHalves(sq.d, sq.live, hullTool('bevelEdges').edits([1, { sharperThanDeg: 30 }, { width: suggest!.value as number }], sq.ctx));
  });

  it("bridge: End A from the part's own pick, End B from a second part's, which is joined in; a refusal's strength builds", () => {
    const pod = (y0: number, y1: number): api.SectionLoftSpec => ({
      frames: [y0, y1].map((y) => ({ origin: [0, y, 0] as api.Vec3, u: [0, 0, 1] as api.Vec3, v: [1, 0, 0] as api.Vec3, profile: api.ellipseProfile(4, 4, 8) })),
      caps: 'both',
    });
    const { d, live, ctx, sel } = lofted(pod(0, 4), pod(10, 14));
    sel.setMode('faces');
    sel.setMany(cw(sel.topology, (p) => p[1] === 4), 'replace');
    const endA = valueOf(pickValue('bridgeEnd', { edit: sel, parts: [1], active: 1, target: 1 }));
    expect(endA).toEqual({ region: { faces: expect.any(Array) } });
    // The second part's pick, in edit mode on it: End B names it
    const other = new EditSelection(2, topologyOf(api.facesOf(d, 2) as api.Face[]));
    other.setMode('faces');
    other.setMany(cw(other.topology, (p) => p[1] === 10), 'replace');
    const b = pickValue('bridgeEnd', { edit: other, parts: [2], active: 2, target: 1, label: (id) => `Hull #${id}` });
    expect(b).toEqual({ value: { part: 2, region: { faces: expect.any(Array) } }, words: TEXT.toolPanel.pickedOn(TEXT.toolPanel.picked(1, 'face'), 'Hull #2') });
    const endB = valueOf(b);
    const after = run(d, hullTool('bridge').edits([1, endA, endB], ctx));
    expect(after.parts.map((p) => p.id)).toEqual([1]);
    expect(api.isMirrored(api.facesOf(after, 1) as api.Face[], live['1']!)).toBe(true);
    // A smooth tube with handles too long: refused with a strength, and that strength builds
    let suggest: api.Suggestion | undefined;
    try {
      api.applyEdits(d, hullTool('bridge').edits([1, endA, endB, { curve: 'smooth', strength: 7.777 }], ctx));
    } catch (e) {
      suggest = (e as { suggest?: api.Suggestion }).suggest;
    }
    expect(suggest?.path).toEqual(['opts', 'strength']);
    run(d, hullTool('bridge').edits([1, endA, endB, { curve: 'smooth', strength: suggest!.value as number }], ctx));
  });

  it('a drag sets a distance along the faces as drawn, or a width by the pointer leaving or nearing their middle; Shift fine, Ctrl steps', () => {
    // 10 px a foot along the normal, which runs right on screen
    const frame = { center: [0, 0] as const, along: [10, 0] as const, pxPerFt: 10 };
    const d = new ValueDrag({ kind: 'along', start: 0.5, press: [100, 100], frame, snapFt: 1 });
    expect(d.move([130, 100], { shift: false, ctrl: false })).toBeCloseTo(3.5, 9);
    expect(d.move([130, 140], { shift: false, ctrl: false })).toBeCloseTo(3.5, 9); // across the normal: no change
    // Shift: a tenth of the travel from where it went down; let go, the full rate from there
    expect(d.move([130, 140], { shift: true, ctrl: false })).toBeCloseTo(3.5, 9);
    expect(d.move([230, 140], { shift: true, ctrl: false })).toBeCloseTo(4.5, 9);
    expect(d.move([240, 140], { shift: false, ctrl: false })).toBeCloseTo(5.5, 9);
    // Ctrl: the value on steps of a tenth of a foot (5 cm in metres)
    expect(d.move([243.4, 140], { shift: false, ctrl: true })).toBeCloseTo(5.8, 9);
    const m = new ValueDrag({ kind: 'along', start: 0, press: [0, 0], frame, snapFt: 0.5 * 3.28083989501312 });
    expect(m.move([13, 0], { shift: false, ctrl: true })).toBeCloseTo(0.05 / 0.3048 * Math.round(1.3 * 0.3048 / 0.05), 9);
    // Facing the viewer: the pointer's travel up the screen
    // The step is the Preferences snap step over ten: a snap step of 2 ft gives 0.2 ft, 0.25 ft gives 0.025 ft
    const coarse = new ValueDrag({ kind: 'along', start: 0, press: [0, 0], frame, snapFt: 2 });
    expect(coarse.move([13, 0], { shift: false, ctrl: true })).toBeCloseTo(1.4, 9); // 1.3 ft: nearest 0.2 is 1.4
    const fine = new ValueDrag({ kind: 'along', start: 0, press: [0, 0], frame, snapFt: 0.25 });
    expect(fine.move([13, 0], { shift: false, ctrl: true })).toBeCloseTo(1.3, 9);
    expect(HULL_SNAP_DIVISOR).toBe(10);
    const facing = new ValueDrag({ kind: 'along', start: 0, press: [0, 0], frame: { ...frame, along: [0.1, 0] }, snapFt: 1 });
    expect(facing.move([0, -20], { shift: false, ctrl: false })).toBeCloseTo(2, 9);
    // Inset grows as the pointer nears the middle; bevel as it leaves it; neither below its least
    const inset = new ValueDrag({ kind: 'in', start: 0.2, press: [100, 0], frame, snapFt: 1 });
    expect(inset.move([80, 0], { shift: false, ctrl: false })).toBeCloseTo(2.2, 9);
    expect(inset.move([300, 0], { shift: false, ctrl: false })).toBeGreaterThan(0);
    const bevel = new ValueDrag({ kind: 'out', start: 0.2, press: [0, 100], frame, snapFt: 1 });
    expect(bevel.move([0, 120], { shift: false, ctrl: false })).toBeCloseTo(2.2, 9);
    expect(bevel.move([0, 0], { shift: false, ctrl: false })).toBeGreaterThan(0);
  });

  it('an inset widens as the pointer nears the middle of the faces and narrows as it leaves, never below its least', () => {
    const frame = { center: [0, 0] as const, along: null, pxPerFt: 10 };
    const still = { shift: false, ctrl: false };
    const off = new ValueDrag({ kind: 'in', start: 1, press: [200, 0], frame, snapFt: 1 });
    expect(off.move([150, 0], still)).toBeCloseTo(6, 9);
    expect(off.move([230, 0], still)).toBeCloseTo(0.01, 9);
    expect(off.move([190, 0], still)).toBeCloseTo(2, 9);
    // Any direction counts: it is the distance from the middle that matters
    const side = new ValueDrag({ kind: 'in', start: 1, press: [0, 100], frame, snapFt: 1 });
    expect(side.move([60, 0], still)).toBeCloseTo(5, 9);
  });

  it('a press within 40 px of the middle of the faces starts no inset drag and says to press farther out', () => {
    const said: string[] = [];
    const values = new Map<string, unknown>();
    const view = {
      values: () => values,
      set: () => undefined,
      status: (w: string) => said.push(w),
      drag: () => undefined,
      dropped: () => undefined,
      handle: { hit: () => false, begin: () => null, done: () => undefined },
      project: () => [0, 0] as const,
      open: () => undefined,
      snapFt: () => 1,
      knife: (): never => { throw new Error('no knife here'); },
      apply: () => undefined,
      close: () => undefined,
      edit: { hoverLoop: () => undefined, hoveredEdge: () => null, redrawLoop: () => undefined, dragFrame: () => ({ center: [100, 100] as const, along: null, pxPerFt: 10 }) },
    };
    const drag = hullTool('inset').pointer!(view).drag!;
    expect(drag.takes!([120, 110])).toBe(false);
    expect(said).toEqual([TEXT.toolPanel.insetNearMiddle]);
    expect(drag.takes!([160, 100])).toBe(true);
    expect(said.length).toBe(1);
    expect(hullTool('inset').hint).toBe(TEXT.toolPanel.hints.inset);
  });

  it("loop cut's count changes by one a notch of the wheel, however many small events a trackpad sends for it", () => {
    const values = new Map<string, unknown>([['edge', { a: [0, 0, 0], b: [1, 0, 0] }]]);
    const view = {
      values: () => values,
      set: (k: string, v: unknown) => (v === undefined ? values.delete(k) : values.set(k, v)),
      status: () => undefined,
      drag: () => undefined,
      dropped: () => undefined,
      handle: { hit: () => false, begin: () => null, done: () => undefined },
      project: () => [0, 0] as const,
      open: () => undefined,
      snapFt: () => 1,
      knife: (): never => { throw new Error('no knife here'); },
      apply: () => undefined,
      close: () => undefined,
      edit: { hoverLoop: () => undefined, hoveredEdge: () => ({ a: [0, 0, 0], b: [1, 0, 0] }) as api.EdgeRef, redrawLoop: () => undefined, dragFrame: () => null },
    };
    const want = hullTool('loopCut').pointer!(view);
    const count = (): unknown => values.get('opts.count') ?? 1;
    // A swipe of 30 small events up, 4 px each: 120 px, one notch's worth and a bit
    for (let i = 0; i < 30; i++) expect(want.wheel!([0, 0], -4)).toBe(true);
    expect(count()).toBe(2);
    // One notch up from a mouse wheel, however its size reads (100 px, or 125 with the screen scaled)
    want.wheel!([0, 0], -125);
    expect(count()).toBe(3);
    // A turn back: what was gathered the other way doesn't count against it
    want.wheel!([0, 0], 60);
    want.wheel!([0, 0], 50);
    expect(count()).toBe(2);
    // Two notches in one event
    want.wheel!([0, 0], -200);
    expect(count()).toBe(4);
  });
});

// ------------------------------------------------------------------ smooth by angle

describe('smooth by angle by hand', () => {
  it("applies core's edit with the options shown, moves no point, and one undo gives the same ship back", async () => {
    const d0 = api.applyEdits(api.newDesign('spacecraft', 'T'), [api.addPartOfType('Hull', { faces: api.box([-5, -5, -5], [5, 5, 5]) })]).design;
    const c = { session: { host: { companion: { symmetry: {} }, design: d0 } } } as never;
    const faces = (d: api.Design) => api.getPart(d, 1)!.faces;
    const spots = (d: api.Design) => faces(d).flatMap((f) => f.tris.flatMap((t) => t.map((x) => [x.pos, x.uv])));

    const smooth = hullTool('smoothParts');
    expect(formOf('smoothParts').map((n) => n.label)).toEqual([TEXT.toolPanel.labels['smoothParts.ids'], TEXT.toolPanel.moreOptions]);
    expect([shownRow(smooth, 'opts.creaseDeg', new Map()), shownRow(smooth, 'opts.state', new Map()), smooth.opened]).toEqual([true, false, ['opts.creaseDeg']]);
    const edits = smooth.edits([[1], { creaseDeg: 100 }], c);
    expect(edits).toEqual([api.smoothParts([1], { creaseDeg: 100 })]);
    const host = await loopHost(api.saveDesign(d0));
    const before = api.saveDesign(host.design);
    await host.edit('Smooth by angle', edits);
    expect(faces(host.design)).not.toEqual(faces(d0));
    expect(spots(host.design)).toEqual(spots(d0));
    await host.undo();
    expect(api.saveDesign(host.design)).toEqual(before);
  });
});

// ------------------------------------------------------------------ Task 15: decimate, shell, deform, array, symmetrize, fillet

/** The box `faces` take up, as the view gives one. */
function boxOf(faces: readonly api.Face[]): { min: number[]; max: number[] } {
  const ps = faces.flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos)));
  return { min: [0, 1, 2].map((i) => Math.min(...ps.map((p) => p[i]!))), max: [0, 1, 2].map((i) => Math.max(...ps.map((p) => p[i]!))) };
}
const tris = (f: readonly api.Face[]): number => f.reduce((n, x) => n + x.tris.length, 0);

/** The start values a tool's panel gives its rows, in the order the panel walks them, for part `id` of `d`. */
function startsOf(op: Parameters<typeof hullTool>[0], d: api.Design, id: number, keys: readonly string[]): Map<string, unknown> {
  const t = hullTool(op);
  const values = new Map<string, unknown>();
  const box = boxOf(api.facesOf(d, id) as api.Face[]);
  for (const k of keys) {
    const v = t.start?.(k, { design: d, ids: [id], box, values });
    if (v !== undefined) values.set(k, v);
  }
  return values;
}

describe('the hull tools: decimate, shell, deform, array, symmetrize and fillet by hand', () => {
  it('decimate starts at half the triangles the parts have, a share of a half, or 1 cm; it halves a straight tube', () => {
    const { d, live, ctx } = lofted(TUBE);
    const faces = api.facesOf(d, 1) as api.Face[];
    expect(tris(faces)).toBe(64);
    const v = startsOf('decimateParts', d, 1, ['opts.target.triangles', 'opts.target.ratio', 'opts.target.maxErrorFt']);
    expect(v.get('opts.target.triangles')).toBe(32);
    expect(v.get('opts.target.ratio')).toBe(0.5);
    expect(v.get('opts.target.maxErrorFt')).toBeCloseTo(0.01 / 0.3048, 12);
    // Its target's forms read as Triangles, Share and Error bound
    const target = (formOf('decimateParts')[1] as Extract<ReturnType<typeof formOf>[number], { kind: 'group' }>).children[0] as Extract<ReturnType<typeof formOf>[number], { kind: 'forms' }>;
    expect(target.forms.map((f) => f.label)).toEqual(['Triangles', TEXT.toolPanel.labels['decimateParts.opts.target#1'], TEXT.toolPanel.labels['decimateParts.opts.target#2']]);
    // The middle ring of the straight tube goes at no cost: 32 triangles left, both halves alike
    const after = bothHalves(d, live, hullTool('decimateParts').edits([[1], { target: { triangles: 32 } }], ctx));
    expect(tris(after)).toBe(32);
  });

  it('shell gives the open tube a thickness on both halves', () => {
    const { d, live, ctx } = lofted(TUBE);
    const faces = bothHalves(d, live, hullTool('shellPart').edits([1, { thickness: 0.2 }], ctx));
    expect(faces.length).toBeGreaterThan(64);
  });

  it("deform starts along the part's longest axis, through its middle, from end to end; a taper builds on both halves", () => {
    const { d, live, ctx } = lofted(TUBE);
    const v = startsOf('deformPart', d, 1, ['deform.taper.scale', 'range.axis', 'range.through', 'range.from', 'range.to']);
    expect(v.get('range.axis')).toBe('y');
    expect(v.get('range.through')).toEqual([0, 4, 0]);
    expect([v.get('range.from'), v.get('range.to')]).toEqual([-4, 4]);
    expect(v.get('deform.taper.scale')).toBe(0.5);
    // Per axis, twist and bend start somewhere that builds: the bend toward a side square to the axis
    const more = startsOf('deformPart', d, 1, ['range.axis', 'deform.taper.scale.0', 'deform.taper.scale.1', 'deform.twist.angleDeg', 'deform.bend.angleDeg', 'deform.bend.toward']);
    expect([more.get('deform.taper.scale.0'), more.get('deform.taper.scale.1')]).toEqual([0.5, 0.5]);
    expect(more.get('deform.twist.angleDeg')).toBe(45);
    expect(more.get('deform.bend.angleDeg')).toBe(45);
    expect(more.get('deform.bend.toward')).toEqual([0, 0, 1]);
    const range = { axis: 'y', through: [0, 4, 0], from: -4, to: 4 };
    const atEnd = (f: readonly api.Face[]): number => Math.max(...f.flatMap((x) => x.tris.flatMap((t) => t.filter((c) => c.pos[1] > 7.99).map((c) => c.pos[0]))));
    const faces = bothHalves(d, live, hullTool('deformPart').edits([1, { taper: { scale: 0.5 } }, range], ctx));
    expect(atEnd(faces)).toBeCloseTo(atEnd(api.facesOf(d, 1) as api.Face[]) / 2, 6);
    bothHalves(d, live, hullTool('deformPart').edits([1, { twist: { angleDeg: 30 } }, range], ctx));
  });

  it("with a pivot, Deform's through and Array's radial center start there", () => {
    const { d } = lofted(TUBE);
    const box = boxOf(api.facesOf(d, 1) as api.Face[]);
    const at = (op: 'deformPart' | 'arrayPart', key: string, pivot?: api.Vec3): unknown =>
      hullTool(op).start?.(key, { design: d, ids: [1], box, values: new Map(), ...(pivot ? { pivot } : {}) });
    expect(at('deformPart', 'range.through', [3, 4, 5])).toEqual([3, 4, 5]);
    expect(at('arrayPart', 'spec.radial.through', [3, 4, 5])).toEqual([3, 4, 5]);
    // With none, today's starts: the part's middle and the origin.
    expect(at('deformPart', 'range.through')).toEqual([0, 4, 0]);
    expect(at('arrayPart', 'spec.radial.through')).toEqual([0, 0, 0]);
  });

  it('an axis reads as a world axis or a direction, and a part spans a stretch along it', () => {
    expect(axisDir('x')).toEqual([1, 0, 0]);
    expect(axisDir([0, 3, 4])).toEqual([0, 0.6, 0.8]);
    expect(axisDir([0, 0, 0])).toBeNull();
    expect(axisValue([0, 1e-13, -1])).toEqual([0, 0, -1]);
    expect(axisValue([0, 1e-13, 1])).toBe('z');
    expect(axisValue([0.6, 0.8, 0])).toEqual([0.6, 0.8, 0]);
    const d = api.applyEdits(api.newDesign('spacecraft', 'E'), [api.addPartOfType('Mesh', { faces: api.box([-1, -2, -3], [1, 2, 3]) })]).design;
    const ids = d.parts.map((p) => p.id);
    expect(extentAlong(d, ids, [0, 1, 0], [0, 1, 0])).toEqual([-3, 1]);
    const [lo, hi] = extentAlong(d, ids, [0, 0, 0], [Math.SQRT1_2, Math.SQRT1_2, 0])!;
    expect(lo).toBeCloseTo(-3 * Math.SQRT1_2, 9);
    expect(hi).toBeCloseTo(3 * Math.SQRT1_2, 9);
    expect(extentAlong(d, [], [0, 0, 0], [1, 0, 0])).toBeNull();
  });

  it("a per-axis taper's suggested scales fill both of its fields; an even one its one field", () => {
    const nodes = formOf('deformPart');
    expect(useEntries(nodes, new Map([['deform.taper.scale', 1]]), 'deform.taper.scale', [0.8, 0.9])).toEqual([['deform.taper.scale.0', 0.8], ['deform.taper.scale.1', 0.9]]);
    expect(useEntries(nodes, new Map(), 'deform.taper.scale', 0.8)).toEqual([['deform.taper.scale', 0.8]]);
    expect(useEntries(nodes, new Map(), 'range.to', 3)).toEqual([['range.to', 3]]);
    // A field the form doesn't show: nothing to set
    expect(useEntries(nodes, new Map(), 'deform.bend.angleDeg', 3)).toBeNull();
  });

  it('array: a line steps a part and a half along y; six round y through the origin make six parts, live symmetry or not', () => {
    const { d, ids } = design([[2, -1, -1], [4, 1, 1]]);
    const id = ids[0]!;
    const v = startsOf('arrayPart', d, id, ['spec.line.count', 'spec.line.step', 'spec.radial.count', 'spec.radial.axis', 'spec.radial.through']);
    expect(v.get('spec.line.step')).toEqual([0, niceFeet(3), 0]);
    expect(niceFeet(3)).toBeCloseTo(1 / 0.3048, 9);
    expect(v.get('spec.radial.axis')).toBe('y');
    expect(v.get('spec.radial.through')).toEqual([0, 0, 0]);
    expect(v.get('spec.radial.count')).toBe(4);
    const live = { [String(id)]: { axis: 'x', at: 0, keep: 'positive' } as api.LiveSymmetry };
    const withLive = { session: { host: { companion: { symmetry: live } } } } as never;
    const edits = hullTool('arrayPart').edits([id, { radial: { count: 6, axis: 'y', through: [0, 0, 0] } }, { into: 'parts' }], withLive);
    expect(edits).toEqual([api.arrayPart(id, { radial: { count: 6, axis: 'y', through: [0, 0, 0] } }, { into: 'parts' })]);
    expect(run(d, edits).parts.length).toBe(6);
    expect(run(d, hullTool('arrayPart').edits([id, { line: { count: 3, step: v.get('spec.line.step') } }], ctx)).parts.length).toBe(3);
    // Array's panel opens with Into shown
    expect(hullTool('arrayPart').opened).toContain('opts.into');
  });

  it("a tool's edit on a linked duplicate goes through api.handEdits, so the copy changes with it", () => {
    const { d, ids } = design([[-1, -1, -1], [1, 1, 1]], [[5, -1, -1], [7, 1, 1]]);
    const [a, b] = [ids[0]!, ids[1]!];
    const links = { 'link-1': { parts: [{ id: a, matrix: api.identity() }, { id: b, matrix: api.translation([6, 0, 0]) }] } };
    const linkedCtx = { session: { host: { companion: { symmetry: {}, links } } } } as never;
    const edits = hullTool('subdivideParts').edits([[a], { levels: 1, mode: 'flat' }], linkedCtx);
    expect(edits.map((e) => e.op)).toEqual(['withLinked']);
    const after = run(d, edits);
    expect(api.getPart(after, b)!.faces.length).toBe(api.getPart(after, a)!.faces.length);
    expect(api.getPart(after, b)!.faces.length).toBeGreaterThan(api.getPart(d, b)!.faces.length);
    // No link: the edit as it was.
    expect(hullTool('subdivideParts').edits([[a], { levels: 1, mode: 'flat' }], ctx).map((e) => e.op)).toEqual(['subdivideParts']);
    // Array's Linked row goes with Parts only.
    expect(shownRow(hullTool('arrayPart'), 'opts.linked', new Map([['opts.into', 'parts']]))).toBe(true);
    expect(shownRow(hullTool('arrayPart'), 'opts.linked', new Map([['opts.into', 'same']]))).toBe(false);
  });

  it('symmetrize mirrors the kept half about its plane, drawn as the live symmetry plane is; not wrapped by live symmetry', () => {
    const { d, ids } = design([[-1, -1, -1], [3, 1, 1]]);
    const id = ids[0]!;
    const live = { [String(id)]: { axis: 'x', at: 0, keep: 'positive' } as api.LiveSymmetry };
    const edits = hullTool('symmetrizePart').edits([id, { axis: 'x', at: 0, keep: 'positive' }], { session: { host: { companion: { symmetry: live } } } } as never);
    expect(edits).toEqual([api.symmetrizePart(id, { axis: 'x', at: 0, keep: 'positive' })]);
    const after = api.getPart(run(d, edits), id)!.faces;
    expect(Math.min(...xs(after))).toBeCloseTo(-3, 9);
    const box = { min: [-1, -1, -1], max: [3, 1, 1] };
    const sym = hullTool('symmetrizePart');
    const drawn = sym.drawnPlane?.(new Map<string, unknown>([['sym.axis', 'y'], ['sym.at', 0.5]]), box);
    expect(drawn?.colour).toBe(planeColour('y'));
    expect(drawn?.quad.every((c) => c[1] === 0.5)).toBe(true);
    // Left to core's defaults: x = 0
    expect(sym.drawnPlane?.(new Map(), box)?.quad.every((c) => c[0] === 0)).toBe(true);
    expect(sym.opened).toContain('sym.axis');
  });

  it("fillet's edits are core's filletParts as given, with live symmetry on or off", () => {
    const live = { '1': { axis: 'x', at: 0, keep: 'positive' } as api.LiveSymmetry };
    const withLive = { session: { host: { companion: { symmetry: live } } } } as never;
    for (const c of [ctx, withLive]) {
      expect(hullTool('filletParts').edits([1, 2, { radius: 0.5 }], c)).toEqual([api.filletParts(1, 2, { radius: 0.5 })]);
      expect(hullTool('filletParts').edits([1, 2, { radius: 0.5, segments: 4, paint: 'split' }], c)).toEqual([api.filletParts(1, 2, { radius: 0.5, segments: 4, paint: 'split' })]);
    }
  });

  it("fillet's two rows follow the selection: the active part first, the other selected part second", () => {
    const name = (id: number): string => `Hull #${id}`;
    expect(pairFromSelection({ edit: null, parts: [3, 5], active: 5, label: name }, 'both', null)).toEqual({ a: { value: 5, words: 'Hull #5' }, b: { value: 3, words: 'Hull #3' } });
    expect(pairFromSelection({ edit: null, parts: [5], active: 5 }, 'both', null)).toEqual({ a: { value: 5, words: '#5' }, b: { refused: TEXT.toolPanel.pickRefused.noSecond } });
    expect(pairFromSelection({ edit: null, parts: [1, 2, 3], active: 1 }, 'both', null).b).toEqual({ refused: TEXT.toolPanel.pickRefused.seconds(2) });
    // A row Pick in view follows alone takes the selected part itself; the second can't be the first
    expect(pairFromSelection({ edit: null, parts: [3], active: 3 }, 'a', 5)).toEqual({ a: { value: 3, words: '#3' } });
    expect(pairFromSelection({ edit: null, parts: [3], active: 3 }, 'b', 5)).toEqual({ b: { value: 3, words: '#3' } });
    expect(pairFromSelection({ edit: null, parts: [5], active: 5 }, 'b', 5)).toEqual({ b: { refused: TEXT.toolPanel.pickRefused.secondIsFirst } });
  });

  it("conformToSurface's two rows follow the selection with target-specific wording, wait for both parts, and conform cleanly", () => {
    const name = (id: number): string => `Hull #${id}`;
    expect(pairFromSelection({ edit: null, parts: [3, 5], active: 5, label: name }, 'both', null, 'conform')).toEqual({ a: { value: 5, words: 'Hull #5' }, b: { value: 3, words: 'Hull #3' } });
    expect(pairFromSelection({ edit: null, parts: [5], active: 5 }, 'both', null, 'conform')).toEqual({ a: { value: 5, words: '#5' }, b: { refused: TEXT.toolPanel.pickRefused.noTarget } });
    expect(pairFromSelection({ edit: null, parts: [1, 2, 3], active: 1 }, 'both', null, 'conform').b).toEqual({ refused: TEXT.toolPanel.pickRefused.targets(2) });
    expect(pairFromSelection({ edit: null, parts: [5], active: 5 }, 'b', 5, 'conform')).toEqual({ b: { refused: TEXT.toolPanel.pickRefused.targetIsPart } });
    const conform = hullTool('conformToSurface');
    expect(conform.idle?.(new Map())).toBe(TEXT.toolPanel.hints.conformToSurface);
    expect(conform.idle?.(new Map<string, unknown>([['part', 1]]))).toBe(TEXT.toolPanel.hints.conformToSurface);
    expect(conform.idle?.(new Map<string, unknown>([['part', 1], ['target', 2]]))).toBeNull();
    const { d, ids } = design([[-2, -2, 6], [2, 2, 7]], [[-5, -5, -5], [5, 5, 5]]);
    const after = run(d, conform.edits([ids[0], ids[1]], ctx));
    expect(api.getPart(after, ids[0]!)!.faces.length).toBeGreaterThan(0);
  });

  it('subdivideParts applies crease weight onto picked crease edges and runs cleanly through core', () => {
    const { d, ids } = design([[-4, -4, -4], [4, 4, 4]]);
    const id = ids[0]!;
    const sub = hullTool('subdivideParts');
    const edge = { a: [-4, -4, 4] as api.Vec3, b: [4, -4, 4] as api.Vec3 };
    const weighted = sub.taken!(new Map<string, unknown>([['ids', [id]], ['opts.creases', [edge]], [CREASE_WEIGHT_KEY, 0.5]]));
    expect(weighted.has(CREASE_WEIGHT_KEY)).toBe(false);
    expect(argsOf('subdivideParts', weighted)).toEqual([[id], { creases: [{ ...edge, weight: 0.5 }] }]);
    // Weight without creases is dropped cleanly.
    const noCreases = sub.taken!(new Map<string, unknown>([['ids', [id]], [CREASE_WEIGHT_KEY, 0.25]]));
    expect(argsOf('subdivideParts', noCreases)).toEqual([[id]]);
    // Runs through real core with weighted creases.
    const after = run(d, sub.edits(argsOf('subdivideParts', weighted), ctx));
    expect(api.getPart(after, id)!.faces.length).toBeGreaterThan(6);
  });

  it("cutPart hides opts.keepCutter for shape cutters and reflects mode-aware defaults", () => {
    const cut = hullTool('cutPart');
    expect(shownRow(cut, 'opts.keepCutter', new Map<string, unknown>([['cutter', { part: 2 }]]))).toBe(true);
    expect(shownRow(cut, 'opts.keepCutter', new Map<string, unknown>([['cutter.frame', frameOn({ point: [0, 0, 5], normal: [0, 0, 1] })]]))).toBe(false);
    expect(shownRow(cut, 'opts.keepCutter', new Map())).toBe(false);
    expect([defaultKeepCutter('pocket'), defaultKeepCutter('hole'), defaultKeepCutter('intersect'), defaultKeepCutter(undefined)]).toEqual([true, true, true, true]);
    expect([defaultKeepCutter('subtract'), defaultKeepCutter('union')]).toEqual([false, false]);
  });

  it("the footer says live symmetry doesn't apply for array, symmetrize and fillet on a part that has it, and not for shell", () => {
    const live = { '1': { axis: 'x', at: 0, keep: 'positive' } as api.LiveSymmetry };
    for (const op of ['arrayPart', 'symmetrizePart', 'filletParts'] as const) {
      expect(notMirrored(op, [1], live), op).toBe(true);
      expect(notMirrored(op, [2], live), op).toBe(false);
    }
    for (const op of ['shellPart', 'deformPart', 'decimateParts'] as const) expect(notMirrored(op, [1], live), op).toBe(false);
  });

  it('retaking the part follows every start the user has not typed into; an edited field stays', () => {
    const { d } = design([[-2, -2, 0], [2, 2, 20]], [[-1, -1, 60], [1, 1, 100]]);
    const keys = ['range.axis', 'range.through', 'range.from', 'range.to'];
    const t = hullTool('deformPart');
    const box = (id: number): ReturnType<typeof boxOf> => boxOf(api.facesOf(d, id) as api.Face[]);
    const own = (id: number, values: Map<string, unknown>) => (k: string): unknown => t.start?.(k, { design: d, ids: [id], box: box(id), values });
    const values = new Map<string, unknown>();
    const started = new Map<string, unknown>();
    for (const k of keys) {
      const v = own(1, values)(k);
      values.set(k, v);
      started.set(k, v);
    }
    expect(values.get('range.to')).toBeCloseTo(10, 6);
    // The user typed From; the others were never touched.
    values.set('range.from', 5);
    retakeStarts(values, started, own(2, values));
    expect(values.get('range.from')).toBe(5);
    expect(values.get('range.to')).toBeCloseTo(20, 6);
    expect(values.get('range.through')).toEqual([0, 0, 80]);
    // Decimate's count follows the other part too.
    const dt = hullTool('decimateParts');
    const dv = new Map<string, unknown>([['opts.target.triangles', 6]]);
    const ds = new Map<string, unknown>([['opts.target.triangles', 6]]);
    retakeStarts(dv, ds, (k) => dt.start?.(k, { design: d, ids: [2], box: box(2), values: dv }));
    expect(dv.get('opts.target.triangles')).toBe(Math.floor(tris(api.facesOf(d, 2) as api.Face[]) / 2));
  });

  it("the panel sizes the step's arrow by the gizmo's own arrow length", () => {
    expect(ARROW_LEN).toBe(0.6);
  });

  it('a line step dragged to zero keeps its last direction, so the arrow stays to be dragged out again', () => {
    expect(stepDirection([0, 0, 0], [0, 0, 1])).toEqual([0, 0, 1]);
    expect(stepDirection([0, 3, 0], [0, 0, 1])).toEqual([0, 1, 0]);
  });

  it('symmetrize shades the side it discards: the negative side when it keeps the positive, the positive when it keeps the negative', () => {
    const sym = hullTool('symmetrizePart');
    expect(sym.shade?.(new Map<string, unknown>([['sym.axis', 'y'], ['sym.at', 2]]))).toEqual({ point: [0, 2, 0], normal: [0, -1, 0] });
    expect(sym.shade?.(new Map<string, unknown>([['sym.axis', 'z'], ['sym.at', 1], ['sym.keep', 'negative']]))).toEqual({ point: [0, 0, 1], normal: [0, 0, 1] });
    // Left to core's defaults: x = 0, the positive side kept
    expect(sym.shade?.(new Map())).toEqual({ point: [0, 0, 0], normal: [-1, 0, 0] });
  });
});

// ------------------------------------------------------------------ final review I1 and m1: rows after a step

describe("a tool's picked rows after a step on the design (undo, or Claude's edit)", () => {
  /** A box hull, its welded view, and edit mode's pick of its top face (z = 5). */
  function picked(): { d: api.Design; id: number; sel: EditSelection; top: number[] } {
    const { d, ids } = design([[-5, -5, -5], [5, 5, 5]]);
    const id = ids[0]!;
    const sel = new EditSelection(id, topologyOf(api.shownFaces(d, id)!.faces as api.Face[]), 'faces');
    const top = cw(sel.topology, (p) => p[2] > 4.9);
    sel.setMany(top, 'replace');
    return { d, id, sel, top };
  }
  const shapeIn = (d: api.Design) => (id: number): unknown => api.getPart(d, id)?.faces ?? null;
  const goneIn = (d: api.Design) => (id: number): boolean => api.getPart(d, id) === null;
  const from = (sel: EditSelection, id: number) => ({ edit: sel, parts: [id], active: id });
  const topZ = (d: api.Design, id: number): number => Math.max(...api.getPart(d, id)!.faces.flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos[2]))));
  /** Claude's edit: the same box with its faces in the opposite order, so every face index means another face. */
  const renumber = (d: api.Design, id: number): api.Design => api.applyEdits(d, [api.replaceGeometry(id, [...api.getPart(d, id)!.faces].reverse())]).design;

  it("Claude renumbers the faces: the row is filled again from edit mode's carried pick, and Apply pushes the same top face", () => {
    const { d, id, sel } = picked();
    const rows = new EditRows();
    const before = valueOf(pickValue('faces', from(sel, id)));
    rows.filled('1', 'faces', sel, shapeIn(d)(id));
    const after = renumber(d, id);
    // Edit mode carries its pick to the part's new welded view (EditMode.onPartChanged), then the panel hears the step.
    sel.carryTo(topologyOf(api.shownFaces(after, id)!.faces as api.Face[]));
    const r = rows.afterStep({ targets: [id], gone: goneIn(after), sel, shapeOf: shapeIn(after) });
    expect(r).toEqual({ refill: ['1'] });
    const now = valueOf(pickValue('faces', from(sel, id)));
    expect(now).not.toEqual(before);
    // The old indices push some other face; the carried ones push the top.
    expect(topZ(run(after, hullTool('pushPull').edits([id, before, { distance: 1 }], ctx)), id)).toBeCloseTo(5, 6);
    expect(topZ(run(after, hullTool('pushPull').edits([id, now, { distance: 1 }], ctx)), id)).toBeCloseTo(6, 6);
  });

  it('the pick was changed after the row was filled: the row can\'t be carried, so the panel closes with one line', () => {
    const { d, id, sel, top } = picked();
    const rows = new EditRows();
    const n = { pick: 'faces' as const };
    const value = rowValue(n, valueOf(pickValue('faces', from(sel, id))));
    rows.filled('1', 'faces', sel, shapeIn(d)(id));
    // The user picks another face with the row not following it.
    sel.setMany(cw(sel.topology, (p) => p[2] < -4.9), 'replace');
    rows.picked((key) => (key === '1' ? samePick(n, value, from(sel, id)) : true));
    const after = renumber(d, id);
    sel.carryTo(topologyOf(api.shownFaces(after, id)!.faces as api.Face[]));
    expect(rows.afterStep({ targets: [id], gone: goneIn(after), sel, shapeOf: shapeIn(after) })).toEqual({ close: TEXT.toolPanel.pickLost });
    // Picked back to what the row holds: carried again.
    const again = new EditRows();
    const s2 = picked();
    again.filled('1', 'faces', s2.sel, shapeIn(s2.d)(s2.id));
    s2.sel.setMany(cw(s2.sel.topology, (p) => p[2] < -4.9), 'replace');
    s2.sel.setMany(top, 'replace');
    again.picked((key) => (key === '1' ? samePick(n, value, from(s2.sel, s2.id)) : true));
    const a2 = renumber(s2.d, s2.id);
    s2.sel.carryTo(topologyOf(api.shownFaces(a2, s2.id)!.faces as api.Face[]));
    expect(again.afterStep({ targets: [s2.id], gone: goneIn(a2), sel: s2.sel, shapeOf: shapeIn(a2) })).toEqual({ refill: ['1'] });
  });

  it('edit mode left and opened again (a new pick object): the row is not carried; the panel closes', () => {
    const { d, id, sel } = picked();
    const rows = new EditRows();
    rows.filled('1', 'faces', sel, shapeIn(d)(id));
    const after = renumber(d, id);
    const fresh = new EditSelection(id, topologyOf(api.shownFaces(after, id)!.faces as api.Face[]), 'faces');
    expect(rows.afterStep({ targets: [id], gone: goneIn(after), sel: fresh, shapeOf: shapeIn(after) })).toEqual({ close: TEXT.toolPanel.pickLost });
    expect(rows.afterStep({ targets: [id], gone: goneIn(after), sel: null, shapeOf: shapeIn(after) })).toEqual({ close: TEXT.toolPanel.pickLost });
  });

  it("a step that leaves the row's part alone keeps the row as it is", () => {
    const { d, id, sel } = picked();
    const rows = new EditRows();
    rows.filled('1', 'faces', sel, shapeIn(d)(id));
    const after = api.applyEdits(d, [api.addPartOfType('Hull', { faces: api.box([20, 20, 20], [22, 22, 22]) })]).design;
    expect(rows.afterStep({ targets: [id], gone: goneIn(after), sel, shapeOf: shapeIn(after) })).toEqual({ refill: [] });
  });

  it("a step that lands while Apply commits, and makes it refuse: taken in after the refusal, so the rows are carried and the next Apply pushes the top (re-review N1)", () => {
    const { d, id, sel } = picked();
    const rows = new EditRows();
    const gate = new StepGate(d);
    rows.filled('1', 'faces', sel, shapeIn(d)(id));
    const stale = valueOf(pickValue('faces', from(sel, id)));
    // Apply commits; Claude's renumbering lands first, so the commit is refused.
    gate.applying = true;
    const after = renumber(d, id);
    sel.carryTo(topologyOf(api.shownFaces(after, id)!.faces as api.Face[]));
    expect(gate.take(after)).toBe(false); // Apply's own step is left alone
    expect(gate.between(after)).toBe(false); // edit mode's carry meanwhile is not the user re-picking
    // The refusal: the step that came meanwhile is taken in now.
    expect(gate.refused(after)).toBe(true);
    expect(gate.take(after)).toBe(true);
    expect(rows.afterStep({ targets: [id], gone: goneIn(after), sel, shapeOf: shapeIn(after) })).toEqual({ refill: ['1'] });
    expect(gate.between(after)).toBe(true);
    const carried = valueOf(pickValue('faces', from(sel, id)));
    expect(carried).not.toEqual(stale);
    expect(topZ(run(after, hullTool('pushPull').edits([id, carried, { distance: 1 }], ctx)), id)).toBeCloseTo(6, 6);
    // A refusal with no step meanwhile takes nothing in.
    gate.applying = true;
    expect(gate.refused(after)).toBe(false);
  });

  it('the part deleted while Apply commits: after the refusal the panel closes with its line (re-review N1)', () => {
    const { d, id, sel } = picked();
    const rows = new EditRows();
    const gate = new StepGate(d);
    rows.filled('1', 'faces', sel, shapeIn(d)(id));
    gate.applying = true;
    const after = api.applyEdits(d, [api.deletePart(id)]).design;
    expect(gate.take(after)).toBe(false);
    expect(gate.refused(after)).toBe(true);
    expect(gate.take(after)).toBe(true);
    expect(rows.afterStep({ targets: [id], gone: goneIn(after), sel: null, shapeOf: shapeIn(after) })).toEqual({ close: TEXT.toolPanel.partGone });
  });

  it('the target part deleted (by Claude, or an undo): the panel closes with one line (m1)', () => {
    const { d, id, sel } = picked();
    const rows = new EditRows();
    rows.filled('1', 'faces', sel, shapeIn(d)(id));
    const after = api.applyEdits(d, [api.deletePart(id)]).design;
    expect(rows.afterStep({ targets: [id], gone: goneIn(after), sel, shapeOf: shapeIn(after) })).toEqual({ close: TEXT.toolPanel.partGone });
    // An object-mode tool with no edit rows too.
    expect(new EditRows().afterStep({ targets: [id], gone: goneIn(after), sel: null, shapeOf: shapeIn(after) })).toEqual({ close: TEXT.toolPanel.partGone });
  });
});

describe('a tool that waits for two picks', () => {
  it('says what to pick before the edit is asked for', () => {
    for (const [op, a, b] of [['filletParts', 'a', 'b'], ['bridge', 'endA', 'endB']] as const) {
      expect(hullTool(op).idle!(new Map([[a, 1]]))).toBe(TEXT.toolPanel.hints[op]);
      expect(hullTool(op).idle!(new Map([[a, 1], [b, 2]]))).toBeNull();
    }
  });
});

describe("a hull tool's refusal in the panel", () => {
  it("gives core's places in the window's unit, with the unit", () => {
    const said = 'the lines part no face, at (10.0, -10.0, -3.0); run them from edge to edge';
    expect(placesIn(said, 'ft')).toBe('the lines part no face, at (10, -10, -3) ft; run them from edge to edge');
    expect(placesIn(said, 'm')).toBe('the lines part no face, at (3.05, -3.05, -0.91) m; run them from edge to edge');
    expect(placesIn('4 of its faces meet at the edge from (-10.0, 0.0, 20.0) to (10.0, 0.0, 20.0), and a line has two', 'm')).toBe('4 of its faces meet at the edge from (-3.05, 0, 6.1) m to (3.05, 0, 6.1) m, and a line has two');
    // Said once: a place that has its unit stays.
    expect(placesIn(placesIn(said, 'm'), 'm')).toBe(placesIn(said, 'm'));
    expect(placesIn('the corner at (1.000, 2.000, 3.000) m', 'ft')).toBe('the corner at (1.000, 2.000, 3.000) m');
  });

  it('waits for Apply while the knife has a line that does not end where it began', () => {
    const cut = (...points: api.Vec3[]) => new Map([['cut', { lines: [{ points, along: [0, 0, -1] }] }]]);
    const drawing = hullTool('knifeCut').drawing!;
    expect(drawing(cut([0, 0, 0], [1, 0, 0]))).toBe(true);
    expect(drawing(cut([0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 0, 0]))).toBe(false);
    expect(drawing(new Map())).toBe(false);
  });
});

describe('a tool begun with nothing to work on', () => {
  it('Bevel says what to pick instead of asking core about an empty list', () => {
    const idle = hullTool('bevelEdges').idle!;
    expect(idle(new Map())).toBe(TEXT.toolPanel.pickEdges);
    expect(idle(new Map([['edges.edges', []]]))).toBe(TEXT.toolPanel.pickEdges);
    expect(idle(new Map([['edges.edges', [{ a: 0, b: 1 }]]]))).toBeNull();
    expect(idle(new Map([['edges.sharperThanDeg', 30]]))).toBeNull();
  });
});

describe('placing furniture', () => {
  it("leaves the palette's notes out of the status bar, and keeps the others", () => {
    const notes = ['palette slot 2 now holds the image "Furniture weave" (the library\'s slot 2)', 'part 4 was added'];
    expect(placedNotes(notes, true)).toEqual(['part 4 was added']);
    expect(placedNotes(notes, false)).toEqual(notes);
  });
});
