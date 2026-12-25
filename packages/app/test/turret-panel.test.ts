// SPDX-License-Identifier: MIT
// The turret panel's own rules: the words for where a gun turns, what a pick on the shape changes, which way the ring and
// the arc turn, and what make is told.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { makeOptions, turnWords, turretProblems, wholeChange } from '../src/renderer/model/turret-panel';
import { pickChange, wrapDeg } from '../src/renderer/view/turret-drag';
import { carried, turretMarks } from '../src/renderer/view/turret-marks';
import { TEXT } from '../src/shared/text';

/** A turret drawn forward and upright: the gun axis is +x, as firing direction × base axis. */
const POINTS: api.TurretPoints = {
  basePivot: [0, 0, 0],
  baseAxis: [0, 0, 1],
  gunPivot: [0, 0, 1],
  barrel: { muzzle: [0, 4, 1], dir: [0, 1, 0] },
  gunAxis: [1, 0, 0],
  sight: null,
};

const near = (got: readonly number[], want: readonly number[]): void => want.forEach((v, k) => expect(got[k]).toBeCloseTo(v, 6));

it('calls the turret by its name, not its number', () => {
  const d = api.applyEdit(api.newDesign('spacecraft', 'T'), api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) })).design;
  const id = d.parts[0]!.id;
  const c = { ...api.EMPTY_COMPANION, names: { [id]: 'Dorsal gun' } } as api.Companion;
  const problem = { id: 'turret-no-screen', title: `Nobody can man turret ${id}.`, parts: [id] } as unknown as api.Problem;
  expect(turretProblems(d, c, id, [problem, problem])).toEqual(['Nobody can man Dorsal gun.']);
});

describe('where the gun turns, in words', () => {
  const t = TEXT.turret;
  const forward = { dir: [0, 1, 0] as api.Vec3, way: 'forward' as const };

  it('names the side it turns to, whatever it is drawn toward', () => {
    expect(turnWords({ drawn: forward, manned: { turn: 1, dir: [-1, 0, 0], way: 'port' } }, true)).toBe(t.turnsTo(t.ways.to.port, true));
    // Drawn aft with a seat facing aft: it swings forward.
    expect(turnWords({ drawn: { dir: [0, -1, 0], way: 'aft' }, manned: { turn: Math.PI, dir: [0, 1, 0], way: 'forward' } }, true)).toBe(t.turnsTo(t.ways.to.forward, true));
  });

  it('says it stays only when it doesn’t move at all', () => {
    expect(turnWords({ drawn: forward, manned: { turn: 0, dir: [0, 1, 0], way: 'forward' } }, false)).toBe(t.turnsStay(t.ways.at.forward, false));
    expect(turnWords({ drawn: forward, manned: { turn: 0.5, dir: [0.48, 0.88, 0], way: 'forward' } }, true)).toBe(t.turnsLittle(t.ways.at.forward, true));
  });

  it('says nobody can sit there without a screen, and nothing while shots are unknown', () => {
    expect(turnWords({ drawn: forward, manned: null }, true)).toBe(t.nobody);
    expect(turnWords({ drawn: null, manned: null }, true)).toBe('');
  });
});

describe('the ring and the arc', () => {
  it('turns right-handed about the base axis and tilts toward it', () => {
    // A quarter turn of a gun drawn forward points it to port; a tilt then raises it.
    near(carried(POINTS, Math.PI / 2, 0).dir, [-1, 0, 0]);
    near(carried(POINTS, 0, Math.PI / 2).dir, [0, 0, 1]);
    near(carried(POINTS, Math.PI / 2, Math.PI / 2).dir, [0, 0, 1]);
    const marks = turretMarks({ points: POINTS, made: true, gunner: null, turn: 0, tilt: 0 });
    const a = marks.ring!(0);
    const b = marks.ring!(90);
    near([b[0], b[1]], [-a[1], a[0]]);
    expect(marks.arc!(90)[2]).toBeGreaterThan(marks.arc!(0)[2]);
  });

  it('offers the points only as drawn, and no ring before the turret is made', () => {
    const ids = (turn: number, made: boolean): string[] => turretMarks({ points: POINTS, made, gunner: null, turn, tilt: 0 }).dots.map((d) => d.id);
    expect(ids(0, false)).toEqual(['basePivot', 'gunPivot', 'muzzle']);
    expect(ids(1, true)).toEqual(['turn', 'tilt']);
  });

  it('keeps an angle within a half turn each way', () => {
    expect([wrapDeg(190), wrapDeg(-190), wrapDeg(180), wrapDeg(-180)]).toEqual([-170, 170, 180, 180]);
  });
});

describe('a pick on the shape', () => {
  it('keeps the base axis the way it had', () => {
    expect(pickChange('base', { at: [1, 2, 3], axis: [0, 0, -1] }, true, POINTS)).toEqual({ basePivot: [1, 2, 3], baseAxis: [0, 0, 1] });
  });

  it('takes the barrel’s direction from a round end, away from the gun’s pivot, and only a place from one edge', () => {
    expect(pickChange('muzzle', { at: [0, 5, 1], axis: [0, -1, 0] }, true, POINTS)).toEqual({ barrel: { muzzle: [0, 5, 1], dir: [0, 1, 0] } });
    expect(pickChange('muzzle', { at: [0, 5, 1], axis: [1, 0, 0] }, false, POINTS)).toEqual({ barrel: { muzzle: [0, 5, 1] } });
  });
});

describe('what Make Turret is told', () => {
  it('leaves the points to core until one is changed, and leaves out a gun axis there is none of', () => {
    expect(makeOptions({ ids: [1, 2], gun: [2], points: null })).toEqual({ gun: [2] });
    expect('gunAxis' in wholeChange({ ...POINTS, gunAxis: null })).toBe(false);
    expect(wholeChange(POINTS)).toEqual(POINTS);
  });
});
