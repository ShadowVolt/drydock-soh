// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { FEET_PER_METER } from '../src/renderer/core-root';
import { loopHost } from './helpers/loop-host';
import {
  commitTransform,
  lockLines,
  movableIds,
  TransformSession,
  type TransformMode,
  type TransformStart,
} from '../src/renderer/view/transform';
import { handleLock } from '../src/renderer/view/handles';
import { framesFor, GLOBAL_FRAME, type Frame } from '../src/renderer/view/orientation';
import { typedOf } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';
import { sampleBytes } from './helpers/sample';
import { commitOrReport } from '../src/renderer/workspaces';
import { elementEdit } from '../src/renderer/model/element-transform';

expect.extend({
  toBeCloseToVec(received: readonly number[], expected: readonly number[], digits = 6) {
    const pass = received.length === expected.length && received.every((v, i) => Math.abs(v - expected[i]!) < 10 ** -digits / 2);
    return { pass, message: () => `expected [${received.join(', ')}] ${pass ? 'not ' : ''}to be close to [${expected.join(', ')}]` };
  },
});
declare module 'vitest' {
  interface Assertion<R, T> {
    toBeCloseToVec(expected: readonly number[], digits?: number): R;
  }
}

/**
 * A session start looking at the design from the front: right is +X, up is +Z, toward the viewer is -Y. One pixel is
 * 0.1 ft at the pivot; the pivot is drawn at (100, 100) and the pointer starts 50 px to its right.
 */
function start(mode: TransformMode, over: Partial<TransformStart> = {}): TransformStart {
  return {
    mode,
    ids: [1],
    pivot: [0, 0, 0],
    viewRight: [1, 0, 0],
    viewUp: [0, 0, 1],
    viewToward: [0, -1, 0],
    ftPerPx: 0.1,
    pivotPx: [100, 100],
    startPx: [150, 100],
    units: 'm',
    snapFt: 0.5 * FEET_PER_METER,
    ...over,
  };
}

const typeIn = (s: TransformSession, text: string): void => {
  for (const c of text) s.modal({ typed: c });
};

describe('TransformSession', () => {
  it('G, X, 2, Enter moves two metres along X', () => {
    const s = new TransformSession(start('move', { units: 'm' }));
    s.modal('axisX');
    s.modal({ typed: '2' });
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([2 * FEET_PER_METER, 0, 0]);
    expect(s.status()).toBe(TEXT.transform.alongAxis(TEXT.transform.move, TEXT.ship.axisName(0), '2 m'));
    expect(s.label()).toBe(TEXT.transform.move);
  });

  it('Ctrl snaps a move by the session\'s snapFt', () => {
    const s = new TransformSession(start('move', { snapFt: 0.25, lock: { kind: 'axis', axis: 0 } }));
    s.pointer([161, 100], { ctrl: true, shift: false }); // 11 px right: 1.1 ft along x
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([1, 0, 0]);
    s.pointer([162, 100], { ctrl: true, shift: false }); // 1.2 ft: nearer 1.25
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([1.25, 0, 0]);
    s.pointer([162, 100], { ctrl: false, shift: false });
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([1.2, 0, 0]);
  });

  it('a free move stays in the view plane', () => {
    const s = new TransformSession(start('move'));
    s.pointer([160, 90], { ctrl: false, shift: false }); // 10 px right, 10 px up
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([1, 0, 1]);
    expect(s.status()).toBe(TEXT.transform.free(TEXT.transform.move, `${(1 / FEET_PER_METER).toFixed(2)} m, 0.00 m, ${(1 / FEET_PER_METER).toFixed(2)} m`));
    // A view looking down from an angle: the move is along its right and up, never along the view direction.
    const r: api.Vec3 = [1, 0, 0];
    const u: api.Vec3 = [0, Math.SQRT1_2, Math.SQRT1_2];
    const t: api.Vec3 = [0, -Math.SQRT1_2, Math.SQRT1_2];
    const tilted = new TransformSession(start('move', { viewRight: r, viewUp: u, viewToward: t }));
    tilted.pointer([170, 80], { ctrl: false, shift: false });
    const d = api.applyPoint(tilted.matrix(), [0, 0, 0]);
    expect(d[0] * t[0] + d[1] * t[1] + d[2] * t[2]).toBeCloseTo(0, 9);
  });

  it('an axis lock keeps to the world axis, and with Global alone (no second orientation) the same key again frees it', () => {
    const s = new TransformSession(start('move'));
    s.modal('axisX');
    expect(s.lock).toEqual({ kind: 'axis', axis: 0 });
    s.pointer([160, 90], { ctrl: false, shift: false });
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([1, 0, 0]);
    expect(s.status()).toBe(TEXT.transform.alongAxis(TEXT.transform.move, TEXT.ship.axisName(0), `${(1 / FEET_PER_METER).toFixed(2)} m`));
    s.modal('axisX');
    expect(s.lock).toEqual({ kind: 'free' });
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([1, 0, 1]);
    s.modal('axisZ');
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([0, 0, 1]);
  });

  it("an axis that faces the viewer moves by the pointer's vertical travel, up being its positive way", () => {
    // The front view looks along Y: G Y and a drag 20 px up moves 2 ft along +Y; down moves back.
    const s = new TransformSession(start('move'));
    s.modal('axisY');
    s.pointer([150, 80], { ctrl: false, shift: false });
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([0, 2, 0]);
    s.pointer([170, 110], { ctrl: false, shift: false }); // sideways travel doesn't count
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([0, -1, 0]);
    // Still so within the threshold: Y tipped 5° off the line of sight is drawn 0.087 ft per foot, under 0.1.
    const a = (5 * Math.PI) / 180;
    const tipped = new TransformSession(
      start('move', { viewUp: [0, Math.sin(a), Math.cos(a)], viewToward: [0, -Math.cos(a), Math.sin(a)] }),
    );
    tipped.modal('axisY');
    tipped.pointer([150, 80], { ctrl: false, shift: false });
    expect(api.applyPoint(tipped.matrix(), [0, 0, 0])).toBeCloseToVec([0, 2, 0]);
  });

  it('an axis lock keeps the part under the pointer along the axis as drawn, in a tilted view', () => {
    // A three-quarter view from (+X, -Y, +Z): X is drawn down to the right, foreshortened to 0.816 ft per foot.
    const r: api.Vec3 = [Math.SQRT1_2, Math.SQRT1_2, 0];
    const u: api.Vec3 = [-1 / Math.sqrt(6), 1 / Math.sqrt(6), 2 / Math.sqrt(6)];
    const t: api.Vec3 = [1 / Math.sqrt(3), -1 / Math.sqrt(3), 1 / Math.sqrt(3)];
    const dot = (a: api.Vec3, b: api.Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    for (const axis of [0, 1, 2] as const) {
      const s = new TransformSession(start('move', { viewRight: r, viewUp: u, viewToward: t }));
      s.modal((['axisX', 'axisY', 'axisZ'] as const)[axis]!);
      const w = [0, 1, 2].map((i) => (i === axis ? 1 : 0)) as unknown as api.Vec3;
      // 40 px along the axis's drawn direction (screen y runs down).
      const sx = dot(w, r);
      const sy = dot(w, u);
      const k = 40 / Math.hypot(sx, sy);
      s.pointer([150 + k * sx, 100 - k * sy], { ctrl: false, shift: false });
      const moved = api.applyPoint(s.matrix(), [0, 0, 0]);
      // The part's travel as drawn equals the pointer's: 4 ft across the screen, along the same line.
      expect([dot(moved, r), dot(moved, u)]).toBeCloseToVec([0.1 * k * sx, 0.1 * k * sy]);
      expect(moved.filter((_, i) => i !== axis)).toEqual([0, 0]);
      // Travel square to the drawn axis moves nothing.
      s.pointer([150 - k * sy, 100 - k * sx], { ctrl: false, shift: false });
      expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([0, 0, 0]);
    }
  });

  it("a plane lock moves where the pointer's line of sight meets the plane", () => {
    // From the top (right +X, up +Y, toward +Z) Shift+Z is the view plane: as before, the pointer's travel.
    const top = { viewRight: [1, 0, 0] as api.Vec3, viewUp: [0, 1, 0] as api.Vec3, viewToward: [0, 0, 1] as api.Vec3 };
    const s = new TransformSession(start('move', top));
    s.modal('planeZ');
    s.pointer([160, 80], { ctrl: false, shift: false });
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([1, 2, 0]);
    // A view looking down at 45°: the floor plane is foreshortened, and the part stays under the pointer.
    const u: api.Vec3 = [0, Math.SQRT1_2, Math.SQRT1_2];
    const t: api.Vec3 = [0, -Math.SQRT1_2, Math.SQRT1_2];
    const tilted = new TransformSession(start('move', { viewRight: [1, 0, 0], viewUp: u, viewToward: t }));
    tilted.modal('planeZ');
    tilted.pointer([160, 90], { ctrl: false, shift: false }); // 1 ft right and 1 ft up on screen
    const d = api.applyPoint(tilted.matrix(), [0, 0, 0]);
    expect(d).toBeCloseToVec([1, Math.SQRT2, 0]);
    expect([d[0], d[1] * u[1] + d[2] * u[2]]).toBeCloseToVec([1, 1]);
  });

  it('Shift+Z keeps off Z', () => {
    const s = new TransformSession(start('move'));
    s.modal('planeZ');
    expect(s.lock).toEqual({ kind: 'plane', normal: 2 });
    s.pointer([160, 90], { ctrl: false, shift: false });
    // Seen edge-on from the front: right moves along X; the vertical travel across the plane's line is dropped.
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([1, 0, 0]);
    const m = (1 / FEET_PER_METER).toFixed(2);
    expect(s.status()).toBe(TEXT.transform.offAxis(TEXT.transform.move, TEXT.ship.axisName(2), `${m} m, 0.00 m`));
    // Typed with a plane lock: along the plane's first axis.
    typeIn(s, '3');
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([3 * FEET_PER_METER, 0, 0]);
    // With Global alone (no frames given), Shift+Z again frees it; Shift+Y then switches to another plane.
    s.modal('planeZ');
    expect(s.lock).toEqual({ kind: 'free' });
    s.modal('planeY');
    expect(s.lock).toEqual({ kind: 'plane', normal: 1 });
    // A scale off Z leaves Z alone.
    const sc = new TransformSession(start('scale'));
    sc.modal('planeZ');
    typeIn(sc, '2');
    expect(api.applyPoint(sc.matrix(), [1, 1, 1])).toBeCloseToVec([2, 2, 1]);
    expect(sc.status()).toBe(TEXT.transform.offAxis(TEXT.transform.scale, TEXT.ship.axisName(2), '2'));
  });

  it('an edge-on plane lock moves nothing in depth when the pointer wobbles vertically', () => {
    // Orthographic front view, Shift+Z: the plane is edge-on, so vertical travel (across its line) is ignored.
    const s = new TransformSession(start('move'));
    s.modal('planeZ');
    for (const y of [60, 100, 140, 97, 123]) {
      s.pointer([150, y], { ctrl: false, shift: false });
      expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([0, 0, 0]);
    }
  });

  it('a plane lock leaves the locked axis exactly at zero in tilted views', () => {
    let n = 0;
    for (let deg = 6; deg < 90; deg += 3.7) {
      const a = (deg * Math.PI) / 180;
      const up: api.Vec3 = [0, Math.cos(a), Math.sin(a)];
      const toward: api.Vec3 = [0, -Math.sin(a), Math.cos(a)];
      for (const dy of [22.5, -37.3, 11.1, 0.7]) {
        const s = new TransformSession(start('move', { viewUp: up, viewToward: toward }));
        s.modal('planeZ');
        s.pointer([163, 100 - dy * 10], { ctrl: false, shift: false });
        const z = api.applyPoint(s.matrix(), [0, 0, 0])[2]!;
        expect(Object.is(z, 0) || Object.is(z, -0)).toBe(true);
        n++;
      }
    }
    expect(n).toBeGreaterThan(90);
  });

  it('R, Z, 90 turns about the pivot', () => {
    const s = new TransformSession(start('rotate', { pivot: [1, 0, 0] }));
    s.modal('axisZ');
    typeIn(s, '90');
    expect(api.applyPoint(s.matrix(), [2, 0, 0])).toBeCloseToVec([1, 1, 0]);
    expect(s.status()).toBe(TEXT.transform.aboutAxis(TEXT.transform.rotate, TEXT.ship.axisName(2), '90°'));
    expect(s.label()).toBe(TEXT.transform.rotate);
  });

  it('a typed rotation with no lock turns about the view axis, as Blender does', () => {
    // Blender's view axis points into the screen, so a positive angle turns clockwise as the viewer sees it.
    const s = new TransformSession(start('rotate'));
    typeIn(s, '90');
    // Looking along +Y with +X right and +Z up: clockwise takes +Z (up) to +X (right).
    expect(api.applyPoint(s.matrix(), [0, 0, 1])).toBeCloseToVec([1, 0, 0]);
    expect(s.status()).toBe(TEXT.transform.free(TEXT.transform.rotate, '90°'));
  });

  it('rotating by mouse sweeps about the pivot on screen and the part follows the pointer', () => {
    const s = new TransformSession(start('rotate'));
    s.pointer([100, 50], { ctrl: false, shift: false }); // from right of the pivot to above it: a quarter turn anticlockwise on screen
    // On screen +X (right) goes to +Z (up): the part turns with the pointer.
    expect(api.applyPoint(s.matrix(), [1, 0, 0])).toBeCloseToVec([0, 0, 1]);
    expect(s.status()).toBe(TEXT.transform.free(TEXT.transform.rotate, '-90°'));
    // Locked to Y, which points away from the viewer: the part still follows the pointer.
    s.modal('axisY');
    expect(api.applyPoint(s.matrix(), [1, 0, 0])).toBeCloseToVec([0, 0, 1]);
    // Past half a turn the angle keeps counting instead of jumping to the other side. (Y again frees it: Global alone.)
    s.modal('axisY');
    s.pointer([50, 100], { ctrl: false, shift: false });
    s.pointer([100, 150], { ctrl: false, shift: false });
    expect(s.status()).toBe(TEXT.transform.free(TEXT.transform.rotate, '-270°'));
  });

  it('scaling by mouse is the ratio of distances from the pivot', () => {
    const s = new TransformSession(start('scale', { pivot: [1, 1, 1] }));
    s.pointer([175, 100], { ctrl: false, shift: false }); // 75 px from the pivot, started at 50
    expect(api.applyPoint(s.matrix(), [2, 1, 1])).toBeCloseToVec([2.5, 1, 1]);
    expect(api.applyPoint(s.matrix(), [1, 1, 1])).toBeCloseToVec([1, 1, 1]);
    expect(s.status()).toBe(TEXT.transform.free(TEXT.transform.scale, '1.50'));
    expect(s.label()).toBe(TEXT.transform.scale);
    s.modal('axisY');
    expect(api.applyPoint(s.matrix(), [2, 2, 2])).toBeCloseToVec([2, 2.5, 2]);
    expect(s.status()).toBe(TEXT.transform.alongAxis(TEXT.transform.scale, TEXT.ship.axisName(1), '1.50'));
  });

  it('Ctrl snaps move, rotate and scale', () => {
    const m = new TransformSession(start('move'));
    m.pointer([163, 100], { ctrl: false, shift: false }); // 1.3 ft right
    expect(api.applyPoint(m.matrix(), [0, 0, 0])).toBeCloseToVec([1.3, 0, 0]);
    m.pointer([163, 100], { ctrl: true, shift: false }); // 1.3 ft is 0.396 m: the nearest half metre is 0.5 m
    expect(api.applyPoint(m.matrix(), [0, 0, 0])).toBeCloseToVec([0.5 * FEET_PER_METER, 0, 0]);
    const f = new TransformSession(start('move', { units: 'ft', snapFt: 1 }));
    f.pointer([163, 93], { ctrl: true, shift: false }); // 1.3 ft right, 0.7 ft up: each axis to the nearest foot
    expect(api.applyPoint(f.matrix(), [0, 0, 0])).toBeCloseToVec([1, 0, 1]);
    expect(f.status()).toBe(TEXT.transform.free(TEXT.transform.move, '1.00 ft, 0.00 ft, 1.00 ft'));

    const r = new TransformSession(start('rotate'));
    // 20 degrees anticlockwise on screen snaps to 15.
    const a = (20 * Math.PI) / 180;
    r.pointer([100 + 50 * Math.cos(a), 100 - 50 * Math.sin(a)], { ctrl: true, shift: false });
    expect(r.status()).toBe(TEXT.transform.free(TEXT.transform.rotate, '-15°'));

    const sc = new TransformSession(start('scale'));
    sc.pointer([172, 100], { ctrl: true, shift: false }); // 1.44 snaps to 1.4
    expect(sc.status()).toBe(TEXT.transform.free(TEXT.transform.scale, '1.40'));
    expect(api.applyPoint(sc.matrix(), [1, 0, 0])).toBeCloseToVec([1.4, 0, 0]);
    // Typed values aren't snapped.
    sc.modal({ typed: '1' });
    sc.modal({ typed: '.' });
    sc.modal({ typed: '2' });
    sc.modal({ typed: '3' });
    expect(api.applyPoint(sc.matrix(), [1, 0, 0])).toBeCloseToVec([1.23, 0, 0]);
  });

  it('typing replaces the mouse and Backspace edits the number', () => {
    const s = new TransformSession(start('move'));
    s.modal('axisY');
    s.pointer([200, 100], { ctrl: false, shift: false });
    typeIn(s, '12.5');
    expect(s.typed).toBe('12.5');
    s.pointer([300, 40], { ctrl: true, shift: false }); // the mouse no longer counts while there is a typed value
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([0, 12.5 * FEET_PER_METER, 0]);
    s.modal({ typed: 'Backspace' });
    expect(s.typed).toBe('12.');
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([0, 12 * FEET_PER_METER, 0]);
    // A second point is ignored; Minus turns the sign over, as in Blender.
    s.modal({ typed: '.' });
    expect(s.typed).toBe('12.');
    s.modal({ typed: '-' });
    expect(s.typed).toBe('-12.');
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([0, -12 * FEET_PER_METER, 0]);
    s.modal({ typed: '-' });
    expect(s.typed).toBe('12.');
    for (let i = 0; i < 3; i++) s.modal({ typed: 'Backspace' });
    expect(s.typed).toBe('');
    // Back to the mouse, where it is now: 15 ft right and 6 ft up in the view. Y faces the viewer, so it takes the
    // pointer's vertical travel, as Blender does.
    s.pointer([300, 40], { ctrl: false, shift: false });
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([0, 6, 0]);
    s.modal('axisY');
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([15, 0, 6]);
    // Backspace with nothing typed is still the session's key, and does nothing.
    s.modal({ typed: 'Backspace' });
    expect(s.typed).toBe('');
  });

  it('Numpad digits and the point type a value while a session runs, and a key the typed row lacks types nothing', () => {
    const s = new TransformSession(start('move'));
    for (const code of ['Numpad1', 'NumpadDecimal', 'Numpad5', 'NumpadSubtract']) s.modal({ typed: typedOf(code)! });
    expect(s.typed).toBe('-1.5');
    // A key the typed row doesn't hold types nothing (the route leaves it to the view).
    expect(['Home', 'Enter', 'Escape', 'KeyQ'].map(typedOf)).toEqual([null, null, null, null]);
    expect(s.typed).toBe('-1.5');
    // No axis locked: a typed move goes along X, as in Blender.
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([-1.5 * FEET_PER_METER, 0, 0]);
    expect(s.status()).toBe(TEXT.transform.alongAxis(TEXT.transform.move, TEXT.ship.axisName(0), '-1.5 m'));
  });

  it('a lone minus or point is no move yet, and a typed scale with no lock is even on all three axes', () => {
    const s = new TransformSession(start('move'));
    s.modal({ typed: '-' });
    expect(s.typed).toBe('-');
    expect(s.isIdentity()).toBe(true);
    const sc = new TransformSession(start('scale'));
    typeIn(sc, '2');
    expect(api.applyPoint(sc.matrix(), [1, 1, 1])).toBeCloseToVec([2, 2, 2]);
    expect(sc.status()).toBe(TEXT.transform.free(TEXT.transform.scale, '2'));
    sc.modal({ typed: 'Backspace' });
    sc.modal({ typed: '.' });
    expect(sc.isIdentity()).toBe(true);
    // A scale of 0 is kept for core to judge.
    sc.modal({ typed: 'Backspace' });
    sc.modal({ typed: '0' });
    expect(sc.isIdentity()).toBe(false);
    expect(api.applyPoint(sc.matrix(), [1, 1, 1])).toBeCloseToVec([0, 0, 0]);
  });

  it('feet shown means typed numbers are feet', () => {
    const s = new TransformSession(start('move', { units: 'ft' }));
    s.modal('axisZ');
    typeIn(s, '2');
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([0, 0, 2]);
    expect(s.status()).toBe(TEXT.transform.alongAxis(TEXT.transform.move, TEXT.ship.axisName(2), '2 ft'));
    s.modal({ typed: 'Backspace' });
    s.pointer([150, 80], { ctrl: false, shift: false });
    expect(s.status()).toBe(TEXT.transform.alongAxis(TEXT.transform.move, TEXT.ship.axisName(2), '2.00 ft'));
  });
});

describe('commitTransform and movableIds', () => {
  it('confirming is one undo step; cancelling and a zero move are none', async () => {
    const host = await loopHost(sampleBytes());
    const before = (await host.save()).bytes;
    const moved = new TransformSession(start('move'));
    moved.modal('axisX');
    typeIn(moved, '2');
    const ev = await commitTransform(host, moved);
    expect(ev).not.toBeNull();
    expect(host.undoLabel).toBe(TEXT.transform.move);
    expect((await host.save()).bytes).not.toEqual(before);
    await host.undo();
    expect(host.undoLabel).toBeNull();
    expect((await host.save()).bytes).toEqual(before);
    const untouched = new TransformSession(start('move'));
    expect(untouched.isIdentity()).toBe(true);
    expect(await commitTransform(host, untouched)).toBeNull();
    expect(host.undoLabel).toBeNull();
    // A pointer that goes out and comes back is no move either.
    untouched.pointer([200, 30], { ctrl: false, shift: false });
    untouched.pointer([150, 100], { ctrl: false, shift: false });
    expect(await commitTransform(host, untouched)).toBeNull();
    expect(host.undoLabel).toBeNull();
  });

  it('matrixAbout turns about the pivot given; a move ignores it', () => {
    const r = new TransformSession(start('rotate'));
    r.modal('axisZ');
    typeIn(r, '90');
    expect(api.applyPoint(r.matrixAbout([1, 0, 0]), [2, 0, 0])).toBeCloseToVec([1, 1, 0]);
    expect(r.matrixAbout([0, 0, 0])).toEqual(r.matrix());
    const m = new TransformSession(start('move'));
    m.modal('axisX');
    typeIn(m, '2');
    expect(m.matrixAbout([5, 6, 7])).toEqual(m.matrix());
  });

  it('commitTransform with each makes one edit of one transformParts per part', async () => {
    const calls: { label: string; edits: readonly api.Edit[] }[] = [];
    const host = { edit: async (label: string, edits: readonly api.Edit[]) => (calls.push({ label, edits }), null) };
    const s = new TransformSession(start('scale', { ids: [1, 2] }));
    typeIn(s, '2');
    const each = new Map<number, api.Vec3>([[1, [1, 1, 1]], [2, [11, 1, 1]]]);
    await commitTransform(host as never, s, each);
    expect(calls).toHaveLength(1);
    expect(calls[0]!.label).toBe(TEXT.transform.scale);
    expect(calls[0]!.edits).toEqual([api.withLinked([], [api.transformParts([1], s.matrixAbout([1, 1, 1])), api.transformParts([2], s.matrixAbout([11, 1, 1]))])]);
    // The session's own per-part pivots, given at its start, are what commitOrReport uses.
    const own = new TransformSession(start('scale', { ids: [1, 2], each }));
    typeIn(own, '2');
    await commitOrReport(host as never, own, () => undefined);
    expect(calls[1]!.edits).toEqual(calls[0]!.edits);
    expect(own.matrixOf(2)).toEqual(s.matrixAbout([11, 1, 1]));
  });

  it("a session's note follows its status line", () => {
    const s = new TransformSession(start('scale', { note: TEXT.pivot.noActive }));
    expect(s.status()).toBe(TEXT.transform.withNote(TEXT.transform.free(TEXT.transform.scale, '1.00'), TEXT.pivot.noActive));
  });

  it('a rotation by mouse that sweeps round and comes back to its start pixel is no edit', async () => {
    const host = await loopHost(sampleBytes());
    const s = new TransformSession(start('rotate'));
    // 200 points round the pivot at uneven steps out past half a turn, then back along the same path.
    const path: [number, number][] = [];
    for (let i = 1; i <= 100; i++) {
      const a = ((i * 3.1 + Math.sin(i) * 1.7) * Math.PI) / 180;
      path.push([100 + 50 * Math.cos(a), 100 - 50 * Math.sin(a)]);
    }
    for (const p of path) s.pointer(p, { ctrl: false, shift: false });
    expect(s.status()).not.toBe('Rotate: 0°');
    for (const p of [...path].reverse()) s.pointer(p, { ctrl: false, shift: false });
    s.pointer([150, 100], { ctrl: false, shift: false });
    expect(s.status()).toBe(TEXT.transform.free(TEXT.transform.rotate, '0°'));
    expect(s.isIdentity()).toBe(true);
    expect(await commitTransform(host, s)).toBeNull();
    expect(host.undoLabel).toBeNull();
  });

  // A safety net: today's running sum reads 360° here too; it guards the whole-turn count that replaced it.
  it('a rotation by mouse once all the way round reads 360°', () => {
    const s = new TransformSession(start('rotate'));
    // Clockwise on screen, which with no lock is a positive turn (about the view axis into the screen).
    for (let i = 1; i <= 36; i++) {
      const a = (-i * 10 * Math.PI) / 180;
      s.pointer([100 + 50 * Math.cos(a), 100 - 50 * Math.sin(a)], { ctrl: false, shift: false });
    }
    expect(s.status()).toBe(TEXT.transform.free(TEXT.transform.rotate, '360°'));
    expect(api.applyPoint(s.matrix(), [1, 2, 3])).toBeCloseToVec([1, 2, 3]);
  });

  it("a scale of 0 reaches core, and core's refusal reaches the caller with nothing changed", async () => {
    const host = await loopHost(sampleBytes());
    const design = host.design;
    const s = new TransformSession(start('scale'));
    s.modal({ typed: '0' });
    await expect(commitTransform(host, s)).rejects.toThrow(/flattens parts to nothing/);
    expect(host.design).toBe(design);
    expect(host.undoLabel).toBeNull();
  });

  it('turrets are offered for a move, and an id the design does not hold is not', () => {
    const { design } = api.applyEdits(api.newDesign('spacecraft', 'T'), [
      api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [1, 1, 1]) }),
      api.addPartOfType('Turret', { faces: api.box([2, 0, 0], [3, 1, 1]) }),
      api.addPartOfType('Mesh', { faces: api.box([4, 0, 0], [5, 1, 1]) }),
    ]);
    expect(movableIds(design, [1, 2, 3])).toEqual({ ok: [1, 2, 3], refused: [] });
    expect(movableIds(design, [3, 99])).toEqual({ ok: [3], refused: [99] });
  });

  it('no app module imports the core package by its bare name, which nothing answers to', async () => {
    const { readdirSync, readFileSync } = await import('node:fs');
    const { join, sep } = await import('node:path');
    const { fileURLToPath } = await import('node:url');
    const src = fileURLToPath(new URL('../src', import.meta.url));
    const root = /from\s+['"]@drydock-soh\/core['"]/;
    const found = (readdirSync(src, { recursive: true }) as string[])
      .filter((f) => /\.tsx?$/.test(f))
      .filter((f) => root.test(readFileSync(join(src, f), 'utf8')))
      .map((f) => f.split(sep).join('/'));
    expect(found).toEqual([]);
  });

  it("turrets can be moved, through the api's canTransform", () => {
    const { design: d } = api.applyEdits(api.newDesign('spacecraft', 'T'), [
      api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [1, 1, 1]) }),
      api.addPartOfType('Turret', { faces: api.box([2, 0, 0], [3, 1, 1]) }),
    ]);
    const turretId = 2;
    expect(movableIds(d, [1, turretId])).toEqual({ ok: [1, turretId], refused: [] });
    expect(api.canTransform(d, turretId)).toBe(true);
  });
});

describe('orientation: frames and the axis key cycle', () => {
  /** Turned 90 degrees about z: X runs along +y, Y along -x. */
  const turned: Frame = [[0, 1, 0], [-1, 0, 0], [0, 0, 1]];
  const local = { first: { kind: 'local' as const, frame: turned }, second: { kind: 'global' as const, frame: GLOBAL_FRAME } };
  /** Looking straight down: right +x, up +y, toward the viewer +z. */
  const top = { viewRight: [1, 0, 0] as api.Vec3, viewUp: [0, 1, 0] as api.Vec3, viewToward: [0, 0, 1] as api.Vec3 };

  it("Z twice in edit mode moves along the face's normal, and a third Z frees it", () => {
    const frames = framesFor('global', { mode: 'edit', links: {}, part: 1, normal: [1, 0, 0] });
    const s = new TransformSession(start('move', { frames }));
    s.modal('axisZ');
    expect(s.lock).toEqual({ kind: 'axis', axis: 2 });
    s.modal('axisZ');
    expect(s.lock).toMatchObject({ kind: 'axis', axis: 2, orientation: 'normal' });
    typeIn(s, '2');
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([2 * FEET_PER_METER, 0, 0]);
    expect(s.status()).toBe(TEXT.transform.alongAxis(TEXT.transform.move, TEXT.transform.frameAxis('Z', TEXT.orientation.normal), '2 m'));
    s.modal('axisZ');
    expect(s.lock).toEqual({ kind: 'free' });
    // Another axis starts at the header's orientation again; so do the planes.
    s.modal('axisZ');
    s.modal('axisZ');
    s.modal('axisX');
    expect(s.lock).toEqual({ kind: 'axis', axis: 0 });
    s.modal('planeZ');
    expect(s.lock).toEqual({ kind: 'plane', normal: 2 });
    s.modal('planeZ');
    expect(s.lock).toMatchObject({ kind: 'plane', normal: 2, orientation: 'normal' });
    s.modal('planeZ');
    expect(s.lock).toEqual({ kind: 'free' });
  });

  it("an orientation working as Global says so while an axis is locked in it, after the pivot's note, and not otherwise", () => {
    const frames = framesFor('local', { mode: 'object', links: {}, part: 1, normal: null });
    const s = new TransformSession(start('rotate', { frames, note: TEXT.pivot.noActive }));
    typeIn(s, '90');
    // Free: only the pivot's note.
    expect(s.status()).toBe(TEXT.transform.withNote(TEXT.transform.free(TEXT.transform.rotate, '90°'), TEXT.pivot.noActive));
    // Locked in Local, which works as Global here: the note follows.
    s.modal('axisZ');
    const local = TEXT.transform.aboutAxis(TEXT.transform.rotate, TEXT.transform.frameAxis('Z', TEXT.orientation.local), '90°');
    expect(s.status()).toBe(TEXT.transform.withNote(local, TEXT.transform.bothNotes(TEXT.pivot.noActive, frames.note!)));
    // Locked in Global (the second press): the note about Local goes.
    s.modal('axisZ');
    expect(s.status()).toBe(TEXT.transform.withNote(TEXT.transform.aboutAxis(TEXT.transform.rotate, TEXT.ship.axisName(2), '90°'), TEXT.pivot.noActive));
    // No pivot note, free: the plain line.
    expect(new TransformSession(start('rotate', { frames })).status()).toBe(TEXT.transform.free(TEXT.transform.rotate, '0°'));
  });

  it('a part with no turn of its own: Z twice locks to Local Z, the same axis, the status names Local, and a third Z frees', () => {
    const s = new TransformSession(start('move', { frames: framesFor('global', { mode: 'object', links: {}, part: 1, normal: null }) }));
    s.modal('axisZ');
    s.modal('axisZ');
    expect(s.lock).toMatchObject({ kind: 'axis', axis: 2, orientation: 'local' });
    typeIn(s, '1');
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([0, 0, FEET_PER_METER]);
    expect(s.status()).toBe(TEXT.transform.alongAxis(TEXT.transform.move, TEXT.transform.frameAxis('Z', TEXT.orientation.local), '1 m'));
    s.modal('axisZ');
    expect(s.lock).toEqual({ kind: 'free' });
  });

  it('G Z Z 1 on a face facing straight up moves 1 up its normal', () => {
    const s = new TransformSession(start('move', { frames: framesFor('global', { mode: 'edit', links: {}, part: 1, normal: [0, 0, 1] }) }));
    s.modal('axisZ');
    s.modal('axisZ');
    expect(s.lock).toMatchObject({ kind: 'axis', axis: 2, orientation: 'normal' });
    typeIn(s, '1');
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([0, 0, FEET_PER_METER]);
    expect(s.status()).toBe(TEXT.transform.alongAxis(TEXT.transform.move, TEXT.transform.frameAxis('Z', TEXT.orientation.normal), '1 m'));
  });

  it('a scale along a Local axis scales along that axis only', () => {
    const s = new TransformSession(start('scale', { frames: local, pivot: [1, 1, 0] }));
    s.modal('axisX');
    typeIn(s, '2');
    // Local X is world +y: [1, 0, 0] from the pivot stays, [0, 1, 0] from it doubles.
    expect(api.applyPoint(s.matrix(), [2, 1, 0])).toBeCloseToVec([2, 1, 0]);
    expect(api.applyPoint(s.matrix(), [1, 2, 0])).toBeCloseToVec([1, 3, 0]);
    expect(s.status()).toBe(TEXT.transform.alongAxis(TEXT.transform.scale, TEXT.transform.frameAxis('X', TEXT.orientation.local), '2'));
    // Off Local Z, in Local's plane: x and y both double, z stays.
    const p = new TransformSession(start('scale', { frames: local }));
    p.modal('planeZ');
    typeIn(p, '2');
    expect(api.applyPoint(p.matrix(), [1, 1, 1])).toBeCloseToVec([2, 2, 1]);
  });

  it('a turn about a Local axis turns about that axis; a move off it stays in its plane', () => {
    const r = new TransformSession(start('rotate', { frames: local }));
    r.modal('axisX');
    typeIn(r, '90');
    // About world +y by 90 degrees: +z goes to +x.
    expect(api.applyPoint(r.matrix(), [0, 0, 1])).toBeCloseToVec([1, 0, 0]);
    // A frame turned off every world axis: a plane lock leaves the move square to the frame's normal.
    const z = framesFor('normal', { mode: 'edit', links: {}, part: 1, normal: [1, 2, 3] });
    const m = new TransformSession(start('move', { frames: z }));
    m.modal('planeZ');
    m.pointer([170, 80], { ctrl: false, shift: false });
    const d = api.applyPoint(m.matrix(), [0, 0, 0]);
    const nz = z.first.frame[2];
    expect(d[0] * nz[0] + d[1] * nz[1] + d[2] * nz[2]).toBeCloseTo(0, 12);
    expect(Math.hypot(...d)).toBeGreaterThan(0);
  });

  it('a handle drag in Local locks to the Local axis', () => {
    // The X handle's lock as press.ts gives it, in a session whose first frame is Local turned 90 degrees about z.
    const s = new TransformSession(start('move', { ...top, frames: local, lock: { kind: 'axis', axis: 0 } }));
    expect(s.lock).toMatchObject({ kind: 'axis', axis: 0, orientation: 'local', frame: turned });
    // 20 px up the screen (+y seen from the top) moves 2 ft along world +y, Local X.
    s.pointer([150, 80], { ctrl: false, shift: false });
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([0, 2, 0]);
    // Sideways travel, square to Local X on screen, moves nothing.
    s.pointer([190, 100], { ctrl: false, shift: false });
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([0, 0, 0]);
  });

  it('Ctrl snaps the travel along a turned axis, not its world components', () => {
    // Normal along (1, 1, 0): Y is the world's up, X = Y x Z runs along (-1, 1, 0) / sqrt 2.
    const slant = framesFor('normal', { mode: 'edit', links: {}, part: 1, normal: [1, 1, 0] });
    const s = new TransformSession(start('move', { ...top, frames: slant, snapFt: 1 }));
    s.modal('axisX');
    const [sx, sy] = [-Math.SQRT1_2, Math.SQRT1_2]; // X as drawn from the top: right and up
    s.pointer([150 + 13 * sx, 100 - 13 * sy], { ctrl: false, shift: false });
    // 13 px along it: 1.3 ft.
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([-1.3 * Math.SQRT1_2, 1.3 * Math.SQRT1_2, 0]);
    s.pointer([150 + 13 * sx, 100 - 13 * sy], { ctrl: true, shift: false });
    // Snapped along the axis to 1 ft, not each world component to a foot (which would give [-1, 1, 0]).
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toBeCloseToVec([-Math.SQRT1_2, Math.SQRT1_2, 0]);
  });
});

describe('a session started from a handle', () => {
  // The press's place: start()'s startPx.
  const [startX, startY] = start('move').startPx;

  it('a session started with a lock moves along that axis only', () => {
    const s = new TransformSession(start('move', { lock: { kind: 'axis', axis: 0 } }));
    expect(s.lock).toEqual({ kind: 'axis', axis: 0 });
    s.pointer([startX + 30, startY - 40], { ctrl: false, shift: false });
    const p = api.applyPoint(s.matrix(), [0, 0, 0]);
    expect(p[1]).toBe(0);
    expect(p[2]).toBe(0);
    expect(p[0]).not.toBe(0);
  });

  it('one handle drag is one undo step; a press with no movement is none', async () => {
    const host = await loopHost(sampleBytes());
    const said: string[] = [];
    const still = new TransformSession(start('move', { lock: { kind: 'axis', axis: 0 } }));
    await commitOrReport(host, still, (t) => said.push(t));
    expect(host.undoLabel).toBeNull();
    expect(said).toEqual([]);
    const before = host.design;
    const drag = new TransformSession(start('move', { lock: { kind: 'axis', axis: 0 } }));
    drag.pointer([startX + 30, startY - 40], { ctrl: false, shift: false });
    drag.pointer([startX + 60, startY - 80], { ctrl: false, shift: false });
    await commitOrReport(host, drag, (t) => said.push(t));
    expect(host.undoLabel).toBe(TEXT.transform.move);
    expect(said).toEqual([]);
    // a diagonal drag moved part 1 along X only: only the lock gives that
    const c = (d: api.Design) => api.getPart(d, 1)!.faces[0]!.tris[0]![0]!.pos;
    expect(c(host.design)[1]).toBe(c(before)[1]);
    expect(c(host.design)[2]).toBe(c(before)[2]);
    expect(c(host.design)[0]).not.toBe(c(before)[0]);
    await host.undo();
    expect(host.undoLabel).toBeNull();
  });
});

describe('a scale started from a handle', () => {
  // A handle drag on the X axis's box seen from the front, the pivot drawn at (200, 200), 0.1 ft per pixel: the
  // arrow is 90 px, 9 ft, long.
  const handleScale = (press: readonly [number, number]): TransformSession =>
    new TransformSession(
      start('scale', { lock: { kind: 'axis', axis: 0 }, pivotPx: [200, 200], startPx: press, scaleRefFt: 9 }),
    );
  const xFactor = (s: TransformSession): number => api.applyPoint(s.matrix(), [1, 0, 0])[0];

  it('a press at [201, 201] dragged to the arrow end gives a sane factor', () => {
    const s = handleScale([201, 201]);
    s.pointer([290, 200], { ctrl: false, shift: false });
    // 89 px along X over the arrow's 90: about twice, not the 64 times that the distances from the pivot would give.
    expect(xFactor(s)).toBeCloseTo(1 + 89 / 90, 9);
    // Across the arrow counts for nothing: only the travel along the drawn axis does.
    s.pointer([290, 260], { ctrl: false, shift: false });
    expect(xFactor(s)).toBeCloseTo(1 + 89 / 90, 9);
    expect(api.applyPoint(s.matrix(), [0, 1, 1])).toBeCloseToVec([0, 1, 1]);
  });

  it('a press on the pivot still scales', () => {
    const s = handleScale([200, 200]);
    s.pointer([245, 200], { ctrl: false, shift: false });
    expect(xFactor(s)).toBeCloseTo(1.5, 9);
    expect(s.isIdentity()).toBe(false);
  });

  it('dragged back past the pivot it mirrors, which core takes; a factor of exactly 0 is refused cleanly', async () => {
    const host = await loopHost(sampleBytes());
    const said: string[] = [];
    const flat = handleScale([290, 200]);
    flat.pointer([200, 200], { ctrl: false, shift: false }); // back by the arrow's whole length: 0
    expect(xFactor(flat)).toBe(0);
    await commitOrReport(host, flat, (t) => said.push(t));
    expect(said).toEqual(['this transform flattens parts to nothing (its determinant is 0)']);
    expect(host.undoLabel).toBeNull();
    const mirror = handleScale([290, 200]);
    mirror.pointer([110, 200], { ctrl: false, shift: false }); // past the pivot to the far side: -1
    expect(xFactor(mirror)).toBeCloseTo(-1, 9);
    await commitOrReport(host, mirror, (t) => said.push(t));
    expect(said).toHaveLength(1);
    expect(host.undoLabel).toBe(TEXT.transform.scale);
  });

  it('Ctrl snaps a handle scale to tenths', () => {
    const s = handleScale([290, 200]);
    s.pointer([303, 200], { ctrl: true, shift: false }); // 1 + 13/90 = 1.144...
    expect(xFactor(s)).toBeCloseTo(1.1, 9);
  });
});

describe("Shift's fine steps", () => {
  const plain = { ctrl: false, shift: false };
  const fine = { ctrl: false, shift: true };
  const at = (s: TransformSession): api.Vec3 => api.applyPoint(s.matrix(), [0, 0, 0]);

  it('Shift makes the pointer count a tenth from where it went down', () => {
    // Move along X: 100 px is 10 ft; with Shift the next 100 px are 1 ft; let go, the next 100 px are 10 ft again.
    const s = new TransformSession(start('move', { lock: { kind: 'axis', axis: 0 } }));
    s.pointer([250, 100], plain);
    expect(at(s)[0]).toBeCloseTo(10, 9);
    s.pointer([350, 100], fine);
    expect(at(s)[0]).toBeCloseTo(11, 9);
    s.pointer([450, 100], plain);
    expect(at(s)[0]).toBeCloseTo(21, 9);
    // A free move too, in the screen plane.
    const free = new TransformSession(start('move'));
    free.pointer([150, 100], fine);
    free.pointer([250, 0], fine);
    expect(at(free)).toBeCloseToVec([1, 0, 1]);

    // Rotate: a quarter turn of sweep with Shift held is 9°.
    const r = new TransformSession(start('rotate', { lock: { kind: 'axis', axis: 1 } }));
    r.pointer([150, 100], fine);
    r.pointer([100, 50], fine);
    expect(Math.abs(Number(/(-?[\d.]+)°/.exec(r.status())![1]))).toBeCloseTo(9, 6);

    // Scale: the factor moves a tenth as far.
    const sc = new TransformSession(start('scale'));
    sc.pointer([150, 100], fine);
    sc.pointer([200, 100], fine); // the pointer's distance from the pivot 50 → 55 effective: 1.1
    expect(api.applyPoint(sc.matrix(), [1, 0, 0])[0]).toBeCloseTo(1.1, 9);

    // Ctrl with Shift still snaps the result: 10 ft + 1.4 ft fine is 11.4 ft, on the half-metre grid.
    const snap = new TransformSession(start('move', { lock: { kind: 'axis', axis: 0 } }));
    snap.pointer([250, 100], plain);
    snap.pointer([390, 100], { ctrl: true, shift: true });
    const step = 0.5 * FEET_PER_METER;
    expect(at(snap)[0]).toBeCloseTo(Math.round(11.4 / step) * step, 9);
  });

  it('Shift mid-drag on a scale box keeps the lock and gives fine steps', () => {
    // The X box seen from the front, pivot at (200, 200), arrow 90 px = 9 ft.
    const box = (shiftAtPress: boolean): TransformSession =>
      new TransformSession(start('scale', { lock: handleLock(0, shiftAtPress), pivotPx: [200, 200], startPx: [290, 200], scaleRefFt: 9 }));
    const s = box(false);
    s.pointer([335, 200], plain); // 45 px along X: 1.5
    expect(api.applyPoint(s.matrix(), [1, 0, 0])[0]).toBeCloseTo(1.5, 9);
    s.pointer([425, 200], fine); // 90 px more, a tenth: 1.6
    expect(s.lock).toEqual({ kind: 'axis', axis: 0 });
    expect(api.applyPoint(s.matrix(), [1, 0, 0])[0]).toBeCloseTo(1.6, 9);
    expect(api.applyPoint(s.matrix(), [0, 1, 1])).toBeCloseToVec([0, 1, 1]);

    // Started with Shift held: the Y and Z pair, which letting Shift go keeps.
    const pair = box(true);
    expect(pair.lock).toEqual({ kind: 'plane', normal: 0 });
    pair.pointer([290, 150], fine);
    pair.pointer([290, 120], plain);
    expect(pair.lock).toEqual({ kind: 'plane', normal: 0 });
    const m = api.applyPoint(pair.matrix(), [1, 1, 1]);
    expect(m[0]).toBeCloseTo(1, 9);
    expect(m[1]).toBeCloseTo(m[2], 9);
    expect(m[1]).not.toBeCloseTo(1, 3);
  });
});

describe('a scale tweak pressed near the pivot', () => {
  // A tweak with the Scale tool: the pivot drawn at (100, 100), the floor 100 px from it.
  const tweak = (press: readonly [number, number]): TransformSession =>
    new TransformSession(start('scale', { startPx: press, scaleFloorPx: 100 }));
  const xFactor = (s: TransformSession): number => api.applyPoint(s.matrix(), [1, 0, 0])[0];
  const plain = { ctrl: false, shift: false };

  it('pressed on the pivot, it grows smoothly from the floor and leaves one undo step', async () => {
    const s = tweak([100, 100]);
    s.pointer([101, 100], plain);
    expect(xFactor(s)).toBeCloseTo(1.01, 9);
    s.pointer([150, 100], plain);
    expect(xFactor(s)).toBeCloseTo(1.5, 9);
    expect(s.isIdentity()).toBe(false);
    const host = await loopHost(sampleBytes());
    await commitTransform(host, s);
    expect(host.undoLabel).toBe(TEXT.transform.scale);
  });

  it('pressed 2 px from the pivot, a few pixels give a small factor, not a jump', () => {
    const s = tweak([102, 100]);
    s.pointer([105, 100], plain); // 3 px out from the press: 3 over the 100 px floor
    expect(xFactor(s)).toBeCloseTo(1.03, 9);
    s.pointer([152, 100], plain);
    expect(xFactor(s)).toBeCloseTo(1.5, 9);
    s.pointer([102, 100], plain); // back on the press: no change
    expect(s.isIdentity()).toBe(true);
  });

  it('pressed past the floor, it is the ratio of distances as S gives', () => {
    const s = tweak([250, 100]);
    s.pointer([325, 100], plain);
    expect(xFactor(s)).toBeCloseTo(1.5, 9);
  });

  it('lockLines: free none; X on Global is [1,0,0]; Shift+Z on Global draws X and Y; an axis in a Local frame is that frame\'s axis', () => {
    expect(lockLines({ kind: 'free' })).toEqual([]);
    expect(lockLines({ kind: 'axis', axis: 0 })).toEqual([{ axis: 0, dir: [1, 0, 0] }]);
    expect(lockLines({ kind: 'plane', normal: 2 })).toEqual([{ axis: 0, dir: [1, 0, 0] }, { axis: 1, dir: [0, 1, 0] }]);
    const turned: Frame = [[0, 1, 0], [-1, 0, 0], [0, 0, 1]];
    expect(lockLines({ kind: 'axis', axis: 0, frame: turned, orientation: 'local' })).toEqual([{ axis: 0, dir: [0, 1, 0] }]);
    expect(lockLines({ kind: 'plane', normal: 2, frame: turned, orientation: 'local' })).toEqual([{ axis: 0, dir: [0, 1, 0] }, { axis: 1, dir: [-1, 0, 0] }]);
  });

  it('lockLines follows the session: X, then X again (the second orientation), then X a third time frees it', () => {
    const s = new TransformSession(start('move', { frames: framesFor('global', { mode: 'object', links: {}, part: 1, normal: null }) }));
    s.modal('axisX');
    expect(lockLines(s.lock)).toEqual([{ axis: 0, dir: [1, 0, 0] }]);
    s.modal('axisX');
    expect(lockLines(s.lock)).toHaveLength(1);
    expect(s.lock).toMatchObject({ orientation: 'local' });
    s.modal('axisX');
    expect(lockLines(s.lock)).toEqual([]);
  });
});

describe('a snapped slide with Correct UVs', () => {
  // Surface B Task 3's must-fix, where the user hits it: a ring of a textured slab dragged 1.1 ft with Ctrl held, put
  // through the app's own snap (TransformSession's moveDelta, which calls shared/grid-snap.ts snapTo), lands at exactly
  // 1.0 ft, the slab's loop spacing; elementEdit then sends moveElements with uv: 'correct'. The slab's loops are 1 ft
  // apart from x = 0.7, on the 1 ft grid's spacing, and its UVs are its feet from its corner over 6 (as 32-bit floats).
  it('a slide snapped to the loop spacing keeps the texture', () => {
    const W = 6;
    const O = 0.7;
    const vs: api.Vec3[] = [];
    for (let i = 0; i <= W; i++) for (let j = 0; j <= W; j++) vs.push([O + j, i, 0.5]);
    const polys: number[][] = [];
    for (let i = 0; i < W; i++) for (let j = 0; j < W; j++) polys.push([i * (W + 1) + j, i * (W + 1) + j + 1, (i + 1) * (W + 1) + j + 1, (i + 1) * (W + 1) + j]);
    const uvOf = (p: readonly number[]): [number, number] => [Math.fround((p[0]! - O) / W), Math.fround(p[1]! / W)];
    const faces = api.mesh(vs, polys).map((f) => ({ ...f, tris: f.tris.map((t) => t.map((v) => ({ ...v, uv: uvOf(v.pos) }))) }));
    const added = api.applyEdit(api.newDesign('spacecraft', 'Snap test'), api.addPartOfType('Hull', { faces }));
    const part = (added.change as { added: readonly number[] }).added[0]!;
    const d = api.applyEdit(added.design, api.smoothParts([part])).design;
    const inBand = (x0: number, x1: number) => (f: api.Face): boolean => f.tris.flat().every((v) => v.pos[0] >= O + x0 - 1e-9 && v.pos[0] <= O + x1 + 1e-9);
    const ring = api.getPart(d, part)!.faces.flatMap((f, i) => (inBand(1, 3)(f) ? [i] : []));
    expect(ring).toHaveLength(2 * W);

    const s = new TransformSession(start('move', { units: 'ft', snapFt: 1 }));
    s.pointer([161, 100], { ctrl: true, shift: false }); // 1.1 ft right, snapped to the foot
    expect(api.applyPoint(s.matrix(), [0, 0, 0])).toEqual([1, 0, 0]);
    let after = d;
    for (const e of elementEdit(part, { faces: ring }, s.matrix(), {}, 'correct')) {
      const r = api.applyEdit(after, e);
      expect(r.change.notes ?? []).not.toEqual(expect.arrayContaining([expect.stringMatching(/left the surface/)]));
      after = r.design;
    }
    const moved = api.getPart(after, part)!.faces.filter(inBand(2, 4));
    expect(moved).toHaveLength(2 * W);
    for (const f of moved) {
      for (const v of f.tris.flat()) {
        const want = uvOf(v.pos);
        expect(Math.abs(v.uv[0] - want[0]), `u at ${v.pos.join(', ')}`).toBeLessThanOrEqual(1e-9);
        expect(Math.abs(v.uv[1] - want[1]), `v at ${v.pos.join(', ')}`).toBeLessThanOrEqual(1e-9);
      }
    }
  });
});
