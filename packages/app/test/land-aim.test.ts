// SPDX-License-Identifier: MIT
// What the pointer's line passes (renderer/interior/land-aim.ts) and where a drawing lands for it (place-tool.ts landOn), over a drawn ship and the real core: a hull far over the
// ship's zero height, a smaller one before it, and a room in the large one.
import { beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { InteriorDeps, Px } from '../src/renderer/interior/deps';
import { alongLine, behindAt, goBehind } from '../src/renderer/interior/land-aim';
import { levelAt } from '../src/renderer/interior/level-surface';
import { hostAt, landOn, type LandingOptions } from '../src/renderer/interior/place-tool';
import { roomRows } from '../src/worker/interior/rooms';
import { drawnRooms } from './helpers/drawn-rooms';

vi.mock('../src/renderer/interior/app-settings', () => ({ appSettings: async () => ({}), settingsSoFar: () => null, hallwayEnds: () => ({}) }));

const [BODY, POD] = [1, 2];
/** The view's middle: what the camera looks at. */
const MIDDLE: Px = [800, 450];

function ship(room: boolean, gravity?: readonly api.GravityArea[]): { design: api.Design; companion: api.Companion } {
  const { design } = api.applyEdits(api.newDesign('spacecraft', 'T'), [
    api.addPartOfType('Hull', { faces: api.box([-50, 0, 700], [50, 200, 760]) }),
    api.addPartOfType('Hull', { faces: api.box([-10, -40, 720], [10, -20, 740]) }),
  ]);
  const doc = new api.DesignDocument(design as never);
  if (room) doc.apply(api.commandOf(api.makeRoom({ starter: 'box', size: [20, 20, 9], frame: api.translation([0, 100, 725]) }, gravity ? { gravity } : {})) as never);
  return { design: doc.design as unknown as api.Design, companion: doc.companion as unknown as api.Companion };
}

interface Look {
  readonly picked?: boolean;
  readonly floor?: number;
  readonly within?: string;
}
function look(s: ReturnType<typeof ship>, from: api.Vec3, to: api.Vec3, o: Look = {}): InteriorDeps {
  const { d } = drawnRooms({ ...s, companion: { ...s.companion, rooms: s.companion.rooms ?? ({ rooms: {}, links: {} } as never) } }, from, to);
  const rooms = roomRows(s, api.roomList(s.design, s.companion)).map((r) => ({ ...r, within: o.within ?? null }));
  Object.assign(d.ctx.view, { things: { mainOf: (id: number) => id } });
  return Object.assign(d, {
    state: { view: { rooms }, activeRoom: o.picked ? rooms[0]!.id : null, snap: true, space: 'both', row: (id: string) => rooms.find((r) => r.id === id) ?? null },
    surface: () => (o.floor === undefined ? null : levelAt(o.floor)),
  });
}
const things = (d: InteriorDeps): (string | number)[] => alongLine(d, d.ctx.view.viewport.ray(MIDDLE)).map((m) => ('room' in m.of ? m.of.room : m.of.part));
const lands = (d: InteriorDeps, o: LandingOptions = { middleFt: 4 }): [readonly number[], string] | null => {
  const l = landOn(d, MIDDLE, o);
  return l && [l.at.map((x) => Number(x.toFixed(2)) + 0), l.height.from];
};

const ROOM = 'room-1';
const NONE: readonly api.GravityArea[] = [{ mode: 'none', down: { kind: 'flat', dir: [0, 0, -1] }, middle: 'weightless', pieces: null }];
// The key was pressed nowhere yet.
beforeEach(() => void behindAt([-100, -100]));

describe('what a drawing starts in', () => {
  it('is what one points at, and the key goes to the part behind and round again', () => {
    const d = look(ship(true), [0, -300, 730], [0, 100, 730]);
    expect(things(d)).toEqual([POD, BODY, ROOM]);
    expect(lands(d)).toEqual([[0, -30, 726], 'hull']);
    goBehind(MIDDLE);
    expect(lands(d)![1]).toBe('hull');
    goBehind(MIDDLE);
    expect(lands(d)).toEqual([[0, 100, 725], 'room']);
    goBehind(MIDDLE);
    expect(lands(d)).toEqual([[0, -30, 726], 'hull']);
  });
  it('is the nearest again once the pointer moves on by more than a click', () => {
    goBehind(MIDDLE);
    expect(behindAt([MIDDLE[0] + 2, MIDDLE[1]])).toBe(1);
    expect(behindAt([MIDDLE[0] + 9, MIDDLE[1]])).toBe(0);
    expect(behindAt(MIDDLE)).toBe(0);
  });
  it('is the room in a hull before the hull, from outside and from in it', () => {
    expect(things(look(ship(true), [0, 100, 1000], [0, 100.1, 730]))).toEqual([ROOM, BODY]);
    expect(things(look(ship(true), [0, 20, 730], [0, 100, 730]))).toEqual([ROOM, BODY]);
  });
  it('is no hidden part', () => {
    const s = ship(true);
    const hide = (id: number) => ({ ...s, design: api.applyEdit(s.design, api.setPartFlags([id], { hidden: true })).design });
    expect(things(look(hide(POD), [0, -300, 730], [0, 100, 730]))).toEqual([ROOM, BODY]);
    const space = s.design.parts.find((p) => p.type === api.PART_TYPES.RoomVoid)!.id;
    expect(things(look(hide(space), [0, -300, 730], [0, 100, 730]))).toEqual([POD, BODY]);
  });
  it('comes out at the far side of a hull, whichever way one looks through it', () => {
    const d = look(ship(false), [-300, 30, 745], [0, 30, 745]);
    const [m] = alongLine(d, d.ctx.view.viewport.ray(MIDDLE));
    expect([m!.enter[0], m!.leave![0]]).toEqual([expect.closeTo(-50, 3), expect.closeTo(50, 3)]);
    expect(lands(d)).toEqual([[0, 30, 741], 'hull']);
    expect(lands(look(ship(false), [0, 40, 400], [0, 60, 730]))![1]).toBe('hull');
  });
});

describe('the height it lands at', () => {
  it('is halfway through a room that floats', () => {
    const d = look(ship(true, NONE), [0, 100, 1000], [0, 100.1, 730]);
    expect(lands(d, { middleFt: 0 })).toEqual([[0, 100.1, expect.closeTo(729.5, 0)], 'floating']);
  });
  it('is that of a floor beside it that is near', () => {
    // The hull's middle is 730; a room 9 ft high has its floor at 725.5 there, and the room beside it at 725.
    expect(lands(look(ship(true), [-300, 60, 730], [0, 60, 730]), { middleFt: 4.5 })).toEqual([[0, 60, 725], 'hull']);
  });
  it("is the picked room's floor in the hull it lies in, and not in another", () => {
    const s = ship(true);
    expect(lands(look(s, [-300, 30, 760], [0, 30, 725], { picked: true }))).toEqual([[0, 30, 725], 'picked']);
    expect(lands(look(s, [-300, -30, 730], [0, -30, 730], { picked: true }))).toEqual([[0, -30, 726], 'hull']);
  });
  it('is that of a floor that shows, and a typed one before it', () => {
    const d = look(ship(true), [0, 100, 1000], [0, 101, 730], { floor: 710 });
    expect(lands(d)![0][2]).toBe(710);
    expect(lands(d)![1]).toBe('given');
    expect(lands(d, { typed: 740 })![0][2]).toBe(740);
  });
  it("is the ship's zero height where nothing is, and for a tool that looks for a wall by its foot", () => {
    expect(lands(look(ship(false), [300, 0, 300], [300, 1, 0]))![0][2]).toBe(0);
    expect(lands(look(ship(false), [0, 100, 1000], [0, 101, 730]), { inside: false })).toMatchObject([[0, expect.any(Number), 0], 'zero']);
    expect(lands(look(ship(false), [0, -300, 730], [0, -300, 1200]))).toBeNull();
  });
});

it('a platform stands in the room there, one begun on a platform in the room round it, and none in a bare hull', () => {
  const host = (o: Look, from: api.Vec3, to: api.Vec3): string | null => {
    const d = look(ship(true), from, to, o);
    return hostAt(d, MIDDLE, landOn(d, MIDDLE, { middleFt: 0 })!.height);
  };
  expect(host({}, [0, 100, 1000], [0, 100.1, 730])).toBe(ROOM);
  expect(host({ floor: 725 }, [0, 100, 1000], [0, 100.1, 730])).toBe(ROOM);
  expect(host({ within: 'room-9' }, [0, 100, 1000], [0, 100.1, 730])).toBe('room-9');
  expect(host({}, [0, 30, 1000], [0, 30.1, 730])).toBeNull();
});
