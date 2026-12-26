// SPDX-License-Identifier: MIT
// The orientation choice (renderer/view/orientation.ts): the frames X, Y and Z are read in. Global is the world's axes,
// Local a linked copy's own (its placement's turn, made right-handed), Normal the pick's area-weighted normal in edit
// mode; the axis keys cycle through the header's frame and the other one.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { topologyOf } from '../src/renderer/model/edit-selection';
import {
  frameFromMatrix,
  framePart,
  firstFrame,
  framesFor,
  GLOBAL_FRAME,
  localFrame,
  normalFrame,
  orientationTip,
  pickNormal,
  viewFrames,
  type Frame,
  type OrientationCompanion,
} from '../src/renderer/view/orientation';
import { TEXT } from '../src/shared/text';
import type { Welded } from '../src/shared/packed-topology';

type V3 = [number, number, number];

/** The triple product X · (Y × Z): 1 for a right-handed unit frame. */
const det = (f: Frame): number => {
  const [x, y, z] = f;
  return x[0] * (y[1] * z[2] - y[2] * z[1]) - x[1] * (y[0] * z[2] - y[2] * z[0]) + x[2] * (y[0] * z[1] - y[1] * z[0]);
};
const close = (a: readonly number[], b: readonly number[]): void => a.forEach((v, i) => expect(v).toBeCloseTo(b[i]!, 12));

/** Part 1 is the group's first member (the identity); part 2 its copy turned 90° about z; part 3 a copy mirrored in x. */
const links: api.Companion['links'] = {
  'link-1': {
    parts: [
      { id: 1, matrix: api.identity() },
      { id: 2, matrix: api.rotation([0, 0, 1], 90) },
      { id: 3, matrix: api.scaling([-1, 1, 1]) },
      { id: 4, matrix: api.multiply(api.rotation([0, 0, 1], 90), api.scaling([-2, 3, 1])) },
    ],
  },
};
const emptyComp: OrientationCompanion = { links: {} };
const linkComp: OrientationCompanion = { links };

/** Two faces: a 3 by 1 rectangle on z = 0 facing +z, and a unit square on x = 5 facing +x (each counter-clockwise from its front). */
function twoFaces(): Welded {
  const vs: V3[] = [[0, 0, 0], [3, 0, 0], [3, 1, 0], [0, 1, 0], [5, 0, 0], [5, 1, 0], [5, 1, 1], [5, 0, 1]];
  return topologyOf(api.mesh(vs, [[0, 1, 2, 3], [4, 5, 6, 7]]) as api.Face[]);
}
/** One collapsed face, its three corners on a line (core won't make one, so the welded view is written out). */
const collapsed: Welded = { points: [[0, 0, 0], [1, 0, 0], [2, 0, 0]], edges: [[0, 1], [1, 2], [0, 2]], faces: [[0, 1, 2]], corners: [[[0, 1, 2]]] };
/** The faces of `t` whose corners all have x = `x`. */
const facesAtX = (t: Welded, x: number): number[] => t.faces.flatMap((f, i) => (f.every((p) => t.points[p]![0] === x) ? [i] : []));

describe('frames', () => {
  it('normalFrame puts Z on the normal and stays right-handed', () => {
    const f = normalFrame([1, 0, 0]);
    expect(f[2]).toEqual([1, 0, 0]);
    expect(det(f)).toBeCloseTo(1, 12);
    // Y is the world's up laid square to the normal, so X runs along +y here.
    close(f[1], [0, 0, 1]);
    close(f[0], [0, 1, 0]);
    expect(normalFrame([0, 0, 1])).toEqual(GLOBAL_FRAME);
    // Facing straight down: Y is the world's +y, still right-handed.
    const down = normalFrame([0, 0, -2]);
    close(down[2], [0, 0, -1]);
    close(down[1], [0, 1, 0]);
    expect(det(down)).toBeCloseTo(1, 12);
    // A slant.
    const slant = normalFrame([1, 1, 1]);
    expect(det(slant)).toBeCloseTo(1, 12);
    for (const [a, b] of [[0, 1], [1, 2], [0, 2]] as const) expect(slant[a].reduce((s, v, k) => s + v * slant[b][k]!, 0)).toBeCloseTo(0, 12);
  });

  it('localFrame reads a linked copy turned 90° about z, and a mirrored one stays right-handed; other parts have none', () => {
    const f = localFrame(linkComp, 2)!;
    close(f[0], [0, 1, 0]);
    close(f[1], [-1, 0, 0]);
    close(f[2], [0, 0, 1]);
    const m = localFrame(linkComp, 3);
    // A plain mirror has no turn: its X runs along -x, and Z = X × Y keeps it right-handed.
    expect(det(m!)).toBeCloseTo(1, 12);
    close(m![0], [-1, 0, 0]);
    // Turned, mirrored and stretched: the turn alone, right-handed.
    const t = localFrame(linkComp, 4)!;
    expect(det(t)).toBeCloseTo(1, 12);
    close(t[0], [0, -1, 0]);
    close(t[1], [-1, 0, 0]);
    // The group's first member (the identity) and a part in no group have none.
    expect(localFrame(linkComp, 1)).toBeNull();
    expect(localFrame(linkComp, 7)).toBeNull();
    expect(localFrame(linkComp, null)).toBeNull();
  });

  it('frameFromMatrix strips non-uniform scale and returns null for identity', () => {
    expect(frameFromMatrix(api.identity())).toBeNull();
    const scaled = api.multiply(api.rotation([0, 1, 0], 90), api.scaling([3, 0.5, 2]));
    const f = frameFromMatrix(scaled)!;
    expect(det(f)).toBeCloseTo(1, 12);
    close(f[0], [0, 0, -1]);
    close(f[1], [0, 1, 0]);
    close(f[2], [1, 0, 0]);
  });

  it('localFrame resolves priority: drawingOf -> links -> props -> frames -> null', () => {
    const r30 = api.rotation([0, 0, 1], 30);
    const r60 = api.rotation([0, 0, 1], 60);
    const r90 = api.rotation([0, 0, 1], 90);
    const r45 = api.rotation([0, 1, 0], 45);
    const form = (frame: api.Mat4): api.Drawing => ({
      kind: 'form',
      axis: 'z',
      frame,
      corners: ['a', 'b'],
      half: true,
      sections: [],
      smooth: false,
      ends: 'both',
      steps: [],
    });
    const comp: OrientationCompanion = {
      drawings: { parts: { 10: form(api.multiply(r30, api.scaling([2, 0.5, 1]))) }, standsOn: {} },
      links: {
        'link-1': {
          parts: [
            { id: 10, matrix: api.identity() },
            { id: 11, matrix: r90 },
          ],
        },
        'link-2': {
          parts: [
            { id: 12, matrix: r60 },
          ],
        },
      },
      props: {
        libraries: {},
        placed: {
          'placed-1': {
            library: 'lib-1',
            prop: 'prop-1',
            frame: r45,
            roomGroup: null,
            backGroup: null,
            parts: [{ id: 13, from: 'm1', matrix: r45 }],
            removed: [],
            slots: {},
          },
        },
      },
      frames: {
        10: r45,
        12: r45,
        13: r90,
        14: r45,
      },
    };
    // 1. Direct drawing wins over frames, with non-uniform scale stripped.
    const f10 = localFrame(comp, 10)!;
    expect(det(f10)).toBeCloseTo(1, 12);
    close(f10[0], [Math.cos(Math.PI / 6), Math.sin(Math.PI / 6), 0]);
    // 2. Linked copy composes link * drawing.frame (90 + 30 = 120 deg about Z).
    const f11 = localFrame(comp, 11)!;
    expect(det(f11)).toBeCloseTo(1, 12);
    close(f11[0], [Math.cos((2 * Math.PI) / 3), Math.sin((2 * Math.PI) / 3), 0]);
    // 3. Link without drawing wins over frames (60 deg about Z).
    close(localFrame(comp, 12)![0], [0.5, Math.sqrt(3) / 2, 0]);
    // 4. Placed prop wins over frames.
    const f13 = localFrame(comp, 13)!;
    close(f13[0], [Math.SQRT1_2, 0, -Math.SQRT1_2]);
    // 5. Plain rotated part falls back to Companion.frames.
    const f14 = localFrame(comp, 14)!;
    close(f14[0], [Math.SQRT1_2, 0, -Math.SQRT1_2]);
    // 6. Unknown part falls back to null (Global).
    expect(localFrame(comp, 99)).toBeNull();
  });

  it('pickNormal weighs faces by area and gives null for no area', () => {
    const t = twoFaces();
    const n = pickNormal(t, 'faces', [...t.faces.keys()])!;
    close(n, [1 / Math.sqrt(10), 0, 3 / Math.sqrt(10)]);
    // Points mode: the faces round the picked points. A corner of the square alone gives its face's normal.
    const corner = t.points.findIndex((p) => p[0] === 5 && p[1] === 1 && p[2] === 1);
    close(pickNormal(t, 'points', [corner])!, [1, 0, 0]);
    // Edges mode: the faces on the picked edges.
    const edge = t.edges.findIndex(([a, b]) => t.points[a]![0] === 3 && t.points[b]![0] === 3);
    close(pickNormal(t, 'edges', [edge])!, [0, 0, 1]);
    expect(pickNormal(t, 'faces', [])).toBeNull();
    // A collapsed face (all three corners on one line) has no area.
    expect(pickNormal(collapsed, 'faces', [0])).toBeNull();
  });
});

describe('framesFor', () => {
  it('framesFor: Global then Normal in edit mode, Global then Local otherwise, and the second press never dropped', () => {
    expect(framesFor('global', { mode: 'edit', companion: emptyComp, part: 1, normal: [1, 0, 0] }).second?.kind).toBe('normal');
    expect(framesFor('global', { mode: 'object', companion: linkComp, part: 2, normal: null }).second?.kind).toBe('local');
    // A part with no turn of its own: the second is still Local, its axes the world's (Blender's cycle).
    expect(framesFor('global', { mode: 'object', companion: emptyComp, part: 1, normal: null }).second).toEqual({ kind: 'local', frame: GLOBAL_FRAME });
    // A face facing straight up: the second is Normal, along the world's axes.
    expect(framesFor('global', { mode: 'edit', companion: emptyComp, part: 1, normal: [0, 0, 1] }).second).toEqual({ kind: 'normal', frame: GLOBAL_FRAME });
    // Edit mode with no normal to give: Local, as the plan has it when there is no face pick.
    expect(framesFor('global', { mode: 'edit', companion: emptyComp, part: 1, normal: null }).second).toEqual({ kind: 'local', frame: GLOBAL_FRAME });
    // Normal with no normal: still Normal, along the world's axes, with the note; the second is Global.
    expect(framesFor('normal', { mode: 'edit', companion: emptyComp, part: 1, normal: null })).toEqual({
      first: { kind: 'normal', frame: GLOBAL_FRAME },
      second: { kind: 'global', frame: GLOBAL_FRAME },
      note: TEXT.orientation.asGlobal(TEXT.orientation.normal),
    });
    // A zero-area pick: pickNormal gives null, and framesFor with it says the same.
    expect(framesFor('normal', { mode: 'edit', companion: emptyComp, part: 1, normal: pickNormal(collapsed, 'faces', [0]) }).note).toBe(TEXT.orientation.asGlobal(TEXT.orientation.normal));
    // Normal with a normal: first Normal, second Global, no note.
    const n = framesFor('normal', { mode: 'edit', companion: emptyComp, part: 1, normal: [1, 0, 0] });
    expect([n.first.kind, n.second?.kind, n.note]).toEqual(['normal', 'global', undefined]);
    // Object mode: Normal is Local; the group's first member (identity) is Local along the world's axes, with the note.
    expect(framesFor('normal', { mode: 'object', companion: linkComp, part: 2, normal: null }).first.kind).toBe('local');
    const first = framesFor('local', { mode: 'object', companion: linkComp, part: 1, normal: null });
    expect(first).toEqual({ first: { kind: 'local', frame: GLOBAL_FRAME }, second: { kind: 'global', frame: GLOBAL_FRAME }, note: TEXT.orientation.asGlobal(TEXT.orientation.local) });
    expect(framesFor('normal', { mode: 'object', companion: linkComp, part: 1, normal: null })).toMatchObject({ first: { kind: 'local' }, note: TEXT.orientation.asGlobal(TEXT.orientation.normal) });
    // Local in edit mode is the edited part's.
    const l = framesFor('local', { mode: 'edit', companion: linkComp, part: 2, normal: [1, 0, 0] });
    expect([l.first.kind, l.second?.kind]).toEqual(['local', 'global']);
    close(l.first.frame[0], [0, 1, 0]);
  });

  it('firstFrame gives the handles their frame, and reads no pick normal unless the header says Normal', () => {
    const t = twoFaces();
    const square = facesAtX(t, 5);
    // A topology whose corners can't be read: only pickNormal reads them.
    const sealed = new Proxy(t, { get: (o, k) => (k === 'corners' ? (() => { throw new Error('read the corners'); })() : Reflect.get(o, k)) });
    const edit = { part: 1, topology: sealed, mode: 'faces' as const, picked: square };
    expect(firstFrame('global', { editing: true, edit, companion: emptyComp, selection: { ids: [1], active: 1 } })).toBe(GLOBAL_FRAME);
    expect(firstFrame('local', { editing: true, edit, companion: linkComp, selection: { ids: [1], active: 1 } })).toBe(GLOBAL_FRAME);
    const n = firstFrame('normal', { editing: true, edit: { ...edit, topology: t }, companion: emptyComp, selection: { ids: [1], active: 1 } });
    close(n[2], [1, 0, 0]);
    // Object mode: Local's frame for the active part.
    close(firstFrame('local', { editing: false, edit: null, companion: linkComp, selection: { ids: [2], active: 2 } })[0], [0, 1, 0]);
  });

  it('with several parts selected, Local takes the active part, or the first selected when none is, and the tooltip says so', () => {
    // Parts 1 (the identity) and 2 (turned) selected.
    expect(framePart({ ids: [1, 2], active: 2 })).toBe(2);
    expect(framePart({ ids: [1, 2], active: null })).toBe(1);
    expect(framePart({ ids: [], active: null })).toBeNull();
    const two = viewFrames('local', { editing: false, edit: null, companion: linkComp, selection: { ids: [1, 2], active: 2 } });
    expect(two.first.kind).toBe('local');
    close(two.first.frame[0], [0, 1, 0]);
    // The first selected (part 1, the identity) when none is active: Local along the world's axes, with the note.
    expect(viewFrames('local', { editing: false, edit: null, companion: linkComp, selection: { ids: [1, 2], active: null } }).note).toBe(TEXT.orientation.asGlobal(TEXT.orientation.local));
    const tip = orientationTip('Tip.', two, true);
    expect(tip).toBe(TEXT.orientation.tipWith('Tip.', TEXT.orientation.activeOnly));
    // On Global too: the second press goes to the active part's Local.
    const globalTwo = viewFrames('global', { editing: false, edit: null, companion: linkComp, selection: { ids: [1, 2], active: 2 } });
    expect(orientationTip('Tip.', globalTwo, true)).toBe(TEXT.orientation.tipWith('Tip.', TEXT.orientation.activeOnly));
    expect(orientationTip('Tip.', two, false)).toBe('Tip.');
    const one = viewFrames('local', { editing: false, edit: null, companion: linkComp, selection: { ids: [1], active: 1 } });
    expect(orientationTip('Tip.', one, false)).toBe(TEXT.orientation.tipWith('Tip.', TEXT.orientation.asGlobal(TEXT.orientation.local)));
  });

  it('viewFrames in edit mode reads the pick: Normal along the picked faces', () => {
    const t = twoFaces();
    const square = facesAtX(t, 5);
    const f = viewFrames('normal', { editing: true, edit: { part: 1, topology: t, mode: 'faces', picked: square }, companion: emptyComp, selection: { ids: [1], active: 1 } });
    expect(f.first.kind).toBe('normal');
    close(f.first.frame[2], [1, 0, 0]);
    // Edit mode with no part picked: Normal works as Global.
    expect(viewFrames('normal', { editing: true, edit: null, companion: emptyComp, selection: { ids: [], active: null } }).note).toBe(TEXT.orientation.asGlobal(TEXT.orientation.normal));
  });
});
