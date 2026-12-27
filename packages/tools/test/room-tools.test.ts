// SPDX-License-Identifier: MIT
// Claude's room tools: the rules a user would meet if they broke. A room is made only with walls and light said, keeps a
// name of its own, a look at a ship in a bay changes nothing, and the list stays short on a ship of many rooms.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Session } from '../src/session';
import { splitSoh, withCompanion } from '../src/companion-inside';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { crewSpots, facesOf, interiorProblems, roomList, type RoomRecord, type Run } from '@drydock-soh/core/api';
import { recordsOf } from '../src/tools/room-tool';

let root: string;
beforeEach(() => void (root = mkdtempSync(join(tmpdir(), 'drydock-rooms-'))));
afterEach(() => rmSync(root, { recursive: true, force: true }));

const call = (s: Session, name: string, input: unknown = {}) => tools.find((t) => t.name === name)!.handler(s, input);
const room = (name: string, x: number) => ({ name, walls: 'plain', light: 'Bright', at: [x, 0, 0], size: [12, 12, 9] });
async function ship(): Promise<Session> {
  const s = new Session(rootedFiles(root));
  await call(s, 'new_design', { name: 'Rooms' });
  return s;
}

const rows = (s: Session) => roomList(s.doc!.design, s.doc!.companion);
/** The way a quad part's top edge (y) and its seen side (n) look, as the game reads them off its corners, and how high its middle is. */
function lie(s: Session, text: string) {
  const id = Number(text.match(/part (\d+)/)![1]);
  const [a, b] = facesOf(s.doc!.design, id)[0]!.tris;
  const [ll, ul, lr] = [a![0]!.pos, a![1]!.pos, b![1]!.pos] as const;
  const [u, r] = [ul, lr].map((q) => q.map((v, i) => v - ll[i]!)) as [number[], number[]];
  const cross = [r[1]! * u[2]! - r[2]! * u[1]!, r[2]! * u[0]! - r[0]! * u[2]!, r[0]! * u[1]! - r[1]! * u[0]!];
  const way = (v: number[]) => v.map((x) => Math.round(x / Math.hypot(...v)) + 0);
  return { id, y: way(u), n: way(cross), high: (ul[2]! + lr[2]!) / 2 };
}
const records = (s: Session) => recordsOf(s.doc!.companion)!;

describe("Claude's room tools", () => {
  it('add_room says what it needs, and two rooms take no one name', async () => {
    const s = await ship();
    const { walls: _walls, ...bare } = room('Galley', 0);
    await expect(call(s, 'add_room', bare)).rejects.toThrow(/walls/);
    expect(s.doc!.design.parts).toHaveLength(0);
    await call(s, 'add_room', room('Galley', 0));
    const before = s.doc!.design;
    await expect(call(s, 'add_room', room('GALLEY', 20))).rejects.toThrow(/Galley/i);
    expect(s.doc!.design).toBe(before);
    await call(s, 'undo');
    expect(s.doc!.design.parts).toHaveLength(0);
  });

  it('try_ship_in_room answers by both rules and changes nothing', async () => {
    const s = await ship();
    await call(s, 'add_room', room('Bay', 0));
    const { design, companion } = s.doc!;
    const label = s.doc!.undoLabel;
    const { text } = await call(s, 'try_ship_in_room', { room: 'Bay', size: [6, 8, 4] });
    expect(text).toMatch(/The game's rule:/);
    expect(text).toMatch(/Drydock's rule/);
    expect(s.doc!.design).toBe(design);
    expect(s.doc!.companion).toBe(companion);
    expect(s.doc!.undoLabel).toBe(label);
  });

  it('preview_room tells the space in a hull and changes nothing, and add_room with inside makes that room', async () => {
    const s = await ship();
    await call(s, 'add_part_of_type', { type: 'Hull', geom: { faces: { shapes: [{ shape: 'box', args: [[-10, -7, 0], [10, 7, 9]] }] } } });
    const { design } = s.doc!;
    const { text } = await call(s, 'preview_room', { at: [0, 0, 3] });
    expect(text).toMatch(/20 by 14 ft[^]*inside hull #\d+/);
    expect(s.doc!.design).toBe(design);
    const bare = { name: 'Hold', light: 'Dim', inside: [0, 0, 3] };
    await expect(call(s, 'add_room', { ...bare, walls: 'plain' })).rejects.toThrow(/line: true/);
    await expect(call(s, 'add_room', { ...bare, walls: 'none', inside: [0, 0, 60] })).rejects.toThrow(/there is no floor under that place/);
    await call(s, 'add_room', { ...bare, walls: 'none' });
    const [made] = Object.values(records(s).rooms) as RoomRecord[];
    expect(made!.seen.kind).toBe('hull');
    expect(rows(s)).toHaveLength(1);
  });

  it('list_rooms keeps to 1,500 characters when there is more to say', async () => {
    const s = await ship();
    for (let i = 0; i < 40; i++) await call(s, 'add_room', room(`Crew quarters ${i + 1}`, 14 * i));
    const short = (await call(s, 'list_rooms')).text;
    expect(short.length).toBeLessThanOrEqual(1500);
    expect(short).toMatch(/40 rooms/);
    expect((await call(s, 'list_rooms', { all: true })).text.length).toBeGreaterThan(1500);
  });

  it('generate_walk_paths with keep alone sets the switch in one step and lays nothing', async () => {
    const s = await ship();
    await call(s, 'add_room', room('Galley', 0));
    const parts = s.doc!.design.parts;
    await call(s, 'generate_walk_paths', { keep: false });
    expect(s.doc!.design.parts).toEqual(parts);
    expect(s.doc!.undoLabel).toBe('Turn off automatic crew paths');
  });

  it('the older edits that cut or remake a wall are refused on a room Drydock keeps, however they are sent', async () => {
    const s = await ship();
    await call(s, 'add_room', room('Galley', 0));
    await call(s, 'add_room', room('Hall', 12.4));
    // The parts that are the rooms' floor, walls and ceiling: a door cut between them by the old edit leaves both changed by hand.
    const [a, b] = Object.values(records(s).rooms).map((r) => (r as RoomRecord).parts.find((p) => p.job === 'surfaces')!.part!);
    const before = s.doc!.design;
    const door = [a, b, { center: [6.2, 0, 0] }];
    await expect(call(s, 'add_door_to_raw_rooms', { roomA: a, roomB: b, at: door[2] })).rejects.toThrow(/join_rooms/);
    await expect(call(s, 'apply_edits', { edits: [{ op: 'addDoorBetween', args: door }] })).rejects.toThrow(/join_rooms/);
    await expect(call(s, 'run_script', { code: `api.addDoorBetween(${a}, ${b}, ${JSON.stringify(door[2])});`, description: 'a door' })).rejects.toThrow(/join_rooms/);
    await expect(call(s, 'apply_edits', { edits: [{ op: 'deleteRoom', args: [a] }] })).rejects.toThrow(/delete_room/);
    expect(s.doc!.design).toBe(before);
  });

  /** A room made outside Drydock: the old addRoom keeps no record of it. */
  const made = (s: Session) => call(s, 'apply_edits', { edits: [{ op: 'addRoom', args: [{ box: [[-6, -6, 0], [6, 6, 9]] }, { name: 'Cabin' }] }] });

  it("fix_room replaces a part of the user's only with their yes", async () => {
    const s = await ship();
    await made(s);
    await call(s, 'take_over_room', { all: true });
    await call(s, 'resize_room', { room: 'Cabin', side: 'front', by: 4 });
    const before = s.doc!.design;
    await expect(call(s, 'fix_room', { room: 'Cabin', how: 'refit' })).rejects.toThrow(/replace_theirs/);
    await expect(call(s, 'fix_room', { room: 'Cabin', how: 'keep_again', part: 'walked p1' })).rejects.toThrow(/replace_theirs/);
    expect(s.doc!.design).toBe(before);
    const { text } = await call(s, 'fix_room', { room: 'Cabin', how: 'keep_again', part: 'walked p1', replace_theirs: true });
    expect(text).toMatch(/in place of/);
  });

  it("resize_room and set_room_shape replace the user's walkable space only when the call says they agreed", async () => {
    const s = await ship();
    await made(s);
    await call(s, 'take_over_room', { all: true });
    const outgrown = () => interiorProblems(s.doc!.design, s.doc!.companion).filter((p) => p.id === 'room-outgrown').length;
    const theirs = s.doc!.design;
    const left = await call(s, 'resize_room', { room: 'Cabin', side: 'front', by: 4 });
    expect(left.text).toMatch(/stayed as before/);
    expect(outgrown()).toBe(1);
    await call(s, 'undo');
    expect(s.doc!.design).toBe(theirs);
    for (const [name, more] of [['resize_room', { side: 'front', by: 4 }], ['set_room_shape', { height: 12 }]] as const) {
      const { text } = await call(s, name, { room: 'Cabin', ...more, replace_walked: true });
      expect(text).toMatch(/was a part of your own\. Drydock made it again/);
      expect(outgrown()).toBe(0);
      await call(s, 'undo');
    }
  });

  const run = (s: Session, name: string) => {
    const r = records(s).rooms[rows(s).find((x) => x.name === name)!.key!]!;
    return (r as { seen: { run: Run } }).seen.run;
  };

  it('add_corridor widens a corridor without its path, and every leg stays as it was', async () => {
    const s = await ship();
    await call(s, 'add_room', room('Galley', 0));
    await call(s, 'add_room', room('Hall', 40));
    await call(s, 'join_rooms', { from: 'Galley', to: 'Hall', by: 'corridor' });
    await call(s, 'move_rooms', { rooms: ['Hall'], by: [0, 3.137, 0] });
    const name = rows(s).find((r) => r.kind === 'corridor')!.name;
    const was = run(s, name);
    expect(was.legs.some((l) => l.jog || l.facing)).toBe(true);
    await call(s, 'add_corridor', { corridor: name, width: 8 });
    expect(run(s, name)).toEqual({ ...was, width: 8 });
    // The path as listed, given back, is the same path.
    const listed = (await call(s, 'list_rooms', { room: name })).text.match(/Path: (.*)/)![1]!;
    const path = [...listed.matchAll(/\(([^)]*)\)/g)].map((m) => m[1]!.replace('bend ', '').split(', ').map(Number));
    await call(s, 'add_corridor', { corridor: name, path });
    expect(run(s, name)).toEqual({ ...was, width: 8 });
  });

  it('fix_room takes only an edge the room has', async () => {
    const s = await ship();
    await call(s, 'add_room', room('Galley', 0));
    await expect(call(s, 'fix_room', { room: 'Galley', how: 'hold_edge', edge: 'p1.9' })).rejects.toThrow(/p1\.1/);
  });

  it('add_station_or_berth puts a berth on a station of the room named, and no other', async () => {
    const s = await ship();
    await call(s, 'add_room', room('Bridge', 0));
    await call(s, 'add_room', room('Cabin', 30));
    const added = await call(s, 'add_station_or_berth', { room: 'Bridge', kind: 'station', type: 'StationHelm', at: [0, 0, 0], facing_deg: 90 });
    const station = Number(added.text.match(/part (\d+)/)![1]);
    await expect(call(s, 'add_station_or_berth', { room: 'Cabin', kind: 'berth', on_station: station })).rejects.toThrow(/Cabin/);
    await call(s, 'add_station_or_berth', { room: 'Bridge', kind: 'berth', on_station: station });
  });

  it.each([
    ['berth', 'BerthCrew'], ['post', 'TroopPost'], ['parking', 'GroundVehicleParkingSpot'], ['station', 'ConsoleHelm'], ['launcher', undefined], ['runway', undefined],
  ])('add_station_or_berth lays a %s (%s) flat on the floor, its top edge the way it faces', async (kind, type) => {
    const s = await ship();
    await call(s, 'add_room', room('Bay', 0));
    const { text } = await call(s, 'add_station_or_berth', { room: 'Bay', kind, ...(type ? { type } : {}), at: [0, 0, 0], facing_deg: 90 });
    expect(lie(s, text)).toMatchObject({ y: [0, 1, 0], n: [0, 0, 1], high: expect.closeTo(0.05, 6) });
  });

  it('add_station_or_berth stands a station up, its screen the way it faces', async () => {
    const s = await ship();
    await call(s, 'add_room', room('Bridge', 0));
    const { text } = await call(s, 'add_station_or_berth', { room: 'Bridge', kind: 'station', type: 'StationHelm', at: [0, 5, 4], facing_deg: 270 });
    const at = lie(s, text);
    expect(at).toMatchObject({ y: [0, 0, 1], n: [0, -1, 0], high: expect.closeTo(4, 6) });
    expect(crewSpots(s.doc!.design, at.id)[0]!.at[1]).toBeLessThan(5);
  });

  it('set_room keeps the turn of down when gravity changes', async () => {
    const s = await ship();
    await call(s, 'add_room', room('Galley', 0));
    await call(s, 'set_room', { room: 'Galley', turn_deg: 30 });
    await call(s, 'set_room', { room: 'Galley', gravity: { down: 'floor' } });
    expect(records(s).rooms[rows(s)[0]!.key!]!.gravity[0]!.turnDeg).toBe(30);
  });

  it('list_rooms gives a bend finely enough to draw it again', async () => {
    const s = await ship();
    await call(s, 'add_room', { name: 'Mess', walls: 'plain', light: 'Bright', at: [0, 0, 0], shape: 'round', size: [100, 100, 9] });
    expect((await call(s, 'list_rooms', { room: 'Mess' })).text).toMatch(/0\.4142/);
  });

  /** The stops list_rooms gives for the only lift of a room, as set_lift takes them. */
  const stops = async (s: Session, name: string) => (await call(s, 'list_rooms', { room: name, all: true })).text.split('\n').filter((l) => /^ +\{/.test(l)).map((l) => JSON.parse(l) as { room: string; at: number[]; name: string; facing_deg: number });

  it("list_rooms gives a lift's stops as set_lift takes them, and given back they move nothing", async () => {
    const s = await ship();
    await call(s, 'add_room', room('Lower', 0));
    await call(s, 'add_room', { ...room('Upper', 0), at: [0, 0, 12] });
    await call(s, 'add_lift', { stops: [{ room: 'Lower', at: [0, 8.7, 0] }, { room: 'Upper', at: [0, 8.7, 12] }] });
    const [key] = Object.keys(records(s).links);
    const listed = await stops(s, 'Lower');
    expect(listed.map((x) => x.room)).toEqual(['Lower', 'Upper']);
    expect(listed[1]!.at).toEqual([0, 8.7, 12]);
    expect(listed[0]!.facing_deg).toBe(-90);
    const ends = records(s).links[key!]!.ends;
    await call(s, 'set_lift', { link: key, stops: listed, crew: true });
    const after = records(s).links[key!]!;
    expect(after.crew).toBe(true);
    after.ends.forEach((e, i) => e.at.forEach((x, k) => expect(x).toBeCloseTo(ends[i]!.at[k]!, 9)));
    // The older edit would move the stops without their doors.
    await expect(call(s, 'set_raw_lift_stops', { liftId: after.part, stops: [] })).rejects.toThrow(/set_lift/);
  });

  it('a joint to the outside takes its shape at the hull, and set_room_joint puts a door in and out', async () => {
    const s = await ship();
    await call(s, 'add_room', room('Galley', 0));
    await call(s, 'add_room', room('Hall', 12.4));
    await expect(call(s, 'join_rooms', { from: 'Galley', to: 'Hall', by: 'opening', outer: [[-2, 0], [2, 0], [0, 4]] })).rejects.toThrow(/outside/);
    await call(s, 'join_rooms', { from: 'Galley', to: 'outside', by: 'window', at: [-6, 0, 0], outer: [[-3, 1], [3, 1], [3, 6], [-3, 6]] });
    const [out] = Object.keys(records(s).links);
    expect(records(s).links[out!]!.extra).toMatchObject({ outer: expect.anything() });
    await call(s, 'join_rooms', { from: 'Galley', to: 'Hall', by: 'opening' });
    const gap = Object.keys(records(s).links).find((k) => k !== out)!;
    await expect(call(s, 'set_room_joint', { link: gap, outer: [[-3, 1], [3, 1], [3, 6]] })).rejects.toThrow(/doesn't go to the outside/);
    await call(s, 'set_room_joint', { link: gap, door: true });
    expect(records(s).links[gap]!.part).not.toBeNull();
    await call(s, 'set_room_joint', { link: gap, door: false });
    expect(records(s).links[gap]!.part).toBeNull();
  });

  it('list_rooms gives a joint its place and size, and set_room_joint takes the place', async () => {
    const s = await ship();
    await call(s, 'add_room', room('Galley', 0));
    await call(s, 'add_room', room('Hall', 12.4));
    await call(s, 'join_rooms', { from: 'Galley', to: 'Hall', by: 'window', at: [6.2, 1, 0], width: 3, height: 2, sill: 4 });
    const where = async () => (await call(s, 'list_rooms', { room: 'Galley' })).text.match(/window to Hall; 3 by 2 ft at \((.*?)\), 4 ft over the floor/)![1]!.split(', ').map(Number);
    const [x, y, z] = await where();
    expect([x, y, z]).toEqual([6.2, 1, 0]);
    await call(s, 'set_room_joint', { link: 'Galley - Hall', at: [x, y! - 2, z] });
    expect(await where()).toEqual([6.2, -1, 0]);
  });

  it('list_rooms says how a turned room stands, and nothing of a square one', async () => {
    const s = await ship();
    await call(s, 'add_room', room('Galley', 0));
    await call(s, 'add_room', { ...room('Hall', 30), turn_deg: 90 });
    expect((await call(s, 'list_rooms', { room: 'Galley' })).text).not.toMatch(/turned|its own x/);
    expect((await call(s, 'list_rooms', { room: 'Hall' })).text).toContain('turned 90 degrees, its front to port; in the ship its own x is (0, 1, 0) and its y (-1, 0, 0).');
  });

  it('what an answer adds is named by id, a copy too', async () => {
    const s = await ship();
    await call(s, 'add_room', room('Galley', 0));
    const seat = await call(s, 'add_part_of_type', { type: 'Mesh', geom: { faces: { shapes: [{ shape: 'box', args: [[-1, -1, 0], [0, 0, 2]] }] } }, opts: { group: 'Galley' } });
    const id = Number(seat.text.match(/New: part (\d+)\./)![1]);
    const { text } = await call(s, 'arrange_in_room', { parts: [id], how: 'row', count: 2, step: [2, 0, 0] });
    const copy = Number(text.match(/New: part (\d+)\./)![1]);
    expect(s.doc!.design.parts.map((p) => p.id)).toContain(copy);
    expect(copy).not.toBe(id);
  });

  it('set_room refuses what a way down has no use for, and take_over_room makes not every room a corridor', async () => {
    const s = await ship();
    await call(s, 'add_room', room('Galley', 0));
    await made(s);
    const before = s.doc!.design;
    await expect(call(s, 'set_room', { room: 'Galley', gravity: { down: 'floor', at: [0, 0, 0] } })).rejects.toThrow(/takes no place, not at/);
    await expect(call(s, 'take_over_room', { all: true, corridor: true })).rejects.toThrow(/by name/);
    expect(s.doc!.design).toBe(before);
  });

  it('delete_room does not guess what becomes of a room made outside Drydock', async () => {
    const s = await ship();
    await made(s);
    await call(s, 'take_over_room', { all: true });
    const before = s.doc!.design;
    await expect(call(s, 'delete_room', { room: 'Cabin' })).rejects.toThrow(/parts: true.*parts: false/s);
    expect(s.doc!.design).toBe(before);
    await call(s, 'delete_room', { room: 'Cabin', parts: false });
    expect(rows(s).map((r) => r.key)).toEqual([null]);
    await call(s, 'undo');
    await call(s, 'delete_room', { room: 'Cabin', parts: true });
    expect(rows(s)).toEqual([]);
    // A room of Drydock's own goes without the question.
    await call(s, 'add_room', room('Galley', 30));
    await call(s, 'delete_room', { room: 'Galley' });
    expect(rows(s)).toEqual([]);
  });

  it("list_rooms says that a newer Drydock's rooms can't be changed, where it would list none", async () => {
    const s = await ship();
    await call(s, 'add_room', room('Galley', 0));
    await call(s, 'save_design', { path: 'Rooms.SoH' });
    const file = join(root, 'Rooms.SoH');
    const { design, text } = splitSoh(new Uint8Array(readFileSync(file)));
    const kept = JSON.parse(text!) as { rooms: { v: number } };
    kept.rooms.v = 2;
    writeFileSync(file, withCompanion(design, JSON.stringify(kept)));
    const t = await ship();
    await call(t, 'open_design', { path: 'Rooms.SoH', discard_changes: true });
    expect((await call(t, 'list_rooms')).text).toMatch(/newer Drydock/);
  });
});

