// SPDX-License-Identifier: MIT
// What Test a route says of a door that stops people (renderer/interior/route-panel.ts): a route the game lays through a
// door that stays shut is no way there, and a lock is told apart from paths that nothing joins.
import { describe, expect, it } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../src/shared/text';
import { routeWords, scoreWords } from '../src/renderer/interior/route-panel';

const t = TEXT.interior.crew;
const route = (more: object): api.ShipRoute => ({ walk: { ok: true, legs: [], fromInside: true, toInside: true, failure: null }, withLifts: null, lifts: [], gameTakes: 'walk', playersOnly: null, stoppedAt: null, runsInto: null, notes: [], ...more }) as unknown as api.ShipRoute;
const o = { numbers: false, name: (id: number) => `Door ${id === 12 ? 'aft' : 'fore'}`, locked: (id: number) => id === 12 };

describe('the words of a tested route', () => {
  it('a door that stays shut stops them, though the route goes through, and the rest of the notes stay', () => {
    const r = route({ stoppedAt: 12, notes: ['This way is 12 m long.', "People stop at part 12 (Door, type 9): it is shut."] });
    expect(routeWords(r, o)).toEqual({ says: t.stopsAt('Door aft'), notes: [t.notTied, 'This way is 12 m long.'] });
    expect(routeWords(r, { ...o, numbers: true }).notes).toHaveLength(3);
  });
  it('a path that runs into something is no way there, and the panel counts such trips', () => {
    const r = route({ runsInto: 18, notes: ['People run into part 18 (Barrier, type 20): the crew path there goes through it.'] });
    expect(routeWords(r, { ...o, name: () => 'Stairs' })).toEqual({ says: t.runsInto('Stairs'), notes: [t.runsIntoWhy] });
    const score = { unreached: 0, meanJoints: 5.8, shortLegs: 0, rightAngles: 0, totalFt: 90, stopped: 2 };
    expect([scoreWords(score), scoreWords({ ...score, stopped: 0 })]).toEqual([t.stopped(2), t.reached('5.8')]);
  });
  it('a lock names its door; a door that is only shut, or none, is a break in the paths', () => {
    const cut = (ids: readonly number[]): api.ShipRoute => route({ walk: { ok: false, legs: [], failure: { reason: 'separate-pieces', text: 'part 12', switchedOff: ids.map((partId) => ({ tiedTo: { partId } })) } } });
    expect(routeWords(cut([12, 12, 13]), o)).toEqual({ says: t.breaks, notes: [t.lockedFor('Door aft')] });
    expect(routeWords(cut([13]), o).notes).toEqual([t.failures['separate-pieces']]);
  });
});
