// SPDX-License-Identifier: MIT
// The right click over a thing of a room (renderer/interior/hands/menu.ts).
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../src/shared/text';
import { interiorMeets } from '../src/shared/interior-menu';
import { PULLS, roomEntries, thingEntries } from '../src/renderer/interior/hands/menu';
import { handsRig, means, wall, type HandsRig } from './helpers/hands-rig';

const core = vi.hoisted(() => ({ roomGrab: vi.fn(), pullMeans: vi.fn(), pullMade: vi.fn() }));
vi.mock('@drydock-soh/core/api', async (own) => ({ ...(await own<typeof import('@drydock-soh/core/api')>()), ...core }));
vi.mock('../src/renderer/interior/app-settings', () => ({ appSettings: async () => ({ resizeWalked: 'leave' }), settingsSoFar: () => ({ resizeWalked: 'leave' }), hallwayEnds: () => ({}) }));

const W = TEXT.interior.hands.menu.pull;
/** What the plan's two tables have for each thing. */
const TABLE: Readonly<Partial<Record<api.Held, readonly (readonly [of: string, words: readonly (keyof typeof W)[]])[]>>> = {
  wall: [['p1.1', ['bay', 'hallway', 'ledge', 'platform', 'wall']]],
  floor: [['p1.floor', ['floorHeight', 'tiers', 'stairs']]],
  ceiling: [['p1.ceiling', ['height']]],
  edge: [['p1.1/floor', ['slope', 'wall', 'deeper', 'stairs']], ['p1.1/ceiling', ['height', 'slopeCeiling', 'wall']]],
  break: [['p1.1/floor', ['landing', 'slope']]],
  end: [['end', ['longer', 'climb', 'twist', 'closed']]],
  post: [['end', ['room']]],
  rim: [['link-4.top', ['opening', 'slide']]],
  sill: [['link-4.bottom', ['balcony', 'opening']]],
  middle: [['l3', ['bendSide', 'bendUp', 'closed']]],
};

let r: HandsRig;
beforeEach(async () => {
  for (const fn of Object.values(core)) fn.mockReset();
  core.roomGrab.mockImplementation((_d: unknown, _c: unknown, a: api.GrabAsk) => wall({ whole: a.whole ?? false }));
  core.pullMeans.mockImplementation((_d: unknown, _c: unknown, _g: unknown, to: api.PullTo) => means({ what: to.as! }));
  core.pullMade.mockImplementation(() => null);
  r = await handsRig(core);
});
afterEach(() => r.end());

describe('the menu of a room', () => {
  it('lists every pull there is of each thing, in words', () => {
    for (const [held, kinds] of Object.entries(TABLE) as [api.Held, NonNullable<(typeof TABLE)[api.Held]>][])
      for (const [of, words] of kinds) expect(thingEntries(r.d, wall({ held, of })).map((e) => e.label), `${held} ${of}`).toEqual(words.map((w) => W[w]));
    expect(Object.keys(PULLS).sort()).toEqual(Object.keys(TABLE).sort());
    expect(thingEntries(r.d, wall({ held: 'stretch' }))).toEqual([]);
  });

  it('sends the pull itself with the length that was typed, a minus turning it round', async () => {
    const bay = (): ReturnType<typeof thingEntries>[number] => thingEntries(r.d, wall()).find((e) => e.label === W.bay)!;
    expect(bay().field!.value).toBe('4.00 ft');
    bay().run([0, 0], '7');
    await r.settle();
    bay().run([0, 0], '-2 ft');
    await r.settle();
    expect(r.made.map((m) => m.edits.map((e) => e.op))).toEqual([['pullRoom'], ['pullRoom']]);
    expect(r.made.map((m) => (m.edits[0]!.args[1] as api.PullTo).by![0])).toEqual([7, -2]);
    expect(r.made[0]!.edits[0]!.args[1]).toMatchObject({ as: 'bay' });
  });

  it('means all of the wall where the wall is to move', async () => {
    thingEntries(r.d, wall()).find((e) => e.label === W.wall)!.run([0, 0], '1');
    await r.settle();
    expect((r.made[0]!.edits[0]!.args[0] as api.Grab).whole).toBe(true);
  });

  it('changes nothing for what is no length, and says what the field takes', async () => {
    thingEntries(r.d, wall())[0]!.run([0, 0], 'far');
    await r.settle();
    expect(r.made).toEqual([]);
    expect(r.said.at(-1)).toBe(TEXT.interior.hands.menu.length);
  });

  it('offers nothing that the thing can not become, and grays with its reason what needs no length', () => {
    core.pullMeans.mockImplementation(() => means({ what: 'slope' }));
    expect(thingEntries(r.d, wall({ held: 'floor', of: 'p1.floor' }))).toEqual([]);
    core.pullMeans.mockImplementation((_d: unknown, _c: unknown, _g: unknown, to: api.PullTo) => means({ what: to.as!, why: 'The ends are too far apart.' }));
    const [longer, , , closed] = thingEntries(r.d, wall({ held: 'end', of: 'end' }));
    expect(longer!.enabled).toBe(true);
    expect(closed).toMatchObject({ enabled: false, why: 'The ends are too far apart.' });
  });

  it('a left or right side of an opening gets wider to its own side', () => {
    const [wider] = PULLS.rim!;
    const by = (of: string): readonly number[] => wider!.to(wall({ held: 'rim', of }), 2).by!.map((x) => x + 0);
    // Out is +x and up is +z: seen from inside, left is +y.
    expect(by('link-4.left')).toEqual([0, 2, 0]);
    expect(by('link-4.right')).toEqual([0, -2, 0]);
    expect(by('link-4.top')).toEqual([0, 0, 2]);
    expect(by('link-4.bottom')).toEqual([0, 0, -2]);
  });

  it('a door is only shown where it was clicked, as there are several to choose from; a window is put in', () => {
    Object.assign(r.d.ctx, { actions: { available: () => null } });
    r.state.pickRooms(['room-1']);
    const tool = { hover: vi.fn(), click: vi.fn() };
    const put = (id: string): void => void roomEntries(r.d, { tool: () => tool as never }).find((e) => e.id === `put.${id}`)!.run([5, 6]);
    put('door');
    expect(r.state.tool).toBe('door');
    expect([tool.hover.mock.calls, tool.click.mock.calls.length]).toEqual([[[[5, 6]]], 0]);
    put('window');
    expect(tool.click).toHaveBeenCalledTimes(1);
  });

  it('rows and rings are for rooms as for what stands in them', () => {
    const s = { rooms: 0, things: 0, snap: true, keepTurn: false };
    expect([interiorMeets('roomOrThings', s), interiorMeets('roomOrThings', { ...s, rooms: 1 }), interiorMeets('roomOrThings', { ...s, things: 1 })]).toEqual([false, true, true]);
  });
});
