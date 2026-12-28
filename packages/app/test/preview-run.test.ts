// SPDX-License-Identifier: MIT
// What Preview tells of a run, by the core's ops alone: a ship that isn't finished can be walked and says what it lacks, and nothing is said over
// and over. How a person moves is compared with the game elsewhere (rust: preview/recording.rs).
import { describe, expect, it } from 'vitest';
import { Between } from '../src/renderer/preview/between';
import { driftedShield } from '../src/renderer/preview/stations-view';
import { TURN_PER_PX } from '../src/renderer/preview/wishes';
import type { PreviewEntry } from '../src/shared/preview-protocol';
import { coreCalls, PreviewRunner } from '../src/worker/preview-runner';
import { buildingFile } from '../../../tools/test/designs';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../src/shared/text';
import { op, PREVIEW_HELD as H, questions, type PreviewBody, type PreviewDoes, type PreviewEntered, type PreviewFrame, type PreviewSaid, type PreviewSetting } from '@drydock-soh/core-rs';

const HULL = api.addPartOfType('Hull', { faces: api.box([-2, -2, -2], [44, 18, 14]) });

/** Two rooms side by side with a door between, 20 ft along x each. */
function twoRooms(...more: readonly api.Edit[]): api.Design {
  const d = api.applyEdits(api.newDesign('spacecraft', 'Walk'), [
    ...more,
    api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Bridge' }),
    api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Hold' }),
  ]).design;
  const room = (g: string): number => d.parts.find((p) => api.partTypeName(p.type) === 'Room' && p.header.group === g)!.id;
  return api.applyEdits(d, [api.addDoorBetween(room('Bridge'), room('Hold'), { center: [20.75, 8, 4] })]).design;
}

/** One who begins in the Bridge, looking along x to the door. */
class Walk {
  readonly entered: PreviewEntered;
  frame: PreviewFrame;
  said: PreviewSaid[];
  constructor(d: api.Design | { readonly design: api.Design; readonly companion: api.Companion }, setting: PreviewSetting, from: Partial<PreviewEntry> = {}) {
    this.entered = op('preview.enter', { on: d as never, choices: { setting, powerOn: false, view: 'first', body: null, keys: 'classic', starlight: null }, eye: [6, 8, 6], toward: [1, 0, 0], lookedAt: null, aboard: false, ...from });
    this.frame = this.entered.frame;
    this.said = [...this.frame.said];
  }
  go(ticks: number, held = 0, does: readonly PreviewDoes[] = []): this {
    for (let i = 0; i < ticks; i++) this.take(op('preview.step', { run: this.entered.run, held: new Uint32Array([held]), turn: new Int32Array(1), look: new Int32Array(1), does: i ? [] : does }));
    return this;
  }
  choose(setting: PreviewSetting, body: PreviewBody = null, starlight: number | null = null): this {
    this.take(op('preview.choose', { run: this.entered.run, choices: { setting, powerOn: false, view: 'first', body, keys: 'classic', starlight } }));
    return this;
  }
  private take(f: PreviewFrame): void {
    this.frame = f;
    this.said.push(...f.said);
  }
  get x(): number {
    return this.frame.body[3]!;
  }
  times(kind: PreviewSaid['kind']): number {
    return this.said.filter((s) => s.kind === kind).length;
  }
}

it('the user\'s own character stands where the default human did, with its eyes where the game has them', () => {
  const w = new Walk(twoRooms(HULL), 'space').choose('ground').go(50);
  const eye = (): number => w.frame.camera[11]!;
  const [x, high] = [w.x, eye()];
  // The default human with the overall size 4 in place of 8, as a .chr file has it (core-rs, preview/character.rs).
  w.choose('ground', '110100000018650d8092801071168277586a54260582a254c272561414000100');
  // All of a body goes with its size, .505703 to .68688 (figure.rs SIZES): the eyes are 5.6092 ft over the feet in the suit, and 4.1297.
  expect(high - eye()).toBeCloseTo(1.4795, 3);
  w.go(50);
  expect([w.x, high - eye()]).toEqual([expect.closeTo(x, 6), expect.closeTo(1.4795, 3)]);
  expect(w.choose('ground').go(50).frame.camera[11]).toBeCloseTo(high, 6);
});

it("a seat is offered at a helm, and not at the designer's station or a game table, which can't be used here", () => {
  // `facing` is the way the operator looks, 2.33 ft behind the screen: here where the body stands. A table is a face lying flat, with a seat 4 ft along each way.
  const at = (type: 'StationHelm' | 'StationDesigner' | 'GameTable'): Walk =>
    new Walk(twoRooms(HULL, api.addPartOfType(type, type === 'GameTable' ? { at: [10, 12, 2], facing: [1, 0, 0] } : { at: [8.33, 8, 3.5], facing: [1, 0, 0] }, {}, { group: 'Bridge' })), 'ground').go(50);
  /** Whether the seat is offered, and how often E there says that it can't be used: both are in reach all the same. */
  const asked = (w: Walk): [boolean, number] => [w.frame.prompts.some((p) => p.kind === 'station'), w.go(1, 0, [{ kind: 'use' }]).times('stationNotYet')];
  expect([asked(at('StationHelm')), asked(at('StationDesigner')), asked(at('GameTable'))]).toEqual([[true, 0], [false, 1], [false, 1]]);
});

describe('where one begins, by where the view is', () => {
  /** The near plane's 1.5 ft less how thick the default human's head is. */
  const BEFORE_CAMERA = 1.5 - 0.43165;
  /** The camera of a frame: where it is, the eye before it, and the way it looks. */
  const seen = ({ camera: c }: PreviewFrame): { eye: number[]; way: number[] } => {
    const way = [-c[2]!, -c[6]!, -c[10]!];
    return { eye: [c[3]!, c[7]!, c[11]!].map((v, k) => v + way[k]! * BEFORE_CAMERA), way };
  };
  const close = (v: readonly number[], digits = 3): unknown[] => v.map((x) => expect.closeTo(x, digits));
  const unit = (v: readonly number[]): number[] => v.map((x) => x / Math.hypot(...v));
  const ship = twoRooms(HULL);

  it('outside in space: at the very place, looking the same way, steeply too, and still', () => {
    for (const toward of [[1, 0, 0], [0.5, 0.3, -2], [0.0001, -0.001, -1]] as const) {
      const eye = [-30, -10, 60] as const;
      const w = new Walk(ship, 'space', { eye, toward });
      expect([w.entered.began, w.frame.parent, w.frame.room]).toEqual(['outside', 'world', null]);
      expect(seen(w.frame)).toEqual({ eye: close(eye), way: close(unit(toward)) });
      w.go(200);
      expect(seen(w.frame)).toEqual({ eye: close(eye), way: close(unit(toward)) });
      expect(w.said).toEqual([]);
    }
  });

  it('outside under water: there too, afloat', () => {
    const w = new Walk(ship, 'water', { eye: [-30, 8, 6], toward: [1, 0, -0.4] });
    expect([w.entered.began, w.frame.pose]).toEqual(['outside', 'treadWater']);
    expect(seen(w.frame)).toEqual({ eye: close([-30, 8, 6]), way: close(unit([1, 0, -0.4])) });
    expect(seen(w.go(200).frame).eye).toEqual(close([-30, 8, 6], 1));
  });

  it('outside on the ground: on the ground below, or on the hull where that is below', () => {
    const w = new Walk(ship, 'ground', { eye: [-30, 8, 60], toward: [1, 0, -1] });
    expect([w.entered.began, w.frame.parent]).toEqual(['outside', 'world']);
    // The ground is at the hull's lowest point, -2; the eyes are 5.61 ft over the feet, less what the tilt of the head takes.
    const { eye } = seen(w.frame);
    // Looking half down, the head is a little ahead of the body.
    expect(Math.abs(eye[0]! + 30)).toBeLessThan(1);
    expect(eye[2]).toBeGreaterThan(-2 + 4.8);
    expect(eye[2]).toBeLessThan(-2 + 5.7);
    const stood = w.go(100).frame.body[11]!;
    expect(w.go(100).frame.body[11]).toBeCloseTo(stood, 6);
    expect(seen(new Walk(ship, 'ground', { eye: [10, 8, 60], toward: [1, 0, -1] }).go(100).frame).eye[2]).toBeGreaterThan(14 + 4.7);
  });

  it('right at the hull with no room for the body: a little back from it', () => {
    // Looking down from half a foot over the hull's roof, with the feet toward it.
    const w = new Walk(ship, 'space', { eye: [10, 8, 14.5], toward: [1, 0, -0.2] });
    expect(w.entered.began).toBe('outside');
    expect(seen(w.frame).eye[2]).toBeGreaterThan(14.5);
  });

  it('in a room, in the hull with no room, in the air, and starting over: aboard', () => {
    expect(new Walk(ship, 'space').entered.began).toBe('here');
    expect(new Walk(ship, 'space', { eye: [20.75, 1, 1], toward: [0, 0, 1] }).entered.began).toBe('firstRoom');
    expect(new Walk(ship, 'air', { eye: [-30, 8, 6] }).entered.began).toBe('firstRoom');
    const again = new Walk(ship, 'space', { eye: [-30, 8, 6], aboard: true });
    expect([again.entered.began, again.frame.room]).toEqual(['firstRoom', 'Bridge']);
  });

  it('begun outside, one is aboard once the ship is in the air', () => {
    const w = new Walk(ship, 'space', { eye: [-30, 8, 6] }).choose('air');
    expect([w.frame.parent, w.frame.room, w.times('backAboard')]).toEqual(['ship', 'Bridge', 1]);
  });
});

describe('a ship with a hull and no room', () => {
  const bare = api.applyEdits(api.newDesign('spacecraft', 'Bare'), [HULL]).design;
  const from = { eye: [-30, 8, 6], toward: [1, 0, 0] } as const;

  it('kept in the air, or starting over there: begun outside in space, and told', () => {
    for (const aboard of [false, true]) {
      const w = new Walk(bare, 'air', { ...from, aboard });
      expect([w.entered.began, w.frame.setting, w.frame.parent]).toEqual(['outside', 'space', 'world']);
      expect(w.said).toContainEqual({ kind: 'noRoom', asked: 'air', now: 'space' });
    }
  });

  it('has no air to choose: the next setting comes, and nobody falls', () => {
    const w = new Walk(bare, 'ground', from).go(50).choose('air');
    expect([w.frame.setting, w.times('noRoom'), w.times('backAboard')]).toEqual(['water', 1, 0]);
  });
});

describe('landing gear, up and down', () => {
  // The hull reaches down to -2, the gear to -6.
  const ship = twoRooms(HULL, api.addLandingGear(api.box([18, 6, -6], [22, 10, -1])));
  const press: readonly PreviewDoes[] = [{ kind: 'gear' }];

  it('on the ground: a ship at rest keeps its height when its gear folds, as in the game, and one who stands beside it stays on the ground', () => {
    const w = new Walk(ship, 'ground', { eye: [-60, 8, 0] }).go(100);
    const feet = (): number => w.frame.body[11]! - w.frame.ground!;
    const stood = feet();
    expect([w.frame.parent, w.frame.gearDown, w.frame.ground, [...w.entered.frame.gearStates]]).toEqual(['world', true, -6, [0]]);
    w.go(20, 0, press);
    // Until a pilot touches the helm (core: preview/flight.rs `wakes`); this ship has none.
    expect([w.frame.gearDown, w.frame.ground]).toEqual([false, -6]);
    expect(feet()).toBeCloseTo(stood, 6);
    expect(w.go(100).frame.ground).toBe(-6);
    expect(feet()).toBeCloseTo(stood, 6);
    expect(w.go(1, 0, press).frame.ground).toBe(-6);
    expect(feet()).toBeCloseTo(stood, 6);
    expect(w.times('heldUp')).toBe(0);
  });

  it('nor does it come down on someone under it, so there is nothing to tell', () => {
    const tall = twoRooms(HULL, api.addLandingGear(api.box([18, 6, -14], [22, 10, -1])));
    const w = new Walk(tall, 'ground', { eye: [6, 8, -8] }).go(100);
    expect(w.frame.parent).toBe('world');
    expect([w.go(100, 0, press).frame.ground, w.times('heldUp')]).toEqual([-14, 0]);
  });

  it('in space it folds and nothing else changes; a ship without gear says so', () => {
    const w = new Walk(ship, 'space').go(1, 0, press);
    expect([[...w.frame.gearStates], w.frame.gearDown, w.frame.ground]).toEqual([[10], false, null]);
    expect(new Walk(twoRooms(HULL), 'space').go(1, 0, press).said).toContainEqual({ kind: 'gear', down: null });
  });
});

it('the stars of the place light the hull in space, and a sunlit room by their share, and nothing on the ground', () => {
  const d = twoRooms(HULL);
  const bridge = d.parts.find((p) => api.partTypeName(p.type) === 'Room' && p.header.group === 'Bridge')!.id;
  const hold = d.parts.find((p) => api.partTypeName(p.type) === 'Room' && p.header.group === 'Hold')!.id;
  const w = new Walk(api.applyEdits(d, [api.setPartSettings(bridge, { sunlit: true }), api.setPartSettings(hold, { sunlit: false })]).design, 'ground');
  /** The ambient light outside, in the sunlit Bridge and in the closed Hold; there is no power. */
  const lit = (): number[] => ['\u0001outside', 'Bridge', 'Hold'].map((n) => w.frame.rooms![w.entered.rooms.indexOf(n) * 4]!);
  const near = (outside: number): unknown[] => [outside, 8 / 256 + 0.85 * outside, 8 / 256].map((x) => expect.closeTo(x, 5));
  const ground = lit();
  // No place is known yet: the game's figure for a ship in no solar system. Then the place comes, and only the light changes.
  w.choose('space');
  expect(lit()).toEqual(near(0.2));
  w.choose('space', null, 0.098);
  expect(lit()).toEqual(near(0.098));
  expect(w.choose('space', null, 0.098).frame.rooms).toBeNull();
  w.choose('ground', null, 0.098);
  expect(lit()).toEqual(ground);
});

describe('a ship with rooms and no hull yet', () => {
  it('is in the air when it can stand on no ground, and says so', () => {
    const w = new Walk(twoRooms(), 'ground');
    expect([w.frame.setting, w.entered.noHull, w.entered.began, w.frame.room]).toEqual(['air', true, 'here', 'Bridge']);
    expect(w.said).toEqual(expect.arrayContaining([{ kind: 'noGround' }]));
    // Asked for again while it runs, too, and the run goes on.
    w.choose('space').choose('ground').go(10);
    expect([w.frame.setting, w.times('noGround')]).toEqual(['air', 2]);
  });

  it('holds them in its rooms: the walls stop them, and the open door lets them through', () => {
    const w = new Walk(twoRooms(), 'air');
    w.go(640, H.forward);
    expect(w.frame.room).toBe('Bridge');
    expect(w.x).toBeGreaterThan(15);
    w.go(100).go(1, 0, [{ kind: 'use' }]).go(960, H.forward);
    expect(w.frame.room).toBe('Hold');
    expect(w.x).toBeLessThan(41.5);
    expect(w.times('leftShip')).toBe(0);
    // The doorway's own space reaches into both rooms.
    expect(w.times('roomsOverlap')).toBe(0);
  });
});

describe('leaving the ship in the air', () => {
  const NO_TIE = { assoc_part: 0, assoc_state: 0 };
  const hullVoid = (from: api.Vec3, to: api.Vec3): api.Edit => api.addPartOfType('HullVoid', { faces: api.box(from, to) }, NO_TIE);
  const idOf = (d: api.Design): number => d.parts.find((p) => api.partTypeName(p.type) === 'HullVoid')!.id;

  it('one who walks through a Hull Void inside a room is let go of, told by which, and comes aboard again behind it', () => {
    const d = twoRooms(HULL, hullVoid([10, 1, -1], [13, 15, 11]));
    const w = new Walk(d, 'air').go(400, H.forward);
    expect(w.said.filter((s) => s.kind === 'leftShip')).toEqual([{ kind: 'leftShip', into: 'air', outsideHull: 'Bridge', hullVoid: idOf(d) }]);
    expect([w.times('backAboard'), w.frame.parent, w.frame.room]).toEqual([1, 'ship', 'Bridge']);
    expect(w.x).toBeGreaterThan(14);
  });

  it('one who steps out through an opening falls, and nobody puts them back', () => {
    // The walkable space goes out through the hull's side, and the ship's shape with it: to x 60, and the 2 ft the game adds round it.
    const d = api.applyEdits(api.newDesign('spacecraft', 'Ledge'), [HULL, api.addPartOfType('RoomVoid', { faces: api.box([0, 0, 0], [60, 16, 12]) }, {}, { group: 'Ledge' })]).design;
    const w = new Walk(d, 'air').go(1300, H.forward);
    expect([w.times('leftShip'), w.times('backAboard'), w.frame.parent, w.frame.setting]).toEqual([1, 0, 'world', 'air']);
    expect(w.said).toContainEqual({ kind: 'leftShip', into: 'air', outsideHull: null, hullVoid: null });
    const high = w.frame.body[11]!;
    expect(w.go(100).frame.body[11]!).toBeLessThan(high - 10);
  });
});

it("the shield's bubble drifts as the core has it, on the one ball that was asked for", () => {
  const on = { design: twoRooms(HULL), companion: api.EMPTY_COMPANION };
  const first = driftedShield(on, 0)!;
  for (const seconds of [0.033, 7.5, 700]) {
    const drifted = driftedShield(on, seconds)!;
    expect(drifted.offsets).toEqual(questions.gameShield(on, seconds)!.offsets);
    expect(drifted.position).toBe(first.position);
  }
});

describe('weightlessness is said as it begins', () => {
  it('in space with a life support of volume 0, once and for that reason, and never on the ground', () => {
    const w = new Walk(twoRooms(HULL), 'ground').go(480, H.forward);
    expect([w.frame.setting, w.entered.noHull, w.times('weightless')]).toEqual(['ground', false, 0]);
    w.choose('space').go(800, H.back);
    expect(w.said.filter((s) => ['weightless', 'lifeSupportEmpty', 'lifeSupportOut'].includes(s.kind))).toEqual([{ kind: 'lifeSupportEmpty' }]);
  });

  it('in a room whose gravity is set to none, which it names, once however often they come back', () => {
    const d = twoRooms(HULL);
    const hold = d.parts.find((p) => api.partTypeName(p.type) === 'RoomVoid' && p.header.group === 'Hold')!.id;
    const w = new Walk(api.applyEdits(d, [api.setPartSettings(hold, { gravity: 2 })]).design, 'ground');
    // In and out again before the door shuts by itself.
    w.go(160, H.forward).go(1, 0, [{ kind: 'use' }]).go(280, H.forward);
    expect(w.said.filter((s) => s.kind === 'weightless')).toEqual([{ kind: 'weightless', room: 'Hold' }]);
    w.go(380, H.back).go(20);
    expect(w.frame.room).toBe('Bridge');
    w.go(250, H.forward).go(1, 0, [{ kind: 'use' }]).go(280, H.forward);
    expect(w.frame.room).toBe('Hold');
    expect(w.times('weightless')).toBe(1);
  });
});

it('two rooms that overlap in several places are said to once', () => {
  // The Hold is an L of two voids, and both reach into the Bridge.
  const d = api.applyEdits(api.newDesign('spacecraft', 'Walk'), [
    HULL,
    api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Bridge' }),
    api.addRoom({ box: [[8, 0, 0], [13, 16, 12]] }, { name: 'Hold' }),
    api.addRoom({ box: [[14, 0, 0], [30, 16, 12]] }, { name: 'Hold' }),
  ]).design;
  const w = new Walk(d, 'ground');
  for (let i = 0; i < 4; i++) w.go(400, H.forward).go(400, H.back);
  expect(w.said.filter((s) => s.kind === 'roomsOverlap')).toEqual([{ kind: 'roomsOverlap', rooms: ['Bridge', 'Hold'] }]);
});

describe('a room void tied to a door or the gear', () => {
  const HOLD_TO = 36;
  /** The Bridge from x 0 to 20 and the Hold from `from` to 36, in either part order, with a shut door 18 ft past where they overlap, which the Hold is tied to. */
  function tied(from: number, order: readonly string[]): api.Design {
    const spans: Readonly<Record<string, readonly [number, number]>> = { Bridge: [0, 20], Hold: [from, HOLD_TO] };
    const d = api.applyEdits(api.newDesign('spacecraft', 'Walk'), [HULL, ...order.map((name) => api.addRoom({ box: [[spans[name]![0], 0, 0], [spans[name]![1], 16, 12]] }, { name })), api.addDoor(api.box([38, 5, 0], [38.5, 11, 8]))]).design;
    return api.applyEdits(d, [api.setPartSettings(voidOf(d, 'Hold'), { assoc_part: d.parts.find((p) => api.partTypeName(p.type) === 'Door')!.id })]).design;
  }
  const voidOf = (d: api.Design, group: string): number => d.parts.find((p) => api.partTypeName(p.type) === 'RoomVoid' && p.header.group === group)!.id;
  const overlaps = (w: Walk): string[][] => w.said.flatMap((s) => (s.kind === 'roomsOverlap' ? [[...s.rooms].sort()] : []));

  it.each([
    ['12 ft of it', 8, ['Bridge', 'Hold']],
    ['12 ft of it, the other way round', 8, ['Hold', 'Bridge']],
    // As deep as a doorway's space goes, but far from the door.
    ['the last of it', 15, ['Bridge', 'Hold']],
    ['the last of it, the other way round', 15, ['Hold', 'Bridge']],
  ] as const)('is said to overlap the room it stands in, though it is tied: %s', (_what, from, order) => {
    const w = new Walk(tied(from, order), 'ground');
    for (let i = 0; i < 160; i++) w.go(5, H.forward).go(10);
    expect(w.x).toBeGreaterThan(25);
    expect(overlaps(w)).toEqual([['Bridge', 'Hold']]);
  });

  it('is the way between two rooms where it reaches a little into them, at the gear as at a door', () => {
    const rooms = api.applyEdits(api.newDesign('spacecraft', 'Walk'), [
      HULL,
      api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Bridge' }),
      api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Hold' }),
      // Under the way between them, whose space goes 2 ft into where one walks in each.
      api.addLandingGear(api.box([20, 4, -1], [21.5, 12, 0])),
      api.addPartOfType('RoomVoid', { faces: api.box([16.4, 4, 0], [25.1, 12, 9]) }, {}, { group: 'Ramp' }),
    ]).design;
    const gear = rooms.parts.find((p) => api.partTypeName(p.type) === 'LandingGear')!.id;
    const w = new Walk(api.applyEdits(rooms, [api.setPartSettings(voidOf(rooms, 'Ramp'), { assoc_part: gear })]).design, 'ground');
    for (let i = 0; i < 200; i++) w.go(5, H.forward).go(10);
    expect(w.frame.room).toBe('Hold');
    expect(overlaps(w)).toEqual([]);
  });
});

describe('a hallway pulled from one room to another', () => {
  /** The Cockpit, 20 ft along x about 0, and the Quarters, about 50, with the hallway pulled out of the Cockpit's wall between them. */
  function joined(): api.DesignDocument {
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Walk') as never);
    const box = (name: string, x: number): api.Edit => api.makeRoom({ starter: 'box', size: [20, 20, 10], frame: [1, 0, 0, x, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] }, { name });
    for (const e of [api.addPartOfType('Hull', { faces: api.box([-30, -30, -6], [90, 30, 20]) }), box('Cockpit', 0), box('Quarters', 50)]) doc.apply(api.commandOf(e));
    const wall = api.roomGrab(doc.design as never, doc.companion as never, { at: [10, 0, 5], toward: [-1, 0, 0], nearFt: 0.5 })!;
    doc.apply(api.commandOf(api.pullRoom(wall, { by: [30, 0, 0] })));
    return doc;
  }
  const on = (doc: api.DesignDocument): { design: api.Design; companion: api.Companion } => ({ design: doc.design, companion: doc.companion }) as never;
  /** The rooms one goes through from the Cockpit to the Quarters and back, slowly enough to be asked about in each doorway. */
  function through(w: Walk): (string | null)[] {
    const rooms: (string | null)[] = [w.frame.room];
    const go = (held: number): void => {
      for (let i = 0; i < 400; i++) {
        w.go(5, held).go(10);
        if (w.frame.room !== rooms.at(-1)) rooms.push(w.frame.room);
      }
    };
    go(H.forward);
    go(H.back);
    return rooms;
  }
  const FROM = { eye: [0, 0, 5], toward: [1, 0, 0] } as const;

  it('is walked through both ways, and its doorways are no rooms that overlap', () => {
    const w = new Walk(on(joined()), 'ground', FROM);
    expect(through(w)).toEqual(['Cockpit', 'Hallway', 'Quarters', 'Hallway', 'Cockpit']);
    expect(w.said.filter((s) => s.kind === 'roomsOverlap')).toEqual([]);
  });

  it('is said to overlap a room it is joined to where that one stands in it, further than the doorway goes', () => {
    const doc = joined();
    const quarters = doc.design.parts.find((p) => api.partTypeName(p.type) === 'RoomVoid' && p.header.group === 'Quarters')!.id;
    doc.apply(api.commandOf(api.transformParts([quarters], [1, 0, 0, -8, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1])));
    const w = new Walk(on(doc), 'ground', FROM);
    through(w);
    expect(w.said.filter((s) => s.kind === 'roomsOverlap').map((s) => [...(s as { rooms: readonly string[] }).rooms].sort())).toEqual([['Hallway', 'Quarters']]);
  });

  it('says nothing of its doorways in the app either, where the ship comes to the runner as a file', () => {
    const doc = joined();
    let clock = 0;
    const said: PreviewSaid[] = [];
    const rooms = new Set<string | null>();
    const runner = new PreviewRunner({
      calls: coreCalls,
      now: () => clock,
      post: (m) => {
        if (m.type === 'refused' || m.type === 'lost') throw new Error(JSON.stringify(m));
        if (m.type !== 'frame') return;
        said.push(...m.frame.said);
        rooms.add(m.frame.room);
      },
    });
    runner.handle({ type: 'enter', bytes: doc.save(1), companion: api.writeCompanion(doc.companion), choices: { setting: 'ground', powerOn: false, view: 'first', body: null, keys: 'classic', starlight: null }, entry: { ...FROM, lookedAt: null, aboard: false } });
    for (let i = 0; i < 400; i++) {
      clock += 40;
      runner.handle({ type: 'step', wish: { held: H.forward, turn: 0, look: 0, does: [] } });
    }
    expect([...rooms]).toEqual(['Cockpit', 'Hallway', 'Quarters']);
    expect(said.filter((s) => s.kind === 'roomsOverlap')).toEqual([]);
  });
});

describe('a mouse moved evenly turns the picture evenly, though pictures and ticks keep no step', () => {
  /** The yaw of each picture's eye less the one before, in degrees, with the mouse going `px` a picture; the first second left out. */
  function turns(hz: number, px: number): number[] {
    const between = new Between();
    let clock = 1000;
    let asked = 0;
    const runner = new PreviewRunner({
      calls: coreCalls,
      now: () => clock,
      post: (m) => {
        if (m.type === 'refused' || m.type === 'lost') throw new Error(JSON.stringify(m));
        if (m.type === 'entered') between.take(m.entered.frame, 0, clock);
        else if (m.type === 'frame') between.take(m.frame, m.over, asked);
      },
    });
    runner.handle({ type: 'enter', bytes: api.saveDesign(twoRooms(HULL)), companion: api.writeCompanion(api.EMPTY_COMPANION), choices: { setting: 'ground', powerOn: false, view: 'first', body: null, keys: 'classic', starlight: null }, entry: { eye: [6, 8, 6], toward: [1, 0, 0], lookedAt: null, aboard: false } });
    const yaws: number[] = [];
    let way = 0;
    for (let n = 1; n <= 4 * hz; n++) {
      asked = clock = 1000 + (n * 1000) / hz;
      way += px * TURN_PER_PX;
      const turn = Math.round(way);
      way -= turn;
      runner.handle({ type: 'step', wish: { held: 0, turn, look: 0, does: [] } });
      const e = between.at(clock)!.at.elements;
      yaws.push((Math.atan2(-e[8]!, -e[9]!) * 180) / Math.PI);
    }
    runner.handle({ type: 'leave' });
    return yaws.slice(1).map((y, i) => ((y - yaws[i]! + 540) % 360) - 180).slice(hz);
  }
  for (const hz of [60, 75, 144]) {
    it(`at ${hz} pictures a second, slowly and not`, () => {
      for (const px of [1, 6]) {
        const t = turns(hz, px);
        const each = (px * TURN_PER_PX) / 300;
        expect(Math.max(...t.map((x) => Math.abs(x - each))) / each, `${px} px a picture`).toBeLessThan(0.05);
      }
    });
  }

  it('a flick turns as far as it did: what the ticks can take, and the rest over the next', () => {
    const w = new Walk(twoRooms(HULL), 'ground');
    const step = (turn: number): void => void (w.frame = op('preview.step', { run: w.entered.run, held: new Uint32Array(1), turn: new Int32Array([turn]), look: new Int32Array(1), does: [] }));
    step(90 * 300);
    for (let i = 0; i < 20; i++) step(0);
    expect(Math.abs(Math.atan2(-w.frame.camera[6]!, -w.frame.camera[2]!) * 180) / Math.PI).toBeCloseTo(90, 1);
  });
});

describe('another ship as the target', () => {
  const armed = (): api.Design => {
    const d = twoRooms(HULL, api.addPartOfType('StationFireControl', { at: [10, 8, 2.4], facing: [0, 1, 0] }, { module: 252 }));
    const bay = d.parts.find((p) => api.partTypeName(p.type) === 'StationFireControl')!.id;
    return api.applyEdits(d, [api.setDesignProperties({ props: { minQuality: 87, capacitor: 100, powerPlant: 50, bays: [{ partId: bay, m3: 100 }] } })]).design;
  };
  const place = { rangeM: 1_000, bearing: 0 };

  it('a file that is no ship is refused in words for the user, and the target there was stays', () => {
    const w = new Walk(armed(), 'space');
    const run = w.entered.run;
    const target = (bytes: Uint8Array, name: string): string | null => coreCalls.target(run, bytes, name, null, place).refused;
    expect(target(api.saveDesign(armed()), 'Good')).toBeNull();
    expect(target(buildingFile('Hangar'), 'Hangar')).toBe(TEXT.preview.fight.target.building('Hangar'));
    const broken = target(new Uint8Array([1, 2, 3]), 'Broken')!;
    const head = TEXT.preview.fight.target.unreadable('Broken', '');
    expect(broken.startsWith(head)).toBe(true);
    // Core's reason after it, as a sentence.
    expect(broken.slice(head.length)).toMatch(/^[A-Z]/);
    expect(broken).not.toContain('loadDesign');
    expect(coreCalls.fight(run).ships[1]?.name).toBe('Good');
  });

  it('another start keeps it at its range', () => {
    const w = new Walk(armed(), 'ground');
    const run = w.entered.run;
    w.frame = coreCalls.target(run, api.saveDesign(armed()), 'Other', null, place).frame;
    const far = (): number => {
      const at = coreCalls.fight(run).ships[1]!.at!, s = w.frame.flying.ship;
      return Math.hypot(at[0]! - s[3]!, at[1]! - s[7]!, at[2]! - s[11]!) / 3.280839895;
    };
    expect(Math.abs(far() - 1_000)).toBeLessThan(60);
    w.choose('space');
    expect(Math.abs(far() - 1_000)).toBeLessThan(60);
  });

  it('the estimate goes by meters, and by the range of the bays the run has', () => {
    const run = new Walk(armed(), 'space').entered.run;
    coreCalls.target(run, api.saveDesign(armed()), 'Other', null, place);
    const at = (rangeM: number): string | null => coreCalls.estimate(run, { type: 'estimate', quality: 87, rounds: {}, rangeM, speedMs: 0 }).estimate!.cantEstimate;
    // A bay of quality 87 reaches 31,600 m.
    expect(at(32_000)).toMatch(/out of range/);
    expect(at(31_000) ?? '').not.toMatch(/out of range/);
  });
});
