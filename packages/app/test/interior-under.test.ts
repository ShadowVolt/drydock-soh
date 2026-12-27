// SPDX-License-Identifier: MIT
// What of a room is under the pointer (renderer/interior/hands/under.ts), over a drawn room, a real camera and the real core.
import { describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { roomsAlong, under } from '../src/renderer/interior/hands/under';
import { RoomPick } from '../src/renderer/interior/room-pick';
import { glassOf } from '../src/renderer/interior/look/glass-hull';
import { linedUp } from '../src/renderer/interior/hands/wall-line';
import { extent, outlineOf } from '../src/renderer/interior/hands/rooms-place';
import { floorOutside } from '../src/worker/interior/rooms';
import { drawnRooms } from './helpers/drawn-rooms';

vi.mock('../src/renderer/interior/app-settings', () => ({ appSettings: async () => ({}), settingsSoFar: () => null, hallwayEnds: () => ({}) }));

function room(): { design: api.Design; companion: api.Companion } {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
  doc.apply(api.commandOf(api.makeRoom({ starter: 'box', size: [16, 12, 9] }, { name: 'Room' })) as never);
  return { design: doc.design as unknown as api.Design, companion: doc.companion as unknown as api.Companion };
}

describe('a room that is small on the screen', () => {
  // Straight down on it from so high that its 12 ft are about so many pixels.
  for (const [px, high] of [[400, 23], [30, 312], [20, 468]] as const) {
    it(`at ${px} pixels is still taken by its floor in the middle, and by an edge at its side where that is long enough to be offered`, () => {
      const { d, project } = drawnRooms(room(), [0, -0.01, high], [0, 0, 0]);
      const [a, b] = [project([-8, 0, 0]), project([8, 0, 0])];
      const at = (t: number): api.Held | undefined => under(d, [a[0] + (b[0] - a[0]) * t, a[1]], null)?.grab?.held;
      expect([0.35, 0.5, 0.65].map(at)).toEqual(['floor', 'floor', 'floor']);
      // The core offers no edge of a wall that is less than twice as high as an edge reaches.
      if (px === 20) return expect(at(1 - 1 / (b[0] - a[0]))).toBe('floor');
      expect(at(1 - 1 / (b[0] - a[0]))).toBe('edge');
      // What the pointer was on before is kept only as near.
      const edge = under(d, [b[0] - 1, b[1]], null)!.grab;
      expect(under(d, [(a[0] + b[0]) / 2, a[1]], edge)?.grab?.held).toBe('floor');
    });
  }
});

describe('a long wall seen from far off', () => {
  it('is offered with a longer stretch, where 8 ft of it are too small to be taken', () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
    doc.apply(api.commandOf(api.makeRoom({ starter: 'box', size: [30, 200, 9] }, { name: 'Long' })) as never);
    const ship = { design: doc.design as unknown as api.Design, companion: doc.companion as unknown as api.Companion };
    // So far off that 8 ft are a few pixels, and the wall of 200 ft is many.
    const { d, project } = drawnRooms(ship, [800, 0, 500], [0, 0, 0]);
    expect(Math.hypot(...[0, 1].map((i) => project([-15, 4, 4])[i]! - project([-15, -4, 4])[i]!))).toBeLessThan(14);
    const grab = under(d, project([-15, 0, 4]), null)!.grab!;
    expect(grab.held).toBe('wall');
    expect(grab.stretch[1] - grab.stretch[0]).toBeGreaterThan(20);
  });
});

/** A hull box, and the room that is all of its inside. */
function pod(): { design: api.Design; companion: api.Companion } {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
  doc.apply(api.commandOf(api.addPartOfType('Hull', { faces: api.box([-20, -20, 0], [20, 20, 20]) })) as never);
  doc.apply(api.commandOf(api.makeRoom({ inside: doc.design.parts[0]!.id }, { name: 'Pod' })) as never);
  return { design: doc.design as unknown as api.Design, companion: doc.companion as unknown as api.Companion };
}

describe('a room made of a hull part', () => {
  it('has its wall taken from inside the part, and not lined up with a middle', () => {
    const { d, project } = drawnRooms(pod(), [-5, 0, 8], [20, 0, 8]);
    const px = project([20, 3, 6]);
    const got = under(d, px, null)!;
    expect(got.grab).toMatchObject({ held: 'wall', of: 'hull' });
    expect(got.at[0]).toBeCloseTo(20, 3);
    expect(linedUp(d, got.grab!, px, false)).toBeNull();
  });

  it('is drawn by the space where people can be, which reaches nearly to the hull all round', () => {
    const { d } = drawnRooms(pod(), [-80, 0, 8], [0, 0, 8]);
    const [id] = Object.keys(d.host().companion.rooms!.rooms);
    const { min, max } = extent(outlineOf(d, id!).flat());
    for (const [i, [least, most]] of ([[-20, 20], [-20, 20], [0, 20]] as const).entries()) {
      expect(min[i]!).toBeGreaterThanOrEqual(least);
      expect(min[i]! - least).toBeLessThan(3);
      expect(max[i]!).toBeLessThanOrEqual(most);
      expect(most - max[i]!).toBeLessThan(3);
    }
  });

  it('is not taken through the hull that one sees from outside', () => {
    const { d, project } = drawnRooms(pod(), [-80, 0, 8], [0, 0, 8]);
    expect(under(d, project([-20, 3, 6]), null)).toBeNull();
  });
});

describe('a platform', () => {
  it('is drawn by its floor, and is outside the hull only where its floor is', () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
    const make = (e: api.Edit): void => void doc.apply(api.commandOf(e) as never);
    // A ball: over a platform low in it the hull closes in again long before the ceiling.
    make(api.addPartOfType('Hull', { faces: api.sphere([0, 0, 0], 30, 24, 12) }));
    make(api.makeRoom({ inside: doc.design.parts[0]!.id }, { name: 'Tank' }));
    make(api.makeRoom({ starter: 'box', size: [30, 30, 8], frame: api.translation([0, 0, 0]) }, { name: 'Deck', platform: { in: 'room-1' } }));
    const ship = { design: doc.design as unknown as api.Design, companion: doc.companion as unknown as api.Companion };
    const [deck, r] = Object.entries(ship.companion.rooms!.rooms).find(([, x]) => x.name === 'Deck')!;
    const { d } = drawnRooms(ship, [-80, 0, 8], [0, 0, 8]);
    const lines = outlineOf(d, deck);
    expect(lines.length).toBe(1);
    for (const p of lines.flat()) expect(p[2]).toBeCloseTo(0, 6);
    const out = (...at: number[]) => ({ room: deck, outsideHull: Float64Array.from(at), lowestFt: null, overlaps: [], edges: { key: [], holds: new Uint8Array(), by: new Int32Array(), ends: new Float64Array() } });
    expect([...floorOutside(out(15, 15, 0, 15, 15, 20), r).outsideHull]).toEqual([15, 15, 0]);
    const whole = { ...r, extra: { ...r.extra, platform: { ...(r.extra!.platform as api.PlatformMark), whole: true } } } as api.RoomRecord;
    expect([...floorOutside(out(15, 15, 0, 15, 15, 20), whole).outsideHull]).toEqual([]);
    const tank = Object.values(ship.companion.rooms!.rooms).find((x) => x.name === 'Tank')!;
    expect([...floorOutside(out(15, 15, 20), tank).outsideHull]).toEqual([15, 15, 20]);
  });
});

describe('in Crew, where rooms are glass', () => {
  /** The pod with a box of a room in it, whose walls are drawn, and a platform. */
  function crowded(): ReturnType<typeof pod> {
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
    const make = (e: api.Edit): void => void doc.apply(api.commandOf(e) as never);
    make(api.addPartOfType('Hull', { faces: api.box([-20, -20, 0], [20, 20, 20]) }));
    make(api.makeRoom({ inside: doc.design.parts[0]!.id }, { name: 'Pod' }));
    make(api.addPartOfType('Hull', { faces: api.box([-20, 30, 0], [20, 60, 20]) }));
    make(api.makeRoom({ starter: 'box', size: [16, 12, 9], frame: api.translation([0, 45, 4]) }, { name: 'Cabin' }));
    return { design: doc.design as unknown as api.Design, companion: doc.companion as unknown as api.Companion };
  }
  it('a click picks the room one looks into, drawn or the inside of a hull part, and the next one the room behind', () => {
    const ship = crowded();
    const { d, rooms } = drawnRooms(ship, [0, -90, 12], [0, 45, 8]);
    const [pod, cabin] = rooms.map((r) => r.id);
    const picked: (readonly string[])[] = [];
    Object.assign(d.state, { gameParts: false, pickRooms: (ids: readonly string[]) => picked.push(ids) });
    Object.assign(d.ctx, { jobs: { interior: { now: 'crew' } } });
    const g = glassOf(ship.design, ship.companion, rooms.map((r) => ({ ...r, key: r.id, parts: ship.companion.rooms!.rooms[r.id]!.parts.flatMap((p) => (p.job === 'walked' && p.part !== null ? [p.part] : [])), contents: r.own })), () => [], new Set(), { hull: true, walls: true });
    d.ctx.view.scene.setGlass(g.faces, g.through, 'rooms');
    const middle: [number, number] = [800, 450];
    expect(roomsAlong(d, middle).map((x) => x.room)).toEqual([pod, cabin]);
    const pick = new RoomPick(d);
    for (let i = 0; i < 2; i++) expect(pick.pick(middle, { ctrl: false, shift: false })).toBe(true);
    expect(picked).toEqual([[pod], [cabin]]);
    // Beside the ship there is none.
    expect(pick.pick([20, 20], { ctrl: false, shift: false })).toBe(false);
  });
});
