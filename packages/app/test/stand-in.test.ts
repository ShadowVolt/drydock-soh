// SPDX-License-Identifier: MIT
// Standing in a room and walking within its walls (view/camera-moves.ts standIn, view/walk.ts, interior/walk-bounds.ts roomBounds).
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { FLAT } from '../src/renderer/interior/room-areas';
import { standInRoom } from '../src/renderer/interior/stand-in';
import { BODY_FT, longWay, middleOf, roomBounds } from '../src/renderer/interior/walk-bounds';
import { eyeOf } from '../src/renderer/view/camera-math';
import { placeOverFeet, walkedAt } from '../src/renderer/view/room-down';
import { FEET_PER_METER as M } from '../src/shared/grid-snap';
import { fakePage, HULL, joint, standRig, planRoom, room } from './helpers/stand-rig';

const m = (x: number, y: number, z = 0): api.Vec3 => [x * M, y * M, z * M];
const inMeters = (p: api.Vec3): number[] => p.map((v) => v / M);

describe('where a person in a room can go', () => {
  // Two rooms side by side, 5 by 6 m each, their shared wall at x = 0, and a third behind the first.
  const rooms = [planRoom('Cabin', -5, 0, 0, 6), planRoom('Bridge', 0, 0, 5, 6), planRoom('Hold', -5, 6, 0, 12)];
  const door = joint('door', 'Cabin', 'Bridge', 0, 3, 'x');

  it('walls stop and doors let through', () => {
    const b = roomBounds(rooms, [door], BODY_FT);
    // Straight at the shared wall: 28 cm before it.
    expect(inMeters(b.step(m(-2, 1), m(2, 1)))[0]).toBeCloseTo(-0.28, 3);
    // The same through the door, and on into the other room up to its far wall.
    const [x, y, z] = inMeters(b.step(m(-2, 3), m(9, 3)));
    expect([x, y, z]).toEqual([expect.closeTo(4.72, 3), expect.closeTo(3, 6), 0]);
    // Without the door there is none.
    expect(inMeters(roomBounds(rooms, [], BODY_FT).step(m(-2, 3), m(2, 3)))[0]).toBeCloseTo(-0.28, 3);
    // Furniture and shut doors aren't asked about; what is only planned opens nothing.
    expect(inMeters(roomBounds(rooms, [{ ...door, planned: true }], BODY_FT).step(m(-2, 3), m(2, 3)))[0]).toBeCloseTo(-0.28, 3);
  });

  it('one slides along a wall', () => {
    const b = roomBounds(rooms, [door], BODY_FT);
    const [x, y] = inMeters(b.step(m(-1, 1), m(1, 1.8)));
    expect(x).toBeCloseTo(-0.28, 3);
    expect(y).toBeCloseTo(1.8, 2);
    // Into a corner, and no farther.
    const [cx, cy] = inMeters(b.step(m(-4, 5), m(-9, 9)));
    expect([cx, cy]).toEqual([expect.closeTo(-4.72, 3), expect.closeTo(5.72, 3)]);
  });

  it('stairs and ladders carry nobody, and a floor above is not the next room', () => {
    const up = [rooms[0]!, planRoom('Loft', -5, 0, 0, 6, 3 * M)];
    const b = roomBounds(up, [joint('stairs', 'Cabin', 'Loft', -2, 3, 'x')], BODY_FT);
    expect(inMeters(b.step(m(-3, 3), m(-1, 3)))).toEqual([expect.closeTo(-1, 6), expect.closeTo(3, 6), 0]);
    expect(inMeters(b.step(m(-3, 3, 3), m(-1, 3, 3)))[2]).toBeCloseTo(3, 6);
  });

  it('put down too near a wall one stands off it, and in a closet narrower than a person where one was put', () => {
    const b = roomBounds(rooms, [], BODY_FT);
    const p = inMeters(b.step(m(-0.05, 3), m(-0.05, 3)));
    expect(p[0]).toBeLessThanOrEqual(-0.28 + 1e-6);
    expect(p[0]).toBeGreaterThan(-0.5);
    const closet = roomBounds([planRoom('Closet', 0, 0, 0.4, 2)], [], BODY_FT);
    expect(closet.step(m(0.2, 1), m(0.2, 1.5))).toEqual(m(0.2, 1));
  });

  it('with no place said it is the middle, looking along the longer side', () => {
    expect(middleOf(rooms[0]!)).toEqual([-2.5 * M, 3 * M]);
    expect(longWay(rooms[0]!)).toEqual([0, 1]);
    expect(longWay(planRoom('Wide', 0, 0, 6, 2))).toEqual([1, 0]);
    // An L: a place on its floor, and not the middle of the box round it.
    const bent = { ...planRoom('Bent', 0, 0, 8, 8), outlines: [[[0, 0], [8, 0], [8, 2], [2, 2], [2, 8], [0, 8]].map(([x, y]) => [x! * M, y! * M] as const)] };
    const [x, y] = middleOf(bent as never);
    expect(x < 2 * M || y < 2 * M).toBe(true);
  });
});

describe('standing in a room of a ship', () => {
  let page: ReturnType<typeof fakePage>;
  beforeEach(() => void (page = fakePage()));
  afterEach(() => page.restore());
  const SHIP = [HULL, room('Cabin', 0, -3, 0, 4, 6), room('Bridge', 0, 5, 0, 5, 4)];

  it('the eye is 1.68 m over the floor, and Esc gives the view from before standing, also after a walk', async () => {
    const r = await standRig(page, SHIP);
    const before = r.viewport.orbit;
    standInRoom(r.d, r.keyOf('Cabin'));
    expect(inMeters(eyeOf(r.viewport.orbit))).toEqual([expect.closeTo(0, 6), expect.closeTo(-3, 6), expect.closeTo(1.68, 6)]);
    // W walks to the wall ahead.
    expect(r.key('KeyW')).toBe(true);
    page.frames(60);
    r.key('KeyW', { up: true });
    page.frames(2);
    expect(eyeOf(r.viewport.orbit)[1] / M).toBeCloseTo(-0.28, 2);
    expect(page.waiting()).toBe(0);
    // A frame drawn meanwhile ends nothing: it is the person who moved the camera.
    r.draw();
    expect(r.moves.standsIn).toBe(true);
    expect(r.key('Escape')).toBe(true);
    expect(r.viewport.orbit).toBe(before);
    expect(r.moves.standsIn).toBe(false);
    expect(r.key('KeyW')).toBe(false);
    r.close();
  });

  it('on a platform it is the platform, turned over too: its gravity ends under the eyes, and what is over it is the room round it', async () => {
    const r = await standRig(page, [HULL]);
    const none = { floor: 'none', walls: 'none', ceiling: 'none' } as const;
    await r.edit(api.makeRoom({ inside: r.host.design.parts[0]!.id }, { name: 'Tank', surfaces: none, gravity: [{ ...FLAT, mode: 'none' }] }));
    const deck = (name: string, y: number, over: 1 | -1): api.Edit =>
      api.makeRoom({ starter: 'box', size: [3 * M, 3 * M, 2 * M], frame: [1, 0, 0, 0, 0, over, 0, y * M, 0, 0, over, 0, 0, 0, 0, 1] as unknown as api.Mat4 }, { name, platform: { in: r.keyOf('Tank') } });
    await r.edit(deck('Deck', -6, 1));
    await r.edit(deck('Loft', 6, -1));
    for (const [name, y, up] of [['Deck', -6, 1], ['Loft', 6, -1]] as const) {
      standInRoom(r.d, r.keyOf(name));
      const eye = r.moves.standingEye!;
      expect(inMeters(eye), name).toEqual([expect.closeTo(0, 3), expect.closeTo(y, 3), expect.closeTo(1.68 * up, 1)]);
      expect(r.element.querySelector('.only-chip')!.querySelector('span')!.textContent, name).toContain(name);
      // Where Preview begins: on the platform, and not in the space their head is in.
      const at = placeOverFeet(r.host.design, r.moves.standingFeet, eye)!;
      expect(at[2] * up, name).toBeCloseTo(1, 1);
      const id = walkedAt(r.host.design, at)!;
      expect(r.state.row(r.keyOf(name))!.parts, name).toContain(id);
      r.moves.stepOut();
    }
    expect(r.moves.standingFeet).toBeNull();
    // In a room as high as people are nothing is another place than the eye's.
    r.close();
    const plain = await standRig(page, SHIP);
    standInRoom(plain.d, plain.keyOf('Cabin'));
    expect(placeOverFeet(plain.host.design, plain.moves.standingFeet, plain.moves.standingEye)).toBeNull();
    plain.close();
  });

  it('the grids come back', async () => {
    const r = await standRig(page, SHIP);
    r.state.showFloor(r.state.floors[0]!.z);
    for (let i = 0; i < 40 && !r.cut.surface; i++) await new Promise((done) => setTimeout(done, 5));
    const lines = r.d.overlay.getObjectByName('floor shown')!;
    expect([lines.visible, r.hidden.size, r.scene.clipPlanes().length]).toEqual([true, 0, 1]);
    standInRoom(r.d, r.keyOf('Cabin'));
    // The whole ship, without the ground's grid and the floor's.
    expect([lines.visible, r.hidden.size, r.scene.clipPlanes().length]).toEqual([false, 1, 0]);
    r.moves.stepOut();
    expect([lines.visible, r.hidden.size, r.scene.clipPlanes().length]).toEqual([true, 0, 1]);
    r.close();
  });

  it('undo while standing keeps standing where the room still is, else goes back', async () => {
    const r = await standRig(page, SHIP);
    const before = r.viewport.orbit;
    await r.edit(room('Closet', -4, 9, 0, 2, 2));
    // The page's keys stay the page's: Ctrl+Z isn't the walk's.
    standInRoom(r.d, r.keyOf('Cabin'));
    expect(r.key('KeyZ', { ctrl: true })).toBe(false);
    await r.host.undo();
    for (let i = 0; i < 40 && r.state.view!.rooms.length > 2; i++) await new Promise((done) => setTimeout(done, 5));
    expect(r.moves.standsIn).toBe(true);
    // Now the room one stands in goes.
    r.moves.stepOut();
    await r.edit(room('Closet', -4, 9, 0, 2, 2));
    standInRoom(r.d, r.keyOf('Closet'));
    await r.host.undo();
    for (let i = 0; i < 40 && r.moves.standsIn; i++) await new Promise((done) => setTimeout(done, 5));
    expect(r.moves.standsIn).toBe(false);
    expect(r.viewport.orbit).toBe(before);
    r.close();
  });

  it('any other move of the camera ends it there, and nothing of it is left', async () => {
    const r = await standRig(page, SHIP);
    standInRoom(r.d, r.keyOf('Bridge'));
    const theirs = { ...r.viewport.orbit, distance: 40 };
    r.viewport.orbit = theirs;
    r.draw();
    expect([r.moves.standsIn, r.hidden.size]).toEqual([false, 0]);
    expect(r.viewport.orbit).toBe(theirs);
    r.close();
  });
});
