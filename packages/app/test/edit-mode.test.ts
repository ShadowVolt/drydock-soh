// SPDX-License-Identifier: MIT
// Edit mode's DOM-free rules (renderer/model/edit-mode.ts, renderer/view/depth-pass.ts): an Alt press that stays put is
// a loop pick and one that moves is an orbit, which parts edit mode opens on and what it says otherwise, how a box
// combines with the pick, what a press on an element does and where its handles sit, and the depth unpacking the box
// select's visibility test reads.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import * as api from '@drydock-soh/core/api';
import type { Welded } from '../src/shared/packed-topology';
import { KEYMAP, withKeys } from '../src/shared/keys';
import * as THREE from 'three';
import { altClickIsLoop, EditMode, boxEdges, boxElements, boxHow, boxShown, editTarget, elementTargetOf, faceUnder, facesToHide, LoopHover, loopCutLines, nearestKept, pickForTweak } from '../src/renderer/model/edit-mode';
import { keptCut } from '../src/renderer/model/edit-selection';
import { ShipScene } from '../src/renderer/view/ship-scene';
import { EditSelection, topologyOf } from '../src/renderer/model/edit-selection';
import { ElementPreview, elementEdit, keptHalfMove, tweakSide } from '../src/renderer/model/element-transform';
import { mirrorPick } from '../src/renderer/model/symmetry-switch';
import { HANDLE_PX, layoutHandles } from '../src/renderer/view/handles';
import { dragFields, handlePlace, pressAction } from '../src/renderer/view/press';
import { GLOBAL_FRAME, type Frame } from '../src/renderer/view/orientation';
import { TransformSession } from '../src/renderer/view/transform';
import { depthStep, depthVisible, pointsInSight, unpackDepth } from '../src/renderer/view/depth-pass';
import { TEXT } from '../src/shared/text';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { registerEditActions } from '../src/renderer/model/edit-actions';
import { edgeElements, extrudeEdit, extrudeMoves } from '../src/renderer/model/edge-extrude';
import type { Selection } from '../src/renderer/view/picking';
import { partWords } from '../src/renderer/view/part-names';
import { loopHost, settle } from './helpers/loop-host';

/** The test's copy of three's packDepthToRGBA (src/renderers/shaders/ShaderChunk/packing.glsl.js), as bytes. */
function packDepth(v: number): [number, number, number, number] {
  if (v <= 0) return [0, 0, 0, 0];
  if (v >= 1) return [255, 255, 255, 255];
  const PackUpscale = 256 / 255;
  let vuf = Math.floor(v * 256 ** 3);
  const af = v * 256 ** 3 - vuf;
  const bf = (vuf / 256) % 1;
  vuf = Math.floor(vuf / 256);
  const gf = (vuf / 256) % 1;
  vuf = Math.floor(vuf / 256);
  const byte = (x: number): number => Math.round(Math.min(1, Math.max(0, x)) * 255);
  return [byte(vuf / 255), byte(gf * PackUpscale), byte(bf * PackUpscale), byte(af)];
}

/**
 * A tube seen side on in an orthographic view, as the depth pass would read it back: six stations 4 ft apart along y,
 * each 16 points round on a 5 ft circle, half a step off the axes, so each station's top two points (and bottom two)
 * share a place on screen, and at the open ends every far point shares one with a near point, on the outline. The
 * camera is 100 ft out on +x looking back; a pixel is 0.1 ft, y goes right and z up.
 */
function sideViewTube(): { points: api.Vec3[]; screen: (i: number) => [number, number, number]; drawn: (x: number, y: number) => number } {
  const ring = Array.from({ length: 16 }, (_, i) => {
    const a = (2 * Math.PI * (i + 0.5)) / 16;
    return [5 * Math.sin(a), 5 * Math.cos(a)] as const; // [x, z]
  });
  const points: api.Vec3[] = [];
  for (let k = 0; k < 6; k++) for (const [x, z] of ring) points.push([x, 4 * k, z]);
  const screen = (i: number): [number, number, number] => {
    const [x, y, z] = points[i]!;
    return [100 + 10 * y, 200 - 10 * z, 100 - x];
  };
  // The nearest surface at height z: the largest x where the ring's sides cross that height.
  const nearX = (z: number): number => {
    let best = -Infinity;
    ring.forEach(([xa, za], i) => {
      const [xb, zb] = ring[(i + 1) % 16]!;
      if (z < Math.min(za, zb) || z > Math.max(za, zb)) return;
      best = Math.max(best, za === zb ? Math.max(xa, xb) : xa + ((z - za) / (zb - za)) * (xb - xa));
    });
    return best;
  };
  const drawn = (px: number, py: number): number => {
    const y = (px + 0.5 - 100) / 10;
    const z = (200 - (py + 0.5)) / 10;
    if (y < 0 || y > 20) return Infinity;
    const x = nearX(z);
    return Number.isFinite(x) ? 100 - x : Infinity;
  };
  return { points, screen, drawn };
}

describe('edit mode rules', () => {
  it("edit mode's actions run on the pick, only in edit mode; framing with nothing picked frames the part, as in object mode", () => {
    const did: string[] = [];
    let picked = 0;
    let uvs = false;
    const edit = {
      setMode: (m: string) => void did.push(`mode ${m}`),
      get selection() {
        return { picked: Array.from({ length: picked }), all: () => void did.push('all'), none: () => void did.push('none'), invert: () => void did.push('invert') };
      },
      openSimilar: () => void did.push('similar'),
      frameOnPicked: () => void did.push('frame pick'),
      get correctUvs() {
        return uvs;
      },
      setCorrectUvs: (on: boolean) => void (uvs = on),
      hide: (unpicked?: boolean) => void did.push(unpicked ? 'hide unpicked' : 'hide picked'),
      showHidden: () => void did.push('show hidden'),
      userActed: () => void did.push('acted'),
    };
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    r.register('view.frameSelected', { run: () => void did.push('frame parts') });
    const off = registerEditActions(r, edit as never);
    expect(r.run('select.all', 'object')).toBe(false); // nothing for object mode here
    for (const a of ['select.faces', 'select.all', 'select.invert', 'select.similar', 'view.frameSelected'] as const) r.run(a, 'edit');
    picked = 2;
    r.run('view.frameSelected', 'edit');
    r.run('mesh.correctUvs', 'edit');
    expect(uvs).toBe(true);
    expect(did).toEqual(['mode faces', 'acted', 'all', 'acted', 'invert', 'acted', 'similar', 'acted', 'frame parts', 'acted', 'frame pick', 'acted', 'acted']);
    // Mesh › Show/Hide: H needs a pick; Shift+H and Alt+H don't.
    did.length = 0;
    for (const a of ['mesh.hide', 'mesh.hideUnpicked', 'mesh.showHidden'] as const) r.run(a, 'edit');
    expect(did).toEqual(['hide picked', 'acted', 'hide unpicked', 'acted', 'show hidden', 'acted']);
    picked = 0;
    expect(r.available('mesh.hide', 'edit')).toBe(TEXT.edit.nothingPicked);
    expect(r.available('mesh.hideUnpicked', 'edit')).toBe(true);
    off();
    expect(r.available('select.all', 'edit')).toBeNull();
  });

  it('Select More and Less run on the pick in edit mode only, and gray with nothing picked', () => {
    const did: string[] = [];
    let picked = 0;
    const edit = {
      get selection() {
        return { picked: Array.from({ length: picked }), grow: () => void did.push('grow'), shrink: () => void did.push('shrink') };
      },
      userActed: () => void did.push('acted'),
    };
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    const off = registerEditActions(r, edit as never);
    expect(r.run('select.more', 'object')).toBe(false);
    expect(r.available('select.more', 'edit')).toBe(TEXT.edit.nothingPicked);
    expect(r.available('select.less', 'edit')).toBe(TEXT.edit.nothingPicked);
    picked = 1;
    expect(r.available('select.more', 'edit')).toBe(true);
    r.run('select.more', 'edit');
    r.run('select.less', 'edit');
    expect(did).toEqual(['grow', 'acted', 'shrink', 'acted']);
    off();
  });

  it("after E on an edge, the pick is the new edge, carried by position as a move's pick is (plan E2 Task 13)", () => {
    const quad = api.mesh([[0, 0, 0], [2, 0, 0], [2, 2, 0], [0, 2, 0]], [[0, 1, 2, 3]]) as api.Face[];
    const r = api.applyEdit(api.newDesign('spacecraft', 'E'), api.addPartOfType('Hull', { faces: quad }));
    const id = (r.change as { added: readonly number[] }).added[0]!;
    const t = topologyOf(api.getPart(r.design, id)!.faces);
    const at = (tt: Welded, p: api.Vec3) => tt.points.findIndex((q) => q.every((x, k) => Math.abs(x - p[k]!) < 1e-9));
    const edge = t.edges.findIndex((e) => [at(t, [0, 2, 0]), at(t, [2, 2, 0])].every((i) => e.includes(i)));
    const s = new EditSelection(id, t, 'edges');
    s.click(edge, false);
    const after = api.applyEdits(r.design, extrudeEdit(id, edgeElements(t, [t.edges[edge]!]), [0, 0, 2], {}, {})).design;
    const moves = extrudeMoves(t, [t.edges[edge]!], [0, 0, 2]);
    expect(moves.map((m) => m.to).sort()).toEqual([[0, 2, 2], [2, 2, 2]]);
    const map = new Map(moves.map((m) => [m.from.join(), m.to]));
    s.carryTo(topologyOf(api.getPart(after, id)!.faces), (p) => map.get(p.join()) ?? p);
    const picked = (s.elements() as { edges: { a: api.Vec3; b: api.Vec3 }[] }).edges;
    expect(picked.length).toBe(1);
    expect([picked[0]!.a, picked[0]!.b].sort()).toEqual([[0, 2, 2], [2, 2, 2]]);
  });

  it('an Alt press that moves under 4 px is a loop; one that moves more is an orbit', () => {
    expect(altClickIsLoop([100, 100], [103, 102])).toBe(true);
    expect(altClickIsLoop([100, 100], [106, 100])).toBe(false);
    expect(altClickIsLoop([100, 100], [100, 100])).toBe(true);
    expect(altClickIsLoop([100, 100], [100, 104.5])).toBe(false);
  });

  it('edit mode opens on one active hull, mesh, room or state part, and says why not otherwise', () => {
    const d = api.applyEdits(api.newDesign('spacecraft', 'T'), [
      api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [1, 1, 1]) }),
      api.addPartOfType('Mesh', { faces: api.box([2, 0, 0], [3, 1, 1]) }),
      api.addRoom({ box: [[5, 0, 0], [15, 10, 8]] }, { name: 'Cabin' }),
      api.addPartOfType('Door', { faces: api.box([20, 0, 0], [21, 1, 1]) }),
    ]).design;
    const room = d.parts.find((p) => api.partTypeName(p.type) === 'RoomVoid')!;
    const door = d.parts.find((p) => api.partTypeName(p.type) === 'Door')!;
    expect(editTarget(d, [room.id], room.id)).toEqual({ part: room.id });
    expect(editTarget(d, [1], 1)).toEqual({ part: 1 });
    expect(editTarget(d, [1, 2], 2)).toEqual({ part: 2 });
    expect(editTarget(d, [door.id], door.id)).toEqual({ part: door.id });
    expect(editTarget(d, [], null)).toEqual({ refused: withKeys(TEXT.model.editNeedsOne, KEYMAP) });
    expect(editTarget(d, [9999], 9999)).toEqual({ refused: withKeys(TEXT.model.editNeedsOne, KEYMAP) });
  });

  it("a drag box replaces the pick, adds with Shift and takes away with Ctrl, as Blender's Select Box tool", () => {
    const drag = { armed: null, middle: false };
    expect(boxHow({ ...drag, shift: false, ctrl: false })).toBe('replace');
    expect(boxHow({ ...drag, shift: true, ctrl: false })).toBe('add');
    expect(boxHow({ ...drag, shift: false, ctrl: true })).toBe('remove');
    expect(boxHow({ ...drag, shift: true, ctrl: true })).toBe('remove');
  });

  it("B's box adds to the pick; Shift+B, Shift held, or a middle-button drag takes away, as Blender's B (review I-3)", () => {
    const keys = { shift: false, ctrl: false };
    expect(boxHow({ armed: 'add', middle: false, ...keys })).toBe('add');
    expect(boxHow({ armed: 'add', middle: false, ...keys, ctrl: true })).toBe('add');
    expect(boxHow({ armed: 'add', middle: false, ...keys, shift: true })).toBe('remove');
    expect(boxHow({ armed: 'add', middle: true, ...keys })).toBe('remove');
    expect(boxHow({ armed: 'remove', middle: false, ...keys })).toBe('remove');
    expect(boxHow({ armed: 'remove', middle: true, ...keys })).toBe('remove');
  });

  it('an edges box takes the edges wholly inside it; with none, the edges crossing it, as Blender does (Task 9 review m5)', () => {
    // A 2 by 1 grid of unit quads on z = 0, seen from above at 100 px a foot.
    const faces = api.mesh([[0, 0, 0], [1, 0, 0], [2, 0, 0], [0, 1, 0], [1, 1, 0], [2, 1, 0]], [[0, 1, 4, 3], [1, 2, 5, 4]]) as api.Face[];
    const t = topologyOf(faces);
    const project = (p: api.Vec3): readonly [number, number] => [p[0] * 100, p[1] * 100];
    const all = (): boolean => true;
    const ends = (e: number): string => t.edges[e]!.map((i) => t.points[i]!.slice(0, 2).join(',')).sort().join(' ');
    // Round the whole left quad: its four sides, and nothing that only crosses.
    expect(boxEdges(t, [-10, -10, 110, 110], project, all).map(ends).sort()).toEqual(['0,0 0,1', '0,0 1,0', '0,1 1,1', '1,0 1,1']);
    // A thin box across the middle of both quads holds no edge whole: the three upright edges crossing it are taken.
    expect(boxEdges(t, [-10, 40, 210, 60], project, all).map(ends).sort()).toEqual(['0,0 0,1', '1,0 1,1', '2,0 2,1']);
    // An edge with an end out of sight is left out either way.
    const hidden = t.points.findIndex((p) => p[0] === 2 && p[1] === 0);
    expect(boxEdges(t, [-10, 40, 210, 60], project, (i) => i !== hidden).map(ends).sort()).toEqual(['0,0 0,1', '1,0 1,1']);
  });

  it('in X-Ray a box takes the faces behind as well', () => {
    // A closed 2 ft box seen from the front (looking along +y), 100 px a foot: x right, z up. Its front face (y = 0)
    // and back face (y = 2) fall on the same place on screen.
    const t = topologyOf(api.box([0, 0, 0], [2, 2, 2]) as api.Face[]);
    const s = new EditSelection(1, t, 'faces');
    const project = (p: api.Vec3): readonly [number, number] => [p[0] * 100, 200 - p[2] * 100];
    // In solid shading the depth pass sees the front points only.
    const inSight = () => (i: number): boolean => t.points[i]![1] === 0;
    const facing = (y: number): number[] => t.faces.flatMap((c, f) => (c.length && c.every((q) => t.points[q]![1] === y) ? [f] : []));
    const middle = [50, 50, 150, 150] as const;
    const solid = boxElements(s, middle, project, boxShown(false, s, inSight));
    expect(solid).toEqual(facing(0));
    const through = boxElements(s, middle, project, boxShown(true, s, inSight));
    expect(through).toEqual([...facing(0), ...facing(2)].sort((a, b) => a - b));
    // Edit mode's hidden faces stay out of an X-Ray box (pre-flight F17).
    s.setHidden(facing(2));
    expect(boxElements(s, middle, project, boxShown(true, s, inSight))).toEqual(facing(0));
  });

  it('in an orthographic side view only the near points are in sight, though far ones share their place or sit on the outline (review I-1)', () => {
    const { points, screen, drawn } = sideViewTube();
    const seen = pointsInSight(points.length, screen, drawn, 400, 400, (along) => depthStep({ ortho: true, near: 1, far: 101_000 }, along));
    const near = points.flatMap((p, i) => (p[0] > 0 ? [i] : []));
    expect(near.length).toBe(48);
    expect(points.flatMap((_, i) => (seen(i) ? [i] : []))).toEqual(near);
  });

  it("depth unpacks as three packs it, to the packing's own precision (review m-8)", () => {
    // Eight places: an error in the third byte's factor (65000 for 65536) is about 1e-7, which six places let through.
    for (const v of [0.37, 0.999123, 0.5, 0.123456789, 0.9999999, 0.000123]) expect(unpackDepth(...packDepth(v))).toBeCloseTo(v, 8);
    expect(unpackDepth(255, 255, 255, 255)).toBeGreaterThan(0.999);
  });

  it('a point off screen but in front of the camera counts as in sight, so its edge can still be picked on screen (review m-1)', () => {
    const places: [number, number, number][] = [[-50, 10, 20], [500, 10, 20], [10, 10, -5], [10, 10, 20]];
    const seen = pointsInSight(4, (i) => places[i]!, () => 10, 100, 100, () => 0.01);
    expect([0, 1, 2, 3].map(seen)).toEqual([true, true, false, false]); // behind the camera: no; on screen behind what is drawn: no
  });

  it('a point is visible when it is no more than the slack behind the depth drawn at its pixel, measured along the view', () => {
    // Linear depths in feet: drawn surface at 100 ft, a slack of 0.4 ft.
    expect(depthVisible(100, 100, 0.4)).toBe(true);
    expect(depthVisible(100.4, 100, 0.4)).toBe(true);
    expect(depthVisible(101, 100, 0.4)).toBe(false);
    expect(depthVisible(50, 100, 0.4)).toBe(true); // in front of what is drawn
    expect(depthVisible(100, Infinity, 0.4)).toBe(true); // nothing drawn there
  });

  it("the slack is the depth pass's precision where the point is, not a share of the distance (review I-2)", () => {
    // The view's planes as applyOrbit sets them for a camera 200 ft out: near 1% of that, far 1000 times it plus 1000.
    const persp = { ortho: false, near: 2, far: 201_000 };
    const ortho = { ortho: true, near: 2, far: 201_000 };
    // A thin plate seen face on, zoomed out: its back face 0.3 ft behind the front one, both well within reach.
    for (const v of [persp, ortho]) {
      expect(depthStep(v, 200.3)).toBeLessThan(0.15);
      expect(depthVisible(200, 200, depthStep(v, 200))).toBe(true);
      expect(depthVisible(200.3, 200, depthStep(v, 200.3))).toBe(false);
    }
    // Perspective depth bunches up toward the far plane: the step grows with the square of the distance.
    expect(depthStep(persp, 400) / depthStep(persp, 200)).toBeCloseTo(4, 6);
    expect(depthStep(ortho, 400)).toBe(depthStep(ortho, 200));
  });

  it('a thin plate seen face on, zoomed out, shows its front corners and hides its back ones, which share their places (review I-2)', () => {
    // Orthographic, 200 ft out: the front face fills pixels 100 to 299 each way at 200 ft; the back corners are 0.3 ft
    // further, each on a front corner's place, two of them on pixels the front face covers and two just off it.
    const corners: [number, number][] = [[100, 100], [300, 100], [100, 300], [300, 300]];
    const screen = (i: number): [number, number, number] => [...corners[i % 4]!, i < 4 ? 200 : 200.3];
    const drawn = (x: number, y: number): number => (x >= 100 && x < 300 && y >= 100 && y < 300 ? 200 : Infinity);
    const seen = pointsInSight(8, screen, drawn, 400, 400, (along) => depthStep({ ortho: true, near: 2, far: 201_000 }, along));
    expect([0, 1, 2, 3, 4, 5, 6, 7].filter(seen)).toEqual([0, 1, 2, 3]);
  });

  /** A 2 by 2 grid of unit quads on z = 0, faces in rows from (0, 0): face 1 is the one from x 1 to 2, y 0 to 1. */
  const grid2 = (): api.Face[] =>
    api.mesh([0, 1, 2].flatMap((y) => [0, 1, 2].map((x) => [x, y, 0] as api.Vec3)), [[0, 1, 4, 3], [1, 2, 5, 4], [3, 4, 7, 6], [4, 5, 8, 7]]) as api.Face[];

  it('a press on an unpicked face with the Select tool picks it and tweaks; on empty space it boxes', () => {
    const sel = new EditSelection(1, topologyOf(grid2()), 'faces');
    const face = (lo: [number, number]): number => sel.topology.faces.findIndex((c) => c.every((p) => {
      const q = sel.topology.points[p]!;
      return q[0] >= lo[0] && q[0] <= lo[0] + 1 && q[1] >= lo[1] && q[1] <= lo[1] + 1;
    }));
    const [f1, f2] = [face([1, 0]), face([0, 1])];
    expect(f1).toBeGreaterThanOrEqual(0);
    const act = (tool: 'select' | 'move', element: number | null): string =>
      pressAction({ tool, target: elementTargetOf(sel, element), shift: false, ctrl: false, boxArmed: false, still: false });
    // Nothing picked: the Select tool on face 1 picks it, then tweaks; nothing under the press is a box.
    expect(act('select', f1)).toBe('pickThenTweak');
    pickForTweak(sel, f1);
    expect(sel.picked).toEqual([f1]);
    expect(act('select', null)).toBe('box');
    // Face 1 picked, the Move tool: a press on face 2 boxes; on face 1 it tweaks.
    expect(act('move', f2)).toBe('box');
    expect(act('move', f1)).toBe('tweak');
    // A tweak with the Select tool on a face already picked keeps the pick as it is.
    expect(act('select', f1)).toBe('tweak');
  });

  it('in points mode a press is on the picked set when the point is one of the picked points', () => {
    const sel = new EditSelection(1, topologyOf(grid2()), 'points');
    sel.setMany([0, 4], 'replace');
    expect(elementTargetOf(sel, 4)).toEqual({ element: 4, picked: true, far: false });
    expect(elementTargetOf(sel, 5)).toEqual({ element: 5, picked: false, far: false });
    expect(elementTargetOf(sel, null)).toBeNull();
  });

  it("handles sit at the picked points' median and keep their lock", () => {
    const faces = grid2();
    const sel = new EditSelection(1, topologyOf(faces), 'points');
    const at = (p: api.Vec3): number => sel.topology.points.findIndex((q) => q.every((v, k) => v === p[k]));
    sel.setMany([at([0, 0, 0]), at([2, 0, 0])], 'replace');
    const place = handlePlace({ tool: 'move', off: false, session: null, drag: null, edit: sel, object: () => null });
    expect(place).toEqual({ pivot: [1, 0, 0], only: null, frame: GLOBAL_FRAME });
    // In the header's orientation: the frame given; during a handle drag, the session's lock's.
    const turned: Frame = [[0, 1, 0], [-1, 0, 0], [0, 0, 1]];
    expect(handlePlace({ tool: 'move', off: false, session: null, drag: null, edit: sel, object: () => null, frame: () => turned })?.frame).toBe(turned);
    const dragging = { matrix: () => api.identity(), lock: { kind: 'axis', axis: 0, frame: turned, orientation: 'local' } as const };
    expect(handlePlace({ tool: 'move', off: false, session: dragging, drag: { axis: 0, pivot: [1, 0, 0] }, edit: sel, object: () => null, frame: () => GLOBAL_FRAME })).toEqual({ pivot: [1, 0, 0], only: 0, frame: turned });
    // None with the Select tool, nothing picked, or Set scale... or the loft holding the pointer.
    expect(handlePlace({ tool: 'select', off: false, session: null, drag: null, edit: sel, object: () => null })).toBeNull();
    expect(handlePlace({ tool: 'move', off: true, session: null, drag: null, edit: sel, object: () => null })).toBeNull();
    expect(handlePlace({ tool: 'move', off: false, session: null, drag: null, edit: new EditSelection(1, sel.topology), object: () => ({ pivot: [9, 9, 9], only: null }) })).toBeNull();

    // Looking down -y at 0.01 ft a pixel: x is right on screen. A drag on the x arrow by 100 px to the right.
    const ftPerPx = 0.01;
    const project = (p: api.Vec3): [number, number] => [400 + p[0] / ftPerPx, 300 - p[2] / ftPerPx];
    const l = layoutHandles(place!.pivot, project, ftPerPx);
    const press: [number, number] = [l.pivotPx[0] + HANDLE_PX * 0.7, l.pivotPx[1]];
    const drag = { kind: 'handle', axis: 0, press, shift: false } as const;
    const s = new TransformSession({
      mode: 'move', ids: [1], pivot: place!.pivot, viewRight: [1, 0, 0], viewUp: [0, 0, 1], viewToward: [0, -1, 0], ftPerPx,
      pivotPx: l.pivotPx, startPx: press, units: 'ft', snapFt: 1, ...dragFields('move', drag, ftPerPx, [800, 600]),
    });
    s.pointer([press[0] + 100, press[1] + 7], { ctrl: false, shift: false });
    expect(s.lock).toEqual({ kind: 'axis', axis: 0 });
    expect(s.matrix()).toEqual(api.translation([1, 0, 0]));
    // The edit moves the two picked points 1 ft along x, and nothing else.
    const d = api.applyEdit(api.newDesign('spacecraft', 'T'), api.addPartOfType('Hull', { faces })).design;
    const moved = api.applyEdits(d, elementEdit(1, sel.elements()!, s.matrix(), {}, 'keep')).design;
    const pts = topologyOf(api.getPart(moved, 1)!.faces as api.Face[]).points.map((p) => p.join(','));
    expect(pts).toContain('3,0,0');
    expect(pts).not.toContain('0,0,0');
    expect(pts).not.toContain('2,0,0');
    expect(pts).toContain('2,1,0');
  });

  describe('a Tweak on the mirrored half follows the pointer (fix I-1)', () => {
    // A strip of four unit faces from x = -2 to 2 on z = 0, live symmetry on x = 0 keeping +x. Seen from the top at
    // 0.01 ft a pixel: x is right on screen, y up.
    const sym = { axis: 'x', at: 0, keep: 'positive' } as const;
    const faces = api.mesh([0, 1].flatMap((y) => [-2, -1, 0, 1, 2].map((x) => [x, y, 0] as api.Vec3)), [[0, 1, 6, 5], [1, 2, 7, 6], [2, 3, 8, 7], [3, 4, 9, 8]]) as api.Face[];
    const ftPerPx = 0.01;
    const project = (p: api.Vec3): [number, number] => [400 + p[0] / ftPerPx, 300 - p[1] / ftPerPx];
    const setup = () => {
      const sel = new EditSelection(1, topologyOf(faces), 'faces');
      const t = sel.topology;
      sel.setMirror((mode, i) => mirrorPick(t, mode, i, sym));
      const faceWhere = (lo: number): number => t.faces.findIndex((c) => c.every((q) => t.points[q]![0] >= lo && t.points[q]![0] <= lo + 1));
      return { sel, t, far: faceWhere(-2), kept: faceWhere(1) };
    };
    /** Starts a tweak of `mode` pressed at `press` on the far face, as the view does; gives the session and its side. */
    const tweakOnFar = (sel: EditSelection, mode: 'move' | 'rotate', press: [number, number]) => {
      const side = tweakSide(sel.pivot()!, sym, true);
      const drag = { kind: 'tweak', press, far: true } as const;
      const s = new TransformSession({
        mode, ids: [1], pivot: side.pivot, viewRight: [1, 0, 0], viewUp: [0, 1, 0], viewToward: [0, 0, 1], ftPerPx,
        pivotPx: project(side.pivot), startPx: press, units: 'ft', snapFt: 1, ...dragFields(mode, drag, ftPerPx, [800, 600]),
      });
      return { s, side };
    };
    /** The preview and the confirmed edit of matrix `m` on the pick: every previewed point is a point of the result. */
    const previewIsConfirm = (sel: EditSelection, m: api.Mat4): Float32Array => {
      const pos = new ElementPreview(sel.topology, sel.pointIndices(), [sym], sym).positions(m);
      const d = api.applyEdit(api.newDesign('spacecraft', 'T'), api.addPartOfType('Hull', { faces })).design;
      const after = topologyOf(api.getPart(api.applyEdits(d, elementEdit(1, sel.elements()!, m, { '1': sym }, 'keep')).design, 1)!.faces as api.Face[]).points;
      for (let i = 0; i < sel.topology.points.length; i++) {
        const p = [pos[3 * i]!, pos[3 * i + 1]!, pos[3 * i + 2]!];
        expect(after.some((q) => q.every((v, k) => Math.abs(v - p[k]!) < 1e-4)), `point ${i} previewed at ${p}`).toBe(true);
      }
      return pos;
    };

    it('a press on a -x face is on the far half; the pick and the handles stay on the kept half', () => {
      const { sel, far, kept } = setup();
      expect(elementTargetOf(sel, far)).toEqual({ element: far, picked: false, far: true });
      pickForTweak(sel, far);
      expect(sel.picked).toEqual([kept]);
      expect(elementTargetOf(sel, far)).toEqual({ element: far, picked: true, far: true });
      expect(elementTargetOf(sel, kept)).toEqual({ element: kept, picked: true, far: false });
      // The handles sit at the kept half's median, so a handle drag is on the kept half and needs no mirroring.
      expect(handlePlace({ tool: 'move', off: false, session: null, drag: null, edit: sel, object: () => null })?.pivot).toEqual([1.5, 0.5, 0]);
      expect(tweakSide(sel.pivot()!, sym, false)).toEqual({ pivot: [1.5, 0.5, 0], flip: null });
      expect(tweakSide(sel.pivot()!, undefined, true)).toEqual({ pivot: [1.5, 0.5, 0], flip: null });
    });

    it('a Move tweak 50 px right on the -x face moves it right with the pointer, and its +x partner mirrors it', () => {
      const { sel, t, far } = setup();
      pickForTweak(sel, far);
      const press = project([-1.5, 0.5, 0]);
      const { s, side } = tweakOnFar(sel, 'move', press);
      expect(side.pivot).toEqual([-1.5, 0.5, 0]);
      s.pointer([press[0] + 50, press[1]], { ctrl: false, shift: false });
      expect(s.matrix()).toEqual(api.translation([0.5, 0, 0]));
      const m = keptHalfMove(s.matrix(), side.flip);
      const pos = previewIsConfirm(sel, m);
      const x = (p: api.Vec3): number => pos[3 * t.points.findIndex((q) => q.every((v, k) => v === p[k]))]!;
      // The face under the cursor: x -2 and -1 go to -1.5 and -0.5, with the pointer.
      expect([x([-2, 0, 0]), x([-1, 0, 0]), x([-2, 1, 0]), x([-1, 1, 0])]).toEqual([-1.5, -0.5, -1.5, -0.5]);
      // Its +x partner goes the other way, as the mirror of it.
      expect([x([2, 0, 0]), x([1, 0, 0]), x([2, 1, 0]), x([1, 1, 0])]).toEqual([1.5, 0.5, 1.5, 0.5]);
    });

    it('a Rotate tweak on the -x face turns it the way the pointer turns, about its own median', () => {
      const { sel, t, far } = setup();
      pickForTweak(sel, far);
      // Pressed right of the far face's median, then swung a quarter turn anticlockwise on screen.
      const c = project([-1.5, 0.5, 0]);
      const press: [number, number] = [c[0] + 40, c[1]];
      const { s, side } = tweakOnFar(sel, 'rotate', press);
      s.pointer([c[0], c[1] - 40], { ctrl: false, shift: false });
      const grabbed = s.matrix();
      const pos = previewIsConfirm(sel, keptHalfMove(grabbed, side.flip));
      for (const q of t.faces[far]!) {
        // Each corner of the face under the cursor goes where the pointer's turn about its median takes it.
        const want = api.applyPoint(grabbed, t.points[q]!);
        expect(Math.hypot(want[0] - t.points[q]![0], want[1] - t.points[q]![1])).toBeGreaterThan(0.5);
        [0, 1, 2].forEach((k) => expect(pos[3 * q + k]).toBeCloseTo(want[k]!, 5));
      }
      // A quarter turn anticlockwise on screen takes the corner at (-1, 0) to (-1, 1) about (-1.5, 0.5).
      const corner = t.points.findIndex((q) => q[0] === -1 && q[1] === 0);
      expect(pos[3 * corner]).toBeCloseTo(-1, 5);
      expect(pos[3 * corner + 1]).toBeCloseTo(1, 5);
    });
  });

  it('during a handle drag only the dragged handle shows, carried along by the preview', () => {
    const sel = new EditSelection(1, topologyOf(grid2()), 'points');
    sel.setMany([0], 'replace');
    const session = { matrix: () => api.translation([0, 0, 2]) };
    const drag = { axis: 2 as const, pivot: [0, 0, 0] as api.Vec3 };
    expect(handlePlace({ tool: 'move', off: false, session, drag, edit: sel, object: () => null })).toEqual({ pivot: [0, 0, 2], only: 2, frame: GLOBAL_FRAME });
    // A tweak or a keyed G, R or S shows none.
    expect(handlePlace({ tool: 'move', off: false, session, drag: { ...drag, axis: null }, edit: sel, object: () => null })).toBeNull();
    expect(handlePlace({ tool: 'move', off: false, session, drag: null, edit: sel, object: () => null })).toBeNull();
  });
});

describe("loop cut's hover: the loop that would be cut, from core's face loop", () => {
  // A lofted tube, 16 points round, along y from 0 to 8 in two rows of faces.
  const tube = api.sectionLoft({
    frames: [0, 4, 8].map((y) => ({ origin: [0, y, 0] as api.Vec3, u: [0, 0, 1] as api.Vec3, v: [1, 0, 0] as api.Vec3, profile: api.ellipseProfile(6, 6, 16) })),
    caps: 'none',
  }) as api.Face[];
  const t = topologyOf(tube);
  /** The edge from y = 0 to y = 4 on the tube's +x side, its `a` end at `aY`. */
  const rail = t.edges.findIndex(([a, b]) => t.points[a]![0] > 2 && t.points[b]![0] > 2 && Math.min(t.points[a]![1], t.points[b]![1]) === 0 && Math.max(t.points[a]![1], t.points[b]![1]) === 4);
  const aY = t.points[t.edges[rail]![0]]![1];
  const ring = api.faceLoop(tube, { a: [...t.points[t.edges[rail]![0]]!] as api.Vec3, b: [...t.points[t.edges[rail]![1]]!] as api.Vec3 });

  it('one cut is a closed ring across every face of the loop, through the middle of each crossed edge', () => {
    expect(ring).toHaveLength(16);
    const lines = loopCutLines(t, ring, rail, { count: 1 });
    expect(lines).toHaveLength(16);
    for (const [p, q] of lines) {
      expect(p[1]).toBeCloseTo(2, 9);
      expect(q[1]).toBeCloseTo(2, 9);
    }
    // Two cuts: two rings, at a third and two thirds
    const two = loopCutLines(t, ring, rail, { count: 2 });
    expect(two).toHaveLength(32);
    expect([...new Set(two.flatMap(([p, q]) => [p[1], q[1]]).map((y) => y.toFixed(6)))].sort()).toEqual(['1.333333', '2.666667']);
    // `at` measures from the edge's a end, as core's loop cut does
    const at = loopCutLines(t, ring, rail, { at: 0.25 });
    expect(at).toHaveLength(16);
    for (const [p] of at) expect(p[1]).toBeCloseTo(aY === 0 ? 1 : 3, 9);
  });

  it('the hover asks core once per edge it comes over, not per pointer move; the count redraws without asking', async () => {
    const asked: number[] = [];
    const drawn: (number | null)[] = [];
    let cuts: { count?: number; at?: number } = { count: 1 };
    const hover = new LoopHover({
      ask: (edge) => {
        asked.push(edge);
        return Promise.resolve({ ok: true, faces: ring });
      },
      draw: (lines) => drawn.push(lines === null ? null : lines.length),
      topology: () => t,
      cuts: () => cuts,
    });
    hover.over(rail);
    hover.over(rail);
    hover.over(rail);
    await Promise.resolve();
    await Promise.resolve();
    expect(asked).toEqual([rail]);
    expect(hover.edge).toBe(rail);
    expect(drawn.at(-1)).toBe(16);
    cuts = { count: 3 };
    hover.redraw();
    expect(asked).toEqual([rail]);
    expect(drawn.at(-1)).toBe(48);
    // Off every edge: nothing drawn; back on, asked again
    hover.over(null);
    expect(drawn.at(-1)).toBeNull();
    expect(hover.edge).toBeNull();
    hover.over(rail);
    await Promise.resolve();
    await Promise.resolve();
    expect(asked).toEqual([rail, rail]);
    // An answer for an edge the pointer has left is dropped
    const other = t.edges.findIndex((_, e) => e !== rail);
    hover.over(other);
    hover.over(null);
    await Promise.resolve();
    await Promise.resolve();
    expect(drawn.at(-1)).toBeNull();
  });
});

describe('what H and Shift+H hide', () => {
  // A 3 by 3 grid of unit quads on z = 0 as a Mesh part: the middle point (1, 1) is a corner of 4 faces.
  const vs: [number, number, number][] = [];
  for (let i = 0; i <= 3; i++) for (let j = 0; j <= 3; j++) vs.push([j, i, 0]);
  const polys: number[][] = [];
  for (let i = 0; i < 3; i++) for (let j = 0; j < 3; j++) polys.push([i * 4 + j, i * 4 + j + 1, i * 4 + j + 5, i * 4 + j + 4]);
  const d = api.applyEdits(api.newDesign('spacecraft', 'Hide'), [api.addPartOfType('Mesh', { faces: api.mesh(vs, polys) })]).design;
  const part = d.parts[0]!;
  const t = topologyOf(part.faces as api.Face[]);
  const at = (x: number, y: number): number => t.points.findIndex((p) => p[0] === x && p[1] === y);
  const faceAt = (x: number, y: number): number => t.faces.findIndex((c) => c.every((q) => t.points[q]![0]! >= x && t.points[q]![0]! <= x + 1 && t.points[q]![1]! >= y && t.points[q]![1]! <= y + 1));
  const around = [faceAt(0, 0), faceAt(1, 0), faceAt(0, 1), faceAt(1, 1)].sort((a, b) => a - b);
  const all = t.faces.map((_, f) => f);

  it('points: H hides the faces round the picked point; Shift+H hides the rest and keeps those shown', () => {
    const s = new EditSelection(part.id, t, 'points');
    s.click(at(1, 1), false);
    expect(facesToHide(part, s, false)).toEqual(around);
    // Blender would also hide the faces round the point (each has an unpicked corner); then the point itself would go.
    expect(facesToHide(part, s, true)).toEqual(all.filter((f) => !around.includes(f)));
  });

  it('edges: Shift+H keeps the two faces on the picked edge', () => {
    const s = new EditSelection(part.id, t, 'edges');
    const e = t.edges.findIndex(([a, b]) => (a === at(1, 1) && b === at(1, 2)) || (b === at(1, 1) && a === at(1, 2)));
    s.click(e, false);
    const on = [faceAt(0, 1), faceAt(1, 1)].sort((a, b) => a - b);
    expect(facesToHide(part, s, false)).toEqual(on);
    expect(facesToHide(part, s, true)).toEqual(all.filter((f) => !on.includes(f)));
  });

  it("faces: Shift+H hides every other shown face, as Blender's; what is hidden already is left out; nothing picked hides all", () => {
    const s = new EditSelection(part.id, t, 'faces');
    s.click(faceAt(2, 2), false);
    expect(facesToHide(part, s, false)).toEqual([faceAt(2, 2)]);
    s.setHidden([faceAt(0, 0)]);
    expect(facesToHide(part, s, true)).toEqual(all.filter((f) => f !== faceAt(2, 2) && f !== faceAt(0, 0)));
    s.none();
    expect(facesToHide(part, s, false)).toEqual([]);
    expect(facesToHide(part, s, true)).toEqual(all.filter((f) => f !== faceAt(0, 0)));
  });
});

describe("edit mode follows the view's cut (door builder Task 8, fix round 1)", () => {
  // A closed 2 ft box seen from the front (looking along +y), 100 px a foot: x right, z up. The cut keeps z ≤ 1, so the
  // four top points are cut away; the front points (y = 0) are the ones in sight in solid shading.
  const t = topologyOf(api.box([0, 0, 0], [2, 2, 2]) as api.Face[]);
  const project = (p: api.Vec3): readonly [number, number] => [p[0] * 100, 200 - p[2] * 100];
  const kept = (i: number): boolean => t.points[i]![2] <= 1;
  const cut = keptCut(t, [new THREE.Plane(new THREE.Vector3(0, 0, -1), 1)]);
  const inSight = () => (i: number): boolean => t.points[i]![1] === 0;
  const all = [-10, -10, 210, 210] as const;
  const pts = (ids: number[]): string[] => ids.map((i) => t.points[i]!.join(',')).sort();
  const faceCorners = (ids: number[]): string[] => ids.map((f) => [...new Set(t.faces[f]!.map((q) => t.points[q]!.join(',')))].sort().join(' ')).sort();
  const cornersOf = (pred: (p: api.Vec3) => boolean): string[] =>
    t.faces.flatMap((c, f) => (c.length && c.every((q) => pred(t.points[q]! as api.Vec3)) ? [f] : [])).map((f) => [...new Set(t.faces[f]!.map((q) => t.points[q]!.join(',')))].sort().join(' ')).sort();

  it('a box takes no point the cut hides, in solid and in X-Ray', () => {
    const s = new EditSelection(1, t, 'points');
    expect(pts(boxElements(s, all, project, boxShown(true, s, inSight), cut))).toEqual(['0,0,0', '0,2,0', '2,0,0', '2,2,0']);
    expect(pts(boxElements(s, all, project, boxShown(false, s, inSight), cut))).toEqual(['0,0,0', '2,0,0']);
  });

  it('a box takes an edge with a kept end, not one wholly cut away; a cut-away end does not hide the rest', () => {
    const s = new EditSelection(1, t, 'edges');
    const ends = (e: number): string => t.edges[e]!.map((i) => t.points[i]!.join(',')).sort().join(' ');
    const through = boxElements(s, all, project, boxShown(true, s, inSight), cut).map(ends);
    expect(through).toHaveLength(8); // the bottom four and the four uprights
    for (const e of through) expect(e).toMatch(/,0( |$)/);
    // Solid: the front bottom edge and the two front uprights, whose top ends the cut takes away.
    expect(boxElements(s, all, project, boxShown(false, s, inSight), cut).map(ends).sort()).toEqual(['0,0,0 0,0,2', '0,0,0 2,0,0', '2,0,0 2,0,2']);
  });

  it('a box takes a face the cut slices, not one wholly cut away', () => {
    const s = new EditSelection(1, t, 'faces');
    // X-Ray: every face but the top.
    const notTop = faceCorners(t.faces.flatMap((c, f) => (c.length && c.some(kept) ? [f] : [])));
    expect(notTop.length).toBeGreaterThan(0);
    expect(faceCorners(boxElements(s, all, project, boxShown(true, s, inSight), cut))).toEqual(notTop);
    // Solid: the front face alone (its kept corners in sight).
    expect(faceCorners(boxElements(s, all, project, boxShown(false, s, inSight), cut))).toEqual(cornersOf((p) => p[1] === 0));
  });

  it('a click takes no point or edge the cut hides, and takes an edge the cut slices', () => {
    const shown = (): boolean => true;
    const pickable = (): boolean => true;
    // On the top front corner (cut away): nothing; without the cut, that corner.
    expect(nearestKept('points', t, [0, 0], project, shown, pickable, null)).toBe(t.points.findIndex((p) => p.join(',') === '0,0,2'));
    expect(nearestKept('points', t, [0, 0], project, shown, pickable, cut)).toBeNull();
    // On the middle of the top front edge: nothing. On the middle of the front left upright: that edge.
    expect(nearestKept('edges', t, [100, 0], project, shown, pickable, cut)).toBeNull();
    const upright = nearestKept('edges', t, [0, 100], project, shown, pickable, cut);
    expect(upright === null ? null : t.edges[upright]!.map((i) => t.points[i]!.join(',')).sort()).toEqual(['0,0,0', '0,0,2']);
    // In solid, a cut-away end doesn't count as out of sight.
    const front = (i: number): boolean => t.points[i]![1] === 0 && t.points[i]![2] === 0;
    expect(nearestKept('edges', t, [0, 100], project, front, pickable, cut)).toBe(upright);
  });

  it("a face click passes through what the cut hides to what is drawn, and takes nothing where nothing is", () => {
    const design = api.applyEdit(api.newDesign('spacecraft', 'T'), api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [2, 2, 2]) })).design;
    const scene = new ShipScene({ texture: () => null, clear: () => {} });
    scene.load(design);
    const mesh = scene.object(1)!;
    const maps = scene.drawnMaps(1)!;
    const cut = [new THREE.Plane(new THREE.Vector3(0, 0, -1), 1)];
    const ray = (o: [number, number, number], d: [number, number, number]) => new THREE.Ray(new THREE.Vector3(...o), new THREE.Vector3(...d).normalize());
    const part = topologyOf(api.facesOf(design, 1) as api.Face[]);
    const frontFace = (f: number | undefined): boolean => f !== undefined && part.faces[f]!.every((q) => part.points[q]![1] === 0);
    const at = (r: THREE.Ray, planes: THREE.Plane[]) => faceUnder(mesh, r, (i) => maps.drawnToFace[i], () => false, planes);
    // From the front, low: the front face, cut or not.
    expect(frontFace(at(ray([1, -10, 0.5], [0, 1, 0]), cut)?.face)).toBe(true);
    // From the front, high: the front face uncut; with the cut nothing (the back wall shows its back).
    expect(frontFace(at(ray([1, -10, 1.5], [0, 1, 0]), [])?.face)).toBe(true);
    expect(at(ray([1, -10, 1.5], [0, 1, 0]), cut)).toBeNull();
    // From above: the top face uncut; with the cut, nothing.
    expect(at(ray([1, 1, 10], [0, 0, -1]), [])).not.toBeNull();
    expect(at(ray([1, 1, 10], [0, 0, -1]), cut)).toBeNull();
  });
});

describe("edit mode takes a sliced edge or face by its drawn part only (door builder Task 8, fix round 2)", () => {
  // A wall 2 ft wide and 30 ft tall at y = 0, cut 5 ft above its floor; seen from the front, 10 px a foot, z = 0 at
  // y 300 px. Edit mode has it as one quad: four edges, no diagonal.
  const faces = api.mesh([[0, 0, 0], [2, 0, 0], [2, 0, 30], [0, 0, 30]], [[0, 1, 2, 3]]) as api.Face[];
  const t = topologyOf(faces);
  const project = (p: api.Vec3): readonly [number, number] => [p[0] * 10, 300 - p[2] * 10];
  const cut = keptCut(t, [new THREE.Plane(new THREE.Vector3(0, 0, -1), 5)]);
  const ends = (e: number): string => t.edges[e]!.map((i) => t.points[i]!.join(',')).sort().join(' ');
  const shadings = [['X-Ray', true], ['solid', false]] as const;
  const inSight = () => (): boolean => true;

  it('a faces box over the drawn lower part takes the wall; one over the empty space above it takes nothing', () => {
    for (const [name, through] of shadings) {
      const s = new EditSelection(1, t, 'faces');
      const lower = boxElements(s, [-10, 255, 30, 290], project, boxShown(through, s, inSight), cut); // z 1 to 4.5
      expect(lower.length, name).toBeGreaterThan(0);
      expect(boxElements(s, [-10, 80, 30, 220], project, boxShown(through, s, inSight), cut), name).toEqual([]); // z 8 to 22
    }
  });

  it("an edges box takes an edge by its kept segment: wholly inside, or else crossing; never by its cut-away part", () => {
    for (const [name, through] of shadings) {
      const s = new EditSelection(1, t, 'edges');
      // Over the drawn part, up to just past the cut: the bottom and both uprights, each kept part inside.
      expect(boxElements(s, [-10, 240, 30, 310], project, boxShown(through, s, inSight), cut).map(ends).sort(), name).toEqual(
        ['0,0,0 0,0,30', '0,0,0 2,0,0', '2,0,0 2,0,30'],
      );
      // Over the empty space above the cut: nothing, though the uprights cross it there.
      expect(boxElements(s, [-10, 80, 30, 220], project, boxShown(through, s, inSight), cut), name).toEqual([]);
    }
  });

  it('an edge click reaches the drawn part of an edge, not past its drawn tip', () => {
    const all = (): boolean => true;
    // 2 ft above the cut on the left upright: nothing within reach of a drawn part.
    expect(nearestKept('edges', t, [0, 230], project, all, all, cut)).toBeNull();
    // On its drawn part: the upright.
    const e = nearestKept('edges', t, [0, 270], project, all, all, cut);
    expect(e === null ? null : ends(e)).toBe('0,0,0 0,0,30');
  });
});

describe("edit mode after a save's own settle (final review N1)", () => {
  // The final fix wave's smoke finding: G, Ctrl+S, Ctrl+Z lost the pick, because the save stores the measured hull volume
  // in place (a step the page hears with host.inPlace set) and the state shown took a new mark that no move ended at.
  const loft: api.SectionLoftSpec = {
    frames: [0, 4, 8].map((y) => ({ origin: [0, y, 0] as api.Vec3, u: [0, 0, 1] as api.Vec3, v: [1, 0, 0] as api.Vec3, profile: api.ellipseProfile(6, 6, 16) })),
    caps: 'none',
  };
  const bytes = api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'Loft'), api.addSectionLoft(loft)).design);

  // Edit mode makes the note it puts over a part with troubles (part-troubles.ts) as it is made.
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => void (dom = installFakeDom()));
  afterEach(() => dom.restore());

  /** Edit mode on part 1 over a real host, driven as the view pane does: each change reaches onPartChanged. */
  async function open() {
    const host = await loopHost(bytes);
    const scene = new ShipScene({ texture: () => null, clear: () => {} });
    scene.load(host.design);
    const pane = { scene, viewport: { invalidate: () => undefined }, element: new FakeEl('div') };
    const em = new EditMode({
      pane: pane as unknown as ConstructorParameters<typeof EditMode>[0]['pane'], host: () => host,
      parts: { ids: [1], active: 1 } as unknown as Selection, status: () => undefined, tell: () => undefined,
      units: () => ({}) as never, keymap: () => KEYMAP,
    });
    const inPlace: boolean[] = [];
    host.onChange((_e, by) => { inPlace.push(host.inPlace); em.onPartChanged(host.design, false, by); });
    em.toggle();
    expect(em.on).toBe(true);
    return { host, em, inPlace };
  }
  const topo = (h: { design: api.Design }): Welded => topologyOf(api.getPart(h.design, 1)!.faces);
  const placesOf = (em: EditMode, t: Welded): number[][] => em.selection!.picked.map((i) => [...t.points[i]!]).sort();

  it('the pick and the move memory stay through the save, and the move still undoes and redoes through it', async () => {
    const { host, em, inPlace } = await open();
    const t0 = topo(host);
    const ring = t0.points.flatMap((p, i) => (p[1] === 4 ? [i] : []));
    em.selection!.setMany(ring, 'replace');
    const ringAt = placesOf(em, t0);
    const m = api.translation([0, 0, 1]);
    em.moves.expect(new ElementPreview(t0, em.selection!.pointIndices(), []).moves(m), host.mark);
    await host.edit('Move', elementEdit(1, em.selection!.elements()!, m, {}, 'keep'));
    expect(inPlace.at(-1)).toBe(false);
    const movedAt = placesOf(em, topo(host));
    expect(movedAt).toEqual(ringAt.map(([x, y, z]) => [x, y, z! + 1]).sort());   // the pick followed the move
    // The save: the measured hull volume is stored in place. The step comes marked in place, with a new mark.
    const markBefore = host.mark;
    await host.saveBegin([]); await settle();
    expect(inPlace.at(-1)).toBe(true);
    expect(host.mark).not.toBe(markBefore);
    // The rename was applied: the pick is still there, on the moved points, and the part is still being edited.
    expect(em.on).toBe(true);
    expect(placesOf(em, topo(host))).toEqual(movedAt);
    // The undo of the move, through the save, takes the pick back with its points; so does the redo.
    await host.undo();
    expect(inPlace.at(-1)).toBe(false);
    expect(placesOf(em, topo(host))).toEqual(ringAt);
    await host.redo();
    expect(placesOf(em, topo(host))).toEqual(movedAt);
  });

  it('a real edit after the save is handled as an edit: a confirmed move after it carries the pick, and its undo brings it back', async () => {
    const { host, em, inPlace } = await open();
    // A first edit and a save, so the state shown has settled in place once.
    await host.edit('Grow', [api.scaleShip(2)]);
    await host.saveBegin([]); await settle();
    expect(inPlace.at(-1)).toBe(true);
    const t0 = topo(host);
    const ring = t0.points.flatMap((p, i) => (p[1] === 8 ? [i] : []));
    em.selection!.setMany(ring, 'replace');
    const ringAt = placesOf(em, t0);
    const m = api.translation([0, 0, 1]);
    em.moves.expect(new ElementPreview(t0, em.selection!.pointIndices(), []).moves(m), host.mark);
    await host.edit('Move', elementEdit(1, em.selection!.elements()!, m, {}, 'keep'));
    // The move's own step is not in place, so it was taken as the move: the pick went with its points.
    expect(inPlace.at(-1)).toBe(false);
    expect(host.inPlace).toBe(false);
    const movedAt = placesOf(em, topo(host));
    expect(movedAt).toEqual(ringAt.map(([x, y, z]) => [x, y, z! + 1]).sort());
    await host.undo();
    expect(placesOf(em, topo(host))).toEqual(ringAt);
  });
});
