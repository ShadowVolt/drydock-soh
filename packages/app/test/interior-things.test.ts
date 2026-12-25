// SPDX-License-Identifier: MIT
// Things in rooms (renderer/interior/things): what a dragged piece catches on, which surface is under the pointer in rooms of every kind, and Furnish's shelf.
import * as api from '@drydock-soh/core/api';
import * as THREE from 'three';
import { describe, expect, it, vi } from 'vitest';
import { FURNISH_BUTTONS } from '../src/renderer/interior/shelf-furnish';
import type { InteriorDeps } from '../src/renderer/interior/deps';
import type { Aimed } from '../src/renderer/interior/room-aim';
import { landingAt, upIn } from '../src/renderer/interior/things/at-pointer';
import { useAt } from '../src/renderer/interior/things/attach-tool';
import { catches } from '../src/renderer/interior/things/neighbors';
import { boxIn, surfaceFrame } from '../src/renderer/interior/things/snug';
import { wholeAt } from '../src/renderer/interior/things/whole';
import { bareHit, sidesFrom } from '../src/renderer/view/room-surfaces';
import { ShipScene } from '../src/renderer/view/ship-scene';
import { TEXT } from '../src/shared/text';

const FLAT = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4;
const box = (x: number, y: number, w = 2, l = 2, z = 0): api.Box => ({ min: [x, y, z], max: [x + w, y + l, z + 3] });
const others = (...l: api.Box[]) => l.map((b, id) => ({ id, box: b }));

describe('a dragged piece catches', () => {
  it('back to back, and flush with the side beside it', () => {
    const c = catches(box(2.1, 0.15), others(box(0, 0)), FLAT, 0.3)!;
    expect(c.by.map((x) => Number(x.toFixed(6)))).toEqual([-0.1, -0.15, 0]);
    expect(c.how).toEqual(['back', 'flush']);
    expect(c.lines.length).toBe(2);
  });
  it('on a middle', () => {
    const c = catches(box(1.1, 6), others(box(0, 0, 4, 2)), FLAT, 0.2)!;
    expect([c.by[0], c.how]).toEqual([expect.closeTo(-0.1, 6), ['middle']]);
  });
  it('on the gap that two have between them', () => {
    const c = catches(box(10.1, 0.5), others(box(0, 0, 2, 3), box(5, 0, 2, 3)), FLAT, 0.2)!;
    expect(c.by[0]).toBeCloseTo(-0.1, 6);
    expect(c.how).toContain('gap');
  });
  it('on nothing that is far, or stands at another height', () => {
    expect(catches(box(3, 30), others(box(0, 0)), FLAT, 0.2)).toBeNull();
    expect(catches(box(2.1, 0), others(box(0, 0, 2, 2, 8)), FLAT, 0.2)).toBeNull();
  });
  it('in the axes of a wall as on a floor', () => {
    // z out along +x: what is x and y there goes along the ship's y and z.
    const wall = [0, 0, 1, 7, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1] as unknown as api.Mat4;
    expect(catches(box(2.1, 0), others(box(0, 0)), wall, 0.3)!.by.map((x) => Number(x.toFixed(6)))).toEqual([0, -0.1, 0]);
  });
});

/** A ship with one bare room, seen by a ray. */
function ship(make: api.Edit): { d: InteriorDeps; look(from: api.Vec3, way: api.Vec3): ReturnType<typeof landingAt>; room: string; doc: api.DesignDocument } {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
  doc.apply(api.commandOf(make));
  const scene = new ShipScene({ sources: () => new Map(), request: () => undefined } as never);
  let ray = new THREE.Ray();
  const [room] = Object.keys(doc.companion.rooms!.rooms);
  const parts = new Set(doc.design.parts.map((p) => p.id));
  const d = { host: () => doc, state: { view: { rooms: [] }, row: () => null }, ctx: { view: { scene, viewport: { ray: () => ray }, shown: { snapSkip: () => parts } } } } as unknown as InteriorDeps;
  sidesFrom((key) => api.roomSides(doc.companion, key));
  return { d, room: room!, doc, look: (from, way) => ((ray = new THREE.Ray(new THREE.Vector3(...from), new THREE.Vector3(...way).normalize())), under(d, doc, ray)) };
}
/** surfaceHit takes the record of the open tab, which there is none of here: the bare surface is handed on as it would be. */
function under(d: InteriorDeps, doc: api.DesignDocument, ray: THREE.Ray): ReturnType<typeof landingAt> {
  held = () => bareHit(doc.companion.rooms, ray);
  return landingAt(d, [0, 0]);
}
let held: (ray?: THREE.Ray) => ReturnType<typeof bareHit> = () => null;
vi.mock('../src/renderer/view/landing', async (real) => ({ ...(await real<object>()), surfaceHit: (_scene: unknown, ray: THREE.Ray) => held(ray) }));

const BARE = { floor: 'none', walls: 'none', ceiling: 'none' } as const;
const DOWN = { kind: 'line', at: [0, 0, 0], along: [0, 0, 1], to: 'out' } as const;
const dotOf = (a: readonly number[], b: readonly number[]): number => a.reduce((n, x, i) => n + x * b[i]!, 0);
const near = (a: api.Vec3, b: readonly number[]): void => a.forEach((x, i) => expect(x).toBeCloseTo(b[i]!, 1));

describe('under the pointer', () => {
  it('a floor, a wall and a ceiling of a room of pieces', () => {
    const s = ship(api.makeRoom({ starter: 'box', size: [20, 20, 10] }, { surfaces: BARE }));
    expect(s.look([0, 0, 5], [0, 0, -1])).toMatchObject({ on: 'floor', room: s.room, object: null });
    expect(s.look([0, 0, 5], [1, 0, 0])!.on).toBe('wall');
    expect(s.look([0, 0, 5], [0, 0, 1])!.on).toBe('ceiling');
  });
  it('a floor that slopes is one, with the up of the room', () => {
    const l = ship(api.addCorridor({ run: { start: [0, 0, 0], legs: [{ id: 'l1', to: [40, 0, 10] }], closed: false, width: 8, height: 9 } } as never)).doc;
    const [key, r] = Object.entries(l.companion.rooms!.rooms)[0]!;
    l.apply(api.commandOf(api.setRoom(key, { surfaces: BARE })));
    expect(r).toBeDefined();
    const hit = bareHit(l.companion.rooms, new THREE.Ray(new THREE.Vector3(20, 0, 9), new THREE.Vector3(0, 0, -1)))!;
    expect(hit.side).toBe('floor');
    near(api.upAt(l.design, l.companion, key, hit.point), [0, 0, 1]);
  });
  it('the rim of a ring is its floor all the way round', () => {
    const s = ship(api.makeRoom(
      { seen: { kind: 'run', run: { start: [40, 0, 0], legs: [{ id: 'l1', to: [-40, 0, 0], bulge: 1 }, { id: 'l2', to: [40, 0, 0], bulge: 1 }], closed: true, width: 12, height: 10, down: DOWN } } },
      { surfaces: BARE, gravity: [{ mode: 'on', down: DOWN, middle: 'nobody', pieces: null }] },
    ));
    for (const deg of [8, 95, 187, 301]) {
      const out: api.Vec3 = [Math.cos((deg * Math.PI) / 180), Math.sin((deg * Math.PI) / 180), 0];
      const from: api.Vec3 = [out[0] * 36, out[1] * 36, 0];
      const l = s.look(from, out)!;
      expect(l.on, String(deg)).toBe('floor');
      // One down for every 15 degrees: never more than half of that off.
      expect(-(l.up[0] * out[0] + l.up[1] * out[1])).toBeGreaterThan(Math.cos((8 * Math.PI) / 180));
      expect(s.look(from, [-out[0], -out[1], 0])!.on).toBe('ceiling');
      expect(s.look(from, [0, 0, 1])!.on).toBe('wall');
    }
  });
  it('a ball is floor all round, its up toward the middle', () => {
    const s = ship(api.makeRoom({ starter: 'ball', size: [60, 60, 60] }, { surfaces: BARE }));
    for (const way of [[0, 0, -1], [0.6, 0, -0.8], [0, 1, 0], [-0.6, 0, 0.8], [0, 0, 1]] as const) {
      const l = s.look([0, 0, 30], way)!;
      expect(l.on, String(way)).toBe('floor');
      expect(-dotOf(l.up, way), String(way)).toBeGreaterThan(Math.cos((15 * Math.PI) / 180));
    }
  });
  it('a room that is a body has a floor, walls and a ceiling', () => {
    const s = ship(api.makeRoom({ starter: 'box', size: [20, 20, 10] }, { surfaces: BARE }));
    s.doc.apply(api.commandOf(api.roomToBody(s.room)));
    expect(s.look([0, 0, 5], [0, 0, -1])).toMatchObject({ on: 'floor', room: s.room, object: null });
    expect(s.look([0, 0, 5], [1, 0, 0])!.on).toBe('wall');
    expect(s.look([0, 0, 5], [0, 0, 1])!.on).toBe('ceiling');
  });
  it('a ledge is a floor of its own, and its front is a wall', () => {
    const piece = (id: string, x: number, z: number): api.Piece => ({ id, outline: ([[x, 0], [x + 10, 0], [x + 10, 12], [x, 12]] as const).map((at) => ({ at })), floor: { z, x: 0, y: 0 }, ceiling: { z: 14, x: 0, y: 0 } });
    const s = ship(api.makeRoom({ seen: { kind: 'pieces', pieces: [piece('p1', 0, 0), piece('p2', 10, 5)] } }, { surfaces: BARE }));
    const [low, high] = [s.look([5, 6, 10], [0, 0, -1])!, s.look([15, 6, 10], [0, 0, -1])!];
    expect([low.on, high.on]).toEqual(['floor', 'floor']);
    near(low.at, [5, 6, 0]);
    near(high.at, [15, 6, 5]);
    const front = s.look([5, 6, 2], [1, 0, 0])!;
    expect(front.on).toBe('wall');
    expect(front.at[0]).toBeCloseTo(10, 3);
    // Over it the room goes on to its far wall.
    expect(s.look([5, 6, 9], [1, 0, 0])!.at[0]).toBeCloseTo(20, 3);
  });
  it('a room from a model is met where the model is drawn, and is no object in itself', () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
    doc.apply(api.commandOf(api.addPartOfType('Mesh', { faces: api.box([-10, -10, -1], [10, 10, 0]) })));
    const model = doc.design.parts.at(-1)!.id;
    doc.apply(api.commandOf(api.makeRoom({ seen: { kind: 'parts', ids: [model] } }, { name: 'Den' })));
    doc.apply(api.commandOf(api.addPartOfType('Mesh', { faces: api.box([2, 2, 0], [4, 4, 3]) })));
    const table = doc.design.parts.at(-1)!.id;
    const [room] = Object.keys(doc.companion.rooms!.rooms) as [string];
    const rooms = [{ id: room, own: [model], contents: [table] }];
    const d = { host: () => doc, state: { view: { rooms }, row: () => rooms[0] }, ctx: { view: { scene: null, viewport: { ray: () => null }, shown: { snapSkip: () => [] } } } } as unknown as InteriorDeps;
    const at = (part: number, point: api.Vec3): ReturnType<typeof landingAt> => {
      held = () => ({ part, point, normal: [0, 0, 1], face: 0, distance: 5 }) as never;
      return landingAt(d, [0, 0]);
    };
    expect(at(model, [0, 0, 0])).toMatchObject({ on: 'floor', room, object: null, up: [0, 0, 1], surface: { part: model, face: 0 } });
    expect(at(table, [3, 3, 3])).toMatchObject({ on: 'thing', room, object: table });
  });
  it('asks the core for the up of a place once, and again after a step', () => {
    const s = ship(api.makeRoom({ starter: 'box', size: [20, 20, 10] }, { surfaces: BARE }));
    const up = upIn(s.d, s.room, [1, 2, 0], [0, 0, 1]);
    expect(upIn(s.d, s.room, [1, 2, 0], [0, 0, 1])).toBe(up);
    s.doc.apply(api.commandOf(api.moveRooms([s.room], api.multiply(api.translation([0, 0, 10]), api.rotation([1, 0, 0], 180)))));
    near(upIn(s.d, s.room, [1, -2, 10], [0, 0, -1]), [0, 0, -1]);
  });
});

describe('what goes there whole', () => {
  const door = { bounds: { min: [-2, -0.25, 0], max: [2, 0.25, 7] } } as unknown as api.PropListing;
  const to = (m: api.Mat4, p: api.Vec3): api.Vec3 => [0, 1, 2].map((k) => m[4 * k]! * p[0] + m[4 * k + 1]! * p[1] + m[4 * k + 2]! * p[2] + m[4 * k + 3]!) as unknown as api.Vec3;
  const box10 = (): ReturnType<typeof ship> => ship(api.makeRoom({ starter: 'box', size: [20, 20, 10] }, { surfaces: BARE }));
  /** The bare surfaces are asked again for the floor under a wall, by the ray that floorBelow sends. */
  const floorToo = (s: ReturnType<typeof ship>): void => void (held = (ray) => bareHit(s.doc.companion.rooms, ray!));

  it('a door goes into the wall that was clicked, on the floor under it, its front to the room', () => {
    const s = box10();
    const l = s.look([0, 3, 4], [1, 0, 0])!;
    floorToo(s);
    for (const [turn, out] of [[0, -1], [180, 1]] as const) {
      const m = wholeAt(s.d, l, door, [0, 1, 0], turn);
      near(to(m, [0, 0, 0]), [10, 3, 0]);
      near(to(m, [0, 0, 7]), [10, 3, 7]);
      near(to(m, [0, 1, 0]), [10 + out, 3, 0]);
    }
  });
  it('a room stands on the floor, turned as far as it was', () => {
    const s = box10();
    const l = s.look([4, 3, 5], [0, 0, -1])!;
    const m = wholeAt(s.d, l, { bounds: { min: [2, 2, 1], max: [6, 4, 9] } } as never, null, 90);
    // The middle of the bottom of its box is where the click was.
    near(to(m, [4, 3, 1]), [4, 3, 0]);
    near(to(m, [5, 3, 1]), [4, 4, 0]);
  });
});

describe('where a use goes', () => {
  const P = api.PART_TYPES;
  const on = (more: Partial<Aimed>): Aimed => ({ room: 'room-1', point: [0, 0, 0], normal: [0, 0, 1], up: [0, 0, 1], toward: [0, -1, 0], object: null, ...more });
  it('a screen hangs under a ceiling, upright by the up there', () => {
    const m = useAt(P.StatusAlert, on({ point: [3, 0, 10], normal: [0, 0, -1] }))!;
    expect(m[11]).toBeLessThan(10);
    expect([m[1], m[5], m[9]]).toEqual([0, 0, 1]);
  });
  it('a berth clicked on a wall goes to the floor under it, and nowhere without one', () => {
    expect(useAt(P.BerthCrew, on({ point: [5, 0, 4], normal: [-1, 0, 0], floor: { at: [4.5, 0, 0], up: [0, 0, 1] } }))![11]).toBeCloseTo(0.05, 6);
    expect(useAt(P.BerthCrew, on({ normal: [-1, 0, 0] }))).toBeNull();
  });
});

it('the axes of a surface have z out of it, and a box is taken in them', () => {
  const d = { host: () => ({ companion: {} }) } as unknown as InteriorDeps;
  const f = surfaceFrame(d, { room: null, on: 'wall', at: [7, 2, 3], normal: [1, 0, 0], up: [0, 0, 1] });
  expect([f[2], f[6], f[10]]).toEqual([1, 0, 0]);
  expect([f[1], f[5], f[9]]).toEqual([0, 0, 1]);
  expect(boxIn(f, [7, 0, 0, 9, 1, 4])!.max[2]).toBeCloseTo(2, 9);
});

describe("Furnish's shelf", () => {
  it('has the seven buttons, each with its kinds and each kind once', () => {
    expect(FURNISH_BUTTONS.map((b) => b.word)).toEqual(Object.values(TEXT.interior.things.buttons));
    for (const b of FURNISH_BUTTONS) {
      const ids = b.kinds({} as InteriorDeps).map((k) => k.id);
      expect(ids.length, b.id).toBeGreaterThan(0);
      expect(new Set(ids).size, b.id).toBe(ids.length);
    }
  });
});
