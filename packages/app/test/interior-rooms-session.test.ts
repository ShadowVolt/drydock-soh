// SPDX-License-Identifier: MIT
// G, R and S on picked rooms, and their copies (renderer/interior/hands/rooms-session.ts, room-actions.ts), over the real core.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../src/shared/text';
import { ActionRegistry } from '../src/renderer/actions/registry';
import type { InteriorDeps } from '../src/renderer/interior/deps';
import { turnedAbout } from '../src/renderer/interior/draw';
import { PreviewBoard } from '../src/renderer/interior/drag';
import { HeldThing } from '../src/renderer/interior/hands/held';
import { apartBy, moreBy, reaching, ringBeside, spacing } from '../src/renderer/interior/hands/array-grips';
import { registerRoomActions } from '../src/renderer/interior/hands/room-actions';
import { ceilingUnder, overAnother, placeOf, roomAround, runLines, unbarred, upsideDown } from '../src/renderer/interior/hands/rooms-place';
import { roomsSession, roomsSubject } from '../src/renderer/interior/hands/rooms-session';
import { roomRefOf } from '../src/shared/interior-protocol';
import { InteriorState } from '../src/renderer/interior/state';
import { roomToCut } from '../src/renderer/interior/things/cut-out';
import type { SessionSubject } from '../src/renderer/view/session-subject';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { loopHost, settle } from './helpers/loop-host';

vi.mock('../src/renderer/interior/app-settings', () => ({ appSettings: async () => ({ resizeWalked: 'leave' }), settingsSoFar: () => ({ resizeWalked: 'leave' }), hallwayEnds: () => ({}) }));

const at = (x: number, y: number, z: number): api.Mat4 => [1, 0, 0, x, 0, 1, 0, y, 0, 0, 1, z, 0, 0, 0, 1] as unknown as api.Mat4;
const box = (name: string, x: number, z: number): api.Edit => api.makeRoom({ starter: 'box', size: [12, 20, 9], frame: at(x, 0, z) }, { name });

let dom: ReturnType<typeof installFakeDom>;
let off: (() => void)[] = [];
beforeEach(() => {
  dom = installFakeDom();
  Object.assign((globalThis as unknown as { window: object }).window, { addEventListener: () => undefined, removeEventListener: () => undefined });
});
afterEach(() => {
  for (const fn of off.splice(0)) fn();
  dom.restore();
});

async function tab(edits: readonly api.Edit[]) {
  const host = await loopHost(api.saveDesign(api.newDesign('spacecraft', 'Ship')));
  for (const e of edits) await host.edit('made', [e]);
  await settle();
  const state = new InteriorState({ host: () => host });
  const sent: { readonly label: string; readonly edits: readonly api.Edit[] }[] = [];
  const real = host.edit.bind(host);
  host.edit = ((label: string, list: readonly api.Edit[], ...more: []) => (sent.push({ label, edits: list }), real(label, list, ...more))) as typeof host.edit;
  const said: string[] = [];
  const actions = new ActionRegistry({ status: (t) => void said.push(t), busy: () => false });
  const duplicate = vi.fn();
  const ctx = {
    session: { host, onState: () => () => undefined }, units: () => 'ft', status: (t: string) => void said.push(t), actions, selection: { ids: [] as number[] },
    view: { toolPreview: { show: () => undefined }, viewport: { invalidate: () => undefined, feetPerPixelAt: () => 0.1, cssSize: [800, 600] }, scene: { boxOf: () => null }, edit: { on: false }, element: new FakeEl('div'), pointer: null, duplicate },
  };
  const held = new HeldThing();
  const d = { ctx, state, host: () => host, surface: () => null, previews: new PreviewBoard(), overlay: new THREE.Group(), held } as unknown as InteriorDeps;
  const heard = host.onChange(() => state.stepped());
  state.start();
  await state.fresh;
  off.push(() => state.stop(), heard);
  const id = (name: string): string => state.view!.rooms.find((r) => r.name === name)!.id;
  return { d, host, state, sent, said, actions, duplicate, held, id };
}
const subject = (s: ReturnType<typeof roomsSession>): SessionSubject => {
  if ('refused' in s) throw new Error(s.refused);
  return s;
};

describe('rooms under G, R and S', () => {
  it('stand about the middle of the active one\'s floor, in its own axes', async () => {
    const t = await tab([box('A', 0, 0), box('B', 30, 0)]);
    const s = subject(roomsSession(t.d, [t.id('A'), t.id('B')], 'move'));
    // The floor under both, seen from B: from -6 to 36 ft across.
    expect(s.pivot.map((x) => Number(x.toFixed(6)))).toEqual([15, 0, 0]);
    expect(s.even).toBeUndefined();
  });

  it('move and turn by the very matrix, any way round, in one step', async () => {
    const t = await tab([box('A', 0, 0), box('B', 30, 0)]);
    for (const deg of [90, 180]) {
      const s = subject(roomsSession(t.d, [t.id('A'), t.id('B')], 'rotate'));
      const m = turnedAbout(s.pivot, [1, 0, 0], deg);
      s.preview(m);
      expect(t.held.carried).toEqual(m);
      expect(await s.commit(m)).toBe(true);
      s.preview(null);
      expect(t.held.carried).toBeNull();
      expect(t.sent.at(-1)!.edits).toEqual([api.moveRooms([t.id('A'), t.id('B')], m)]);
      expect(t.sent.at(-1)!.label).toBe(TEXT.interior.hands.label.turn(2));
      await settle();
    }
    expect(t.sent).toHaveLength(2);
  });

  it('a move of nothing is no step, and called off neither', async () => {
    const t = await tab([box('A', 0, 0)]);
    const s = subject(roomsSession(t.d, [t.id('A')], 'move'));
    s.preview(at(3, 0, 0));
    s.preview(null);
    expect(await subject(roomsSession(t.d, [t.id('A')], 'move')).commit(api.identity())).toBe(false);
    expect(t.sent).toEqual([]);
    expect(t.held.carried).toBeNull();
  });

  it('a room turned upside down into the one it stood over stands on its ceiling', async () => {
    const t = await tab([box('Under', 0, 0), box('Over', 0, 10)]);
    const over = [t.id('Over')];
    const m = turnedAbout(placeOf(t.d, over)!.at, [1, 0, 0], 180);
    // Turned about its floor at 10 ft it would hang from 10 down to 1; it goes up to where the other ends, at 9, and a slab more.
    expect(overAnother(t.d, over, m)!.map((x) => Number(x.toFixed(6)))).toEqual([0, 0, 8.35]);
    expect(overAnother(t.d, over, turnedAbout(placeOf(t.d, over)!.at, [1, 0, 0], 90))).toBeNull();
    expect(overAnother(t.d, [t.id('Under')], turnedAbout([0, 0, 0], [1, 0, 0], 180))).toBeNull();
  });

  it('a turn catches by itself, and Ctrl sets it free', async () => {
    const t = await tab([box('A', 0, 0)]);
    const s = subject(roomsSession(t.d, [t.id('A')], 'rotate'));
    expect([178, 91.5, 47, 40, 1].map((deg) => s.turns!(deg, [1, 0, 0], false))).toEqual([180, 90, 45, 40, 0]);
    expect(s.turns!(178, [1, 0, 0], true)).toBe(178);
    s.preview(null);
    expect(subject(roomsSession(t.d, [t.id('A')], 'move')).turns).toBeUndefined();
  });

  it('one that hangs upside down stands on the ceiling of the room it is moved over, from any height', async () => {
    const t = await tab([box('Under', 0, 0), box('Over', 30, 0)]);
    const over = [t.id('Over')];
    await t.host.edit('turned', [api.moveRooms(over, turnedAbout([30, 0, 0], [1, 0, 0], 180))]);
    await settle();
    // It hangs from 0 down to -9, and is to stand from 9 up to 18, a slab over the other.
    const s = subject(roomsSession(t.d, over, 'move'));
    s.preview(at(-30, 0, 0));
    expect(t.held.carried!.filter((_, i) => i % 4 === 3).map((x) => Number(x.toFixed(6)))).toEqual([-30, 0, 18.35, 1]);
    // Beside it nothing is caught.
    s.preview(at(-10, 0, 0));
    expect(t.held.carried).toEqual(at(-10, 0, 0));
    expect(await s.commit(at(-30, 0, 0))).toBe(true);
    s.preview(null);
    await settle();
    // From there it can be taken away: only what is near is caught.
    expect(ceilingUnder(t.d, over, at(0, 0, 6), 1)).toBeNull();
    expect(ceilingUnder(t.d, over, at(0, 0, 0.5), 1)!.by[2]).toBeCloseTo(-0.5, 6);
  });

  it('turned upside down from the menu it hangs where it stood, and twice is as it was', async () => {
    const t = await tab([box('A', 5, 3)]);
    const m = upsideDown(t.d, [t.id('A')])!;
    // Its floor at 3 ft is at 12 ft now, and its ceiling at 3.
    expect(api.applyPoint(m, [5, 0, 3]).map((x) => Number(x.toFixed(6)))).toEqual([5, 0, 12]);
    expect(api.multiply(m, m).map((x) => Number(x.toFixed(6)) + 0)).toEqual(api.identity());
  });

  it('resize along their own ways, and stay about the pivot', async () => {
    const t = await tab([box('A', 0, 0)]);
    const s = subject(roomsSession(t.d, [t.id('A')], 'scale'));
    expect(await s.commit([2, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4)).toBe(true);
    const e = t.sent[0]!.edits;
    expect(e.map((x) => x.op)).toEqual(['scaleRoom']);
    expect(e[0]!.args[1]).toEqual([2, 1, 1]);
  });

  it('resize one that Drydock does not keep yet about the pivot too, however far it is from the middle of the ship', async () => {
    // 30 ft along the ship and 10 across, 60 ft to starboard and 100 ahead.
    const t = await tab([api.addPartOfType('RoomVoid', { faces: api.box([55, 85, 0], [65, 115, 9]) })]);
    const [row] = t.state.view!.rooms;
    expect(row!.key).toBeNull();
    Object.assign(t.d.ctx.view.scene, { boxOf: () => ({ min: [55, 85, 0], max: [65, 115, 9] }) });
    const s = subject(roomsSession(t.d, [row!.id], 'scale'));
    Object.assign(window, { drydock: { ask: async () => 0 } });
    // Twice as long the ship's way, about the middle of its floor.
    const m = [1, 0, 0, 0, 0, 2, 0, -100, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4;
    s.preview(m);
    expect(await s.commit(m)).toBe(true);
    s.preview(null);
    await settle();
    const [room] = Object.values(t.host.companion.rooms!.rooms);
    const seen = unbarred(t.host.design, room!.parts.flatMap((p) => p.part ?? [])).flatMap((id) => api.facesOf(t.host.design, id).flatMap((f) => f.tris.flatMap((x) => x.map((v) => v.pos))));
    const ends = [0, 1, 2].map((k) => [Math.min, Math.max].map((f) => Number(f(...seen.map((p) => p[k]!)).toFixed(3)) + 0));
    expect(ends).toEqual([[55, 65], [70, 130], [0, 9]]);
  });

  it('Shift+D and Alt+D send one duplicateRooms, linked with Alt', async () => {
    const t = await tab([box('A', 0, 0)]);
    const m = at(20, 0, 0);
    await subject(roomsSession(t.d, [t.id('A')], 'move', 'own')).commit(m);
    await settle();
    await subject(roomsSession(t.d, [t.id('A')], 'move', 'linked')).commit(m);
    expect(t.sent.map((x) => x.edits)).toEqual([[api.duplicateRooms([t.id('A')], m)], [api.duplicateRooms([t.id('A')], m, { linked: true })]]);
  });

  it("the hull's own inside refuses with its reason and has no handles", async () => {
    const t = await tab([box('A', 0, 0)]);
    const { rooms } = t.host.companion;
    const id = t.id('A');
    const hull = { ...rooms!.rooms[id]!, seen: { kind: 'hull' } } as unknown as api.RoomRecord;
    const d = { ...t.d, host: () => ({ companion: { ...t.host.companion, rooms: { ...rooms, rooms: { [id]: { ...hull, walked: rooms!.rooms[id]!.seen } } } }, design: t.host.design }) } as unknown as InteriorDeps;
    expect(roomsSession(d, [id], 'rotate')).toEqual({ refused: TEXT.interior.hands.hullTurns });
    t.state.pickRooms([id]);
    expect(roomsSubject(d).spot('move')).toBeNull();
    expect(roomsSubject(t.d).spot('move')).not.toBeNull();
  });

  it('gives way to the ring round the picked end of a hallway', async () => {
    const t = await tab([box('A', 0, 0)]);
    t.state.pickRooms([t.id('A')]);
    t.held.pick({ held: 'end' } as api.Grab);
    expect(roomsSubject(t.d).spot('rotate')).toBeNull();
    expect(roomsSubject(t.d).spot('move')).not.toBeNull();
  });
});

describe('the floor that the view is cut above', () => {
  it('goes along with the picked room when that is kept from now on under another name, and back when it is undone', async () => {
    const row = (id: string, floorFt: number): object => ({ id, key: id.startsWith('read:') ? null : id, name: 'Module', own: [11], parts: [11], contents: [11], floorFt, plan: null });
    let now = row('read:11', 5);
    const host = { companion: api.EMPTY_COMPANION, interior: async () => ({ ok: true, found: { rooms: [now], floors: [{ z: (now as { floorFt: number }).floorFt }], problems: [], lost: [] } }) };
    const state = new InteriorState({ host: () => host as never });
    off.push(() => state.stop());
    state.start();
    await state.fresh;
    state.pickRooms(['read:11']);
    const seen = [state.floor];
    for (const next of [row('room-1', 4), row('read:11', 5), row('room-1', 4)]) {
      now = next;
      state.stepped();
      await settle();
      seen.push(state.floor);
    }
    expect(seen).toEqual([5, 4, 5, 4]);
    // A floor that somebody looks at apart from the room stays.
    state.showFloor(20);
    now = row('read:11', 5);
    state.stepped();
    await settle();
    expect(state.floor).toBe(20);
  });

  it('is let go with the last level floor, when the row with Whole Ship goes away, and is not put back by undo', async () => {
    const t = await tab([box('Hall', 0, 0)]);
    t.state.pickRooms([t.id('Hall')]);
    expect(t.state.floor).toBe(0);
    await t.host.edit('Delete', [api.removeRoom(t.state.view!.rooms[0]!.key!)]);
    await settle();
    expect([t.state.floors, t.state.floor]).toEqual([[], null]);
    await t.host.undo();
    await settle();
    expect([t.state.floors.length, t.state.floor]).toEqual([1, null]);
  });
});

describe('the actions of the window on picked rooms', () => {
  it('are the rooms\' while they are picked, and the parts\' otherwise', async () => {
    const t = await tab([box('A', 0, 0)]);
    const parts = vi.fn();
    t.actions.register('object.duplicate', { run: parts }, 'object');
    t.actions.register('object.copy', { run: parts }, 'object');
    off.push(registerRoomActions(t.d, () => true));
    void t.actions.run('object.duplicate', 'object');
    expect(parts).toHaveBeenCalledTimes(1);
    t.state.pickRooms([t.id('A')]);
    void t.actions.run('object.duplicate', 'object');
    void t.actions.run('object.duplicateLinked', 'object');
    expect(parts).toHaveBeenCalledTimes(1);
    expect(t.duplicate.mock.calls).toEqual([[false], [true]]);
    expect(t.actions.available('object.ungroup', 'object')).toBe(TEXT.interior.hands.notGroup);
    expect(t.actions.available('object.copy', 'object')).toBe(TEXT.interior.hands.noCopy);
  });
});

describe('a row and a ring by hand', () => {
  it('more in a row are as many as reach there, never fewer than two', () => {
    expect([reaching(3, [10, 0, 0], 20), reaching(3, [10, 0, 0], 4), reaching(3, [10, 0, 0], -90)]).toEqual([5, 3, 2]);
  });
  it('a whole ring stays closed with more, opens with its copies closer, and closes again', () => {
    const six = { count: 6, sweep: 360 };
    expect(spacing(six)).toBe(60);
    expect(moreBy(six, 120)).toEqual({ count: 8, sweep: 360 });
    expect(apartBy(six, 30)).toEqual({ sweep: 150 });
    expect(spacing({ count: 6, sweep: 150 })).toBe(30);
    expect(moreBy({ count: 6, sweep: 150 }, 60)).toEqual({ count: 8, sweep: 210 });
    expect(moreBy({ count: 6, sweep: 150 }, 200)).toEqual({ count: 12, sweep: 360 });
    expect(apartBy({ count: 6, sweep: 150 }, 61)).toEqual({ sweep: 360 });
  });
  it('a ring goes round the ring that the room opens onto', () => {
    const run = { start: [40, 0, 0], legs: [{ id: 'l1', to: [-40, 0, 0], bulge: 1 }, { id: 'l2', to: [40, 0, 0], bulge: 1 }], closed: true, width: 12, height: 10 };
    // Bent up: its axis lies level, along the ship's y, 40 ft up.
    const frame = [1, 0, 0, 0, 0, 0, -1, 0, 0, 1, 0, 40, 0, 0, 0, 1] as unknown as api.Mat4;
    const rooms = { rooms: { ring: { frame, seen: { kind: 'run', run } }, shop: { frame: at(0, -12, 0), seen: { kind: 'pieces', pieces: [] } } }, links: { a: { ends: [{ room: 'shop', at: at(0, 0, 0) }, { room: 'ring', at: at(0, 0, 0), on: { leg: 'l1', t: 0.5 } }] } } };
    const d = { host: () => ({ companion: { rooms } }) } as unknown as InteriorDeps;
    const got = ringBeside(d, ['shop'], [0, -12, 0])!;
    expect(got.axis).toEqual([0, -1, 0]);
    expect(got.through.map((x) => Number(x.toFixed(6)) + 0)).toEqual([0, -12, 40]);
    expect(ringBeside(d, ['ring'], [0, 0, 0])).toBeNull();
  });
});

describe('where rooms are', () => {
  it('a room that all of another stands in is the one it can be cut out of', async () => {
    const t = await tab([api.makeRoom({ starter: 'box', size: [60, 60, 30], frame: at(0, 0, 0) }, { name: 'Hall' }), box('Booth', 0, 5)]);
    expect(roomAround(t.d, t.id('Booth'))).toBe(t.id('Hall'));
    expect(roomAround(t.d, t.id('Hall'))).toBeNull();
  });

  it('a hallway is drawn by its four edges, turned as it rolls', () => {
    const run = { start: [0, 0, 0], legs: [{ id: 'l1', to: [40, 0, 0], roll: Math.PI }], closed: false, width: 6, height: 8 } as unknown as api.Run;
    const lines = runLines(at(0, 0, 100), run);
    expect(lines).toHaveLength(6);
    const [start, end] = [lines[0]![0]!, lines[0]!.at(-1)!];
    // Half a turn about the middle, 4 ft over the floor: what was the right foot is the left head.
    expect(start.map((x) => Number(x.toFixed(6)))).toEqual([0, -3, 100]);
    expect(end.map((x) => Number(x.toFixed(6)))).toEqual([40, 3, 108]);
  });
});

describe("a room's barriers reach past it, and are no part of where it is", () => {
  const bare = { floor: 'none', walls: 'none', ceiling: 'none' } as const;
  /** A room 12 across and 20 long, sculpted and with no walls, so that barriers hold people at its sides. */
  async function sculpted() {
    const t = await tab([api.makeRoom({ starter: 'box', size: [12, 20, 9], frame: at(0, 0, 0) }, { name: 'Open', surfaces: bare })]);
    const id = t.id('Open');
    await t.host.edit('made', [api.roomToBody(roomRefOf(id))]);
    await t.host.edit('made', [api.setRoomEdge(roomRefOf(id), 'all', false)]);
    await settle();
    // The box of parts as the view draws them.
    const boxOf = (ids: readonly number[]) => {
      const all = ids.flatMap((i) => api.facesOf(t.host.design, i).flatMap((f) => f.tris.flatMap((x) => x.map((v) => v.pos))));
      const end = (f: (...n: number[]) => number) => [0, 1, 2].map((k) => f(...all.map((p) => p[k]!))) as unknown as api.Vec3;
      return all.length ? { min: end(Math.min), max: end(Math.max) } : null;
    };
    Object.assign(t.d.ctx.view.scene, { boxOf });
    const own = t.state.row(id)!.own;
    // The barriers do reach past the room.
    expect(boxOf(own)!.max[0]).toBeGreaterThan(8);
    return { t, id, boxOf };
  }

  it("G, R and S stand about the room's own box", async () => {
    const { t, id } = await sculpted();
    const p = placeOf(t.d, [id])!;
    // What is drawn of it stands a little inside or outside the room's lines; a barrier stands 3 ft past them.
    const off = [p.min, p.max].flatMap((v, i) => v.map((x, k) => Math.abs(x - [[-6, -10, 0], [6, 10, 9]][i]![k]!)));
    expect(Math.max(...off)).toBeLessThan(0.5);
  });

  it('a shape beside the room, within reach of a barrier alone, cuts nothing out of it', async () => {
    const { t } = await sculpted();
    await t.host.edit('made', [api.addPartOfType('Mesh', { faces: api.box([7, -2, 1], [8, 2, 4]) })]);
    await settle();
    const beside = t.host.design.parts.at(-1)!.id;
    expect(roomToCut(t.d, beside)).toBeNull();
  });

  it('a corridor past a model room, within reach of a barrier alone, runs through nothing', () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
    const step = (e: api.Edit) => doc.apply(api.commandOf(e)) as unknown as { readonly notes?: readonly string[] };
    step(api.addPartOfType('Mesh', { faces: api.box([55, 85, 0], [65, 115, 9]) }));
    const outline = ([[-5, -15], [5, -15], [5, 15], [-5, 15]] as const).map((p) => ({ at: [...p] as [number, number] }));
    const walked = { kind: 'pieces', pieces: [{ id: 'p1', outline, floor: { z: 0, x: 0, y: 0 }, ceiling: { z: 9, x: 0, y: 0 } }] } as const;
    step(api.makeRoom({ seen: { kind: 'parts', ids: [doc.design.parts[0]!.id] }, walked, frame: at(60, 100, 0) } as never, { name: 'Model', surfaces: bare }));
    const [key] = Object.keys((doc.companion as unknown as api.Companion).rooms!.rooms);
    step(api.setRoomEdge(key!, 'all', false));
    const hallway = (y: number) => step(api.addCorridor({ run: { start: [30, y, 0], legs: [{ id: 'l1', to: [90, y, 0] }], closed: false, width: 3, height: 8 } } as never)).notes!.join(' ');
    // The room begins at 85: this one stays a foot and a half short of it.
    expect(hallway(83)).not.toContain('runs through Model');
    doc.undo();
    expect(hallway(90)).toContain('runs through Model');
  });

  it("the hull's box check names a barrier placed by hand, and none that Drydock put at an edge", () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
    const step = (e: api.Edit) => void doc.apply(api.commandOf(e));
    const companion = () => doc.companion as unknown as api.Companion;
    const key = (name: string) => Object.entries(companion().rooms!.rooms).find(([, r]) => r.name === name)![0];
    step(api.addPartOfType('Hull', { faces: api.box([-20, -30, -2], [20, 30, 20]) }));
    step(api.makeRoom({ starter: 'box', size: [12, 20, 12], frame: at(14, 0, 0) }, { name: 'Side', surfaces: bare }));
    step(api.makeRoom({ starter: 'box', size: [20, 20, 14], frame: at(-10, 0, 0) }, { name: 'Host' }));
    step(api.makeRoom({ starter: 'box', size: [6, 8, 1], frame: at(-17, 0, 6) }, { name: 'Deck', platform: { in: key('Host') } }));
    step(api.setRoomEdge(key('Deck'), 'all', false));
    step(api.addPartOfType('Barrier', { faces: api.box([22, 10, 0], [26, 11, 8]) }));
    const past = (found: readonly api.Problem[]) => found.filter((p) => p.id === 'barrier-past-hull').flatMap((p) => p.parts);
    const all = api.checkDesign(doc.design).problems;
    const hand = doc.design.parts.at(-1)!.id;
    // Asked of the parts alone, Drydock's own are named too.
    expect(past(all).length).toBeGreaterThan(1);
    expect(past(api.unanswered(doc.design, companion(), all))).toEqual([hand]);
  });
});
