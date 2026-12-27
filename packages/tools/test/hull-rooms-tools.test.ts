// SPDX-License-Identifier: MIT
// Claude's tools for rooms from hull parts, platforms, a room's edges and a bay's firing point: each is one step, a refusal says why, and what list_rooms gives is where
// a room is now.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { firingPoint, PART_TYPES, platformHeight, roomEdges, roomList, type Companion, type Design, type RoomRecord } from '@drydock-soh/core/api';
import { recordsOf } from '../src/tools/room-tool';

let root: string;
beforeEach(() => void (root = mkdtempSync(join(tmpdir(), 'drydock-hull-rooms-'))));
afterEach(() => rmSync(root, { recursive: true, force: true }));

const call = (s: Session, name: string, input: unknown = {}) => tools.find((t) => t.name === name)!.handler(s, input);
const design = (s: Session): Design => s.doc!.design as unknown as Design;
const companion = (s: Session): Companion => s.doc!.companion as unknown as Companion;
const rows = (s: Session) => roomList(design(s), companion(s));
const rowOf = (s: Session, name: string) => rows(s).find((r) => r.name === name)!;
const record = (s: Session, name: string): RoomRecord => recordsOf(companion(s))!.rooms[rowOf(s, name).key!] as RoomRecord;

/** A ship with one hull box, and its part's id. */
async function hull(min = [-20, -20, 0], max = [20, 20, 20]): Promise<{ s: Session; part: number }> {
  const s = new Session(rootedFiles(root));
  await call(s, 'new_design', { name: 'Pod' });
  await call(s, 'add_part_of_type', { type: 'Hull', geom: { faces: { shapes: [{ shape: 'box', args: [min, max] }] } } });
  return { s, part: s.doc!.design.parts[0]!.id };
}
/** A room that floats, made of the hull box. */
async function pod(): Promise<{ s: Session; part: number }> {
  const made = await hull();
  await call(made.s, 'add_room_from_hull', { part: made.part, name: 'Pod' });
  return made;
}
const platform = (s: Session, more: object = {}) => call(s, 'add_platform', { room: 'Pod', at: [0, 0, 8], name: 'Deck', size: [10, 8], ...more });

describe("Claude's tools for hull rooms and platforms", () => {
  it('add_room_from_hull makes one room in one step', async () => {
    const { s, part } = await hull();
    const before = s.doc!.design.parts;
    const { text } = await call(s, 'add_room_from_hull', { part, name: 'Pod' });
    expect(text).toMatch(/^Made Pod from part /);
    expect(text).toMatch(/weightless/);
    expect(rows(s).map((r) => r.name)).toEqual(['Pod']);
    await call(s, 'undo');
    expect(s.doc!.design.parts).toEqual(before);
  });

  it('add_room_from_hull takes a gravity', async () => {
    const { s, part } = await hull();
    const { text } = await call(s, 'add_room_from_hull', { part, name: 'Pod', gravity: { down: 'flat' } });
    expect(text).toMatch(/down straight down/);
  });

  it('each refusal in its own words, and nothing changes', async () => {
    const { s, part } = await pod();
    const before = s.doc!.design;
    await expect(call(s, 'add_room_from_hull', { part })).rejects.toThrow(/Pod is made from part/);
    await expect(call(s, 'add_room_from_hull', { part: 999 })).rejects.toThrow(/no part 999/);
    expect(s.doc!.design).toBe(before);
    const low = await hull([0, 0, 0], [20, 20, 2]);
    await expect(call(low.s, 'add_room_from_hull', { part: low.part })).rejects.toThrow(/too narrow/);
    expect(rows(low.s)).toEqual([]);
  });

  it('add_platform by size, by outline and as a whole floor, each one step', async () => {
    const shapes = [{ size: [10, 8] }, { size: undefined, outline: [[-5, -4], [5, -4], [0, 4]] }, { size: undefined, whole_floor: true }];
    for (const shape of shapes) {
      const { s } = await pod();
      const before = s.doc!.design.parts;
      const { text } = await platform(s, shape);
      expect(text).toMatch(/^Made Deck, a platform in Pod/);
      expect(rowOf(s, 'Deck')).toMatchObject({ platform: true, within: rowOf(s, 'Pod').key });
      // The pod has no way in yet, which the list says as well.
      expect((await call(s, 'list_rooms')).text).toMatch(/1 room, 1 platform\b[^\n]*\nPod[^\n]*\n {2}Deck[^\n]*platform in Pod/);
      await call(s, 'undo');
      expect(s.doc!.design.parts).toEqual(before);
    }
  });

  it("add_platform doesn't call the barrier in the slab an edge barrier", async () => {
    const { s } = await pod();
    const said = (await platform(s)).text;
    expect(said).toContain('1 barrier in the slab');
    expect(said).not.toContain('edge barrier');
  });

  it('delete_room names the platforms that go with the room', async () => {
    const { s } = await pod();
    await platform(s);
    expect((await call(s, 'delete_room', { room: 'Pod' })).text.split('\n')[0]).toBe('Deleted Pod. Its platform Deck went with it.');
    expect(rows(s)).toEqual([]);
  });

  it('add_platform takes one shape', async () => {
    const { s } = await pod();
    await expect(platform(s, { whole_floor: true })).rejects.toThrow(/one of them/);
    await expect(platform(s, { size: undefined })).rejects.toThrow(/give its shape/);
  });

  it('set_room sets the gravity height of a platform, and of nothing else', async () => {
    const { s } = await pod();
    await platform(s);
    const key = rowOf(s, 'Deck').key!;
    await call(s, 'set_room', { room: 'Deck', gravity_height: 6 });
    expect(platformHeight(design(s), companion(s), key)).toMatchObject({ ft: 6, shown: true });
    await call(s, 'set_room', { room: 'Deck', gravity_height: 'full' });
    expect(platformHeight(design(s), companion(s), key).ft).toBeGreaterThan(6);
    await expect(call(s, 'set_room', { room: 'Deck', gravity_height: 'high' })).rejects.toThrow(/jump_out/);
    await expect(call(s, 'set_room', { room: 'Pod', gravity_height: 6 })).rejects.toThrow(/for a platform/);
  });

  it('set_room_edges holds and opens all of them', async () => {
    const { s } = await pod();
    await platform(s);
    const holds = () => roomEdges(design(s), companion(s), rowOf(s, 'Deck').key!).map((e) => e.holds);
    expect(holds().every((h) => h === 'open')).toBe(true);
    await call(s, 'set_room_edges', { room: 'Deck', edges: ['all'], open: false });
    expect(holds().every((h) => h === 'barrier')).toBe(true);
    await call(s, 'set_room_edges', { room: 'Deck', edges: ['all'], open: true });
    expect(holds().every((h) => h === 'open')).toBe(true);
    await expect(call(s, 'set_room_edges', { room: 'Deck', edges: ['p9.1'], open: true })).rejects.toThrow(/has no edge p9\.1/);
    await expect(call(s, 'set_room_edges', { room: 'Deck', edges: ['all', 'p1.1'], open: true })).rejects.toThrow(/'all' alone/);
  });

  it('set_room_edges says which openings to space are still open, and set_room_joint holds people at them', async () => {
    const { s } = await hull([-40, -40, -4], [40, 40, 40]);
    await call(s, 'add_room', { name: 'Bay', walls: 'plain', light: 'Bright', at: [0, 0, 0], size: [30, 30, 12] });
    await call(s, 'join_rooms', { from: 'Bay', to: 'outside', by: 'opening', in: 'floor', at: [0, 0, 0], width: 10, height: 10 });
    await call(s, 'join_rooms', { from: 'Bay', to: 'outside', by: 'opening', at: [15, 0, 0], width: 6, height: 8 });
    await call(s, 'join_rooms', { from: 'Bay', to: 'outside', by: 'opening', in: 'ceiling', at: [8, 8, 12], width: 4, height: 4 });
    const [floor, wall, ceiling] = Object.entries(recordsOf(companion(s))!.links).filter(([, l]) => l.kind === 'opening').map(([k]) => k) as [string, string, string];
    const hold = async (): Promise<string> => (await call(s, 'set_room_edges', { room: 'Bay', edges: ['all'], open: false })).text;
    const first = await hold();
    expect(first).toMatch(new RegExp(`Still open to space[^\\n]*${floor} in the floor and ${wall} in a wall\\. set_room_joint with hold`));
    expect(first).not.toContain(ceiling);
    await call(s, 'set_room_joint', { link: floor, hold: true });
    const then = await hold();
    expect(then).toContain(`${wall} in a wall`);
    expect(then).not.toContain(floor);
    await call(s, 'set_room_joint', { link: wall, hold: true });
    expect(await hold()).not.toMatch(/Still open/);
    // What the tool says of itself promises no more.
    expect(tools.find((t) => t.name === 'set_room_edges')!.description).toMatch(/rim of an opening to space is no edge: set_room_joint/);
  });

  it('an edge without a name goes by its place in the ship, in what is listed and in what is asked for', async () => {
    const { s, part } = await pod();
    await call(s, 'transform_parts', { ids: [part], matrix: [1, 0, 0, 30, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] });
    await call(s, 'delete_part', { id: part });
    const { text } = await call(s, 'list_rooms', { room: 'Pod' });
    const line = /Nobody is held at: (.*)\./.exec(text)![1]!;
    expect(line).not.toMatch(/\bat\b/);
    const places = line.match(/\([^)]*\)/g)!;
    expect(places).toHaveLength(4);
    // In the ship, where the room is 30 ft to starboard: not in the room's own axes.
    const xs = places.map((p) => Number(p.slice(1).split(',')[0]));
    expect(Math.min(...xs)).toBeGreaterThan(5);
    const chosen = () => record(s, 'Pod').openEdges;
    await call(s, 'set_room_edges', { room: 'Pod', edges: [places[0]!], open: true });
    expect(chosen()).toHaveLength(1);
    await call(s, 'set_room_edges', { room: 'Pod', edges: [chosen()[0]!], open: false });
    expect(chosen()).toEqual([]);
    await expect(call(s, 'set_room_edges', { room: 'Pod', edges: ['(1, 2, 3)'], open: true })).rejects.toThrow(/has no edge \(1, 2, 3\); its edges are \(/);
  });

  it('join_rooms and set_room_joint take a place halfway up the wall of a room from a hull part', async () => {
    const { s } = await hull([-40, -40, 0], [40, 40, 40]);
    await call(s, 'add_room_from_hull', { part: s.doc!.design.parts[0]!.id, name: 'Pod' });
    const { text } = await call(s, 'join_rooms', { from: 'Pod', to: 'outside', by: 'opening', at: [40, 0, 20], width: 6, height: 8 });
    expect(text).toMatch(/^Joined Pod and the outside by an opening, \S+, 6 by 8 ft at \(40, 0, 20\)/);
    const [key] = Object.keys(recordsOf(companion(s))!.links);
    const link = () => recordsOf(companion(s))!.links[key!]!;
    expect(link().gap).toBeNull();
    // A place off the wall means the wall by it.
    await call(s, 'set_room_joint', { link: key, at: [2, 37.5, 25] });
    expect(link().gap).toBeNull();
    const to = (link().ends[0] as { at: readonly number[] }).at;
    expect([to[3], to[7], to[11]].map((x) => Math.round(x! * 10) / 10)).toEqual([2, 40, 25]);
    // In the open there is none, and the way with the foot of a wall is named.
    await expect(call(s, 'join_rooms', { from: 'Pod', to: 'outside', by: 'opening', at: [0, 0, 20] })).rejects.toThrow(/the foot of the nearest wall is at .* sill/);
  });

  it("a platform in a room whose walkable space is somebody's own: what Claude is told works for Claude, and does what it says", async () => {
    const s = new Session(rootedFiles(root));
    await call(s, 'new_design', { name: 'Own' });
    await call(s, 'add_room', { name: 'Hall', walls: 'none', light: 'Bright', at: [0, 0, 0], size: [30, 30, 12] });
    const walked = () => record(s, 'Hall').parts.filter((p) => p.job === 'walked').map((p) => p.part!);
    const put = { room: 'Hall', at: [0, 0, 5], size: [8, 8] };
    const pull = { room: 'Hall', at: [15, 0, 6], out: -6, as: 'platform' };
    // Changed by hand, but not in its shape.
    await call(s, 'set_part_settings', { id: walked()[0], values: { access: 3 } });
    for (const [name, input] of [['add_platform', put], ['pull_room_wall', pull]] as const) {
      await expect(call(s, name, input)).rejects.toThrow(/Ask the user, then give replace_walked.*in the same shape/);
      await expect(call(s, name, input)).rejects.not.toThrow(/Preferences/);
    }
    expect((await call(s, 'pull_room_wall', { ...pull, try: true })).text).toMatch(/would be refused: .*replace_walked/);
    const { text } = await call(s, 'add_platform', { ...put, replace_walked: true });
    expect(text).toMatch(/in the same shape, with the platform cut out/);
    await call(s, 'undo');
    // In another shape a yes would get another space than was agreed to, so it is refused with one too.
    await call(s, 'transform_parts', { ids: walked(), matrix: [0.8, 0, 0, 0, 0, 0.8, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] });
    for (const more of [{}, { replace_walked: true }]) await expect(call(s, 'add_platform', { ...put, ...more })).rejects.toThrow(/another shape.*fix_room with how: 'refit'.*'fit_room'/);
    await expect(call(s, 'apply_edits', { edits: [{ op: 'makeRoom', args: [{ starter: 'box', size: [8, 8, 9], frame: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 5, 0, 0, 0, 1] }, { platform: { in: rowOf(s, 'Hall').key } }] }] })).rejects.toThrow(/fix_room with how: 'refit'/);
    await call(s, 'fix_room', { room: 'Hall', how: 'refit' });
    await call(s, 'add_platform', put);
    expect(rows(s).filter((r) => r.platform)).toHaveLength(1);
  });

  it('a platform on the floor of its room is refused with what works, and one too near the ceiling is made and told', async () => {
    const s = new Session(rootedFiles(root));
    await call(s, 'new_design', { name: 'Floors' });
    await call(s, 'add_room', { name: 'Hall', walls: 'plain', light: 'Bright', at: [0, 0, 0], size: [30, 30, 12] });
    const before = s.doc!.design;
    for (const shape of [{ size: [8, 8] }, { whole_floor: true }]) await expect(call(s, 'add_platform', { room: 'Hall', at: [0, 0, 0], ...shape })).rejects.toThrow(/on the floor of Hall itself.*pull_room_wall with as: 'raised'/);
    expect(s.doc!.design).toBe(before);
    expect((await call(s, 'add_platform', { room: 'Hall', at: [0, 0, 4], size: [8, 8] })).text).not.toMatch(/stand upright/);
    expect((await call(s, 'add_platform', { room: 'Hall', at: [10, 10, 9], size: [6, 6] })).text).toMatch(/only 2\.\d+ ft .* of height, too little to stand upright/);
  });

  it('paint on inner walls that goes is told, whatever takes it', async () => {
    for (const [name, input] of [['set_room', { room: 'Pod', inner_walls: false }], ['push_pull', { id: 1, region: { faces: [0] }, opts: { distance: 3 } }], ['delete_room', { room: 'Pod' }]] as const) {
      const { s, part } = await hull([-40, -40, 0], [40, 40, 40]);
      await call(s, 'add_room_from_hull', { part, name: 'Pod', inner_walls: true });
      const { seen } = record(s, 'Pod');
      const [wall] = seen.kind === 'parts' ? seen.ids : [];
      await call(s, 'paint_faces', { faces: [{ part: wall }], patch: { colorTheme: 5 } });
      const r = await call(s, name, name === 'push_pull' ? { ...input, id: part } : input);
      expect([r.text, ...(r.warnings ?? [])].join('\n'), name).toMatch(/paint on .*Undo brings it back/);
    }
  });

  it('a platform given a name and a light in one call is a room of its own to the game, and nothing else is said', async () => {
    const { s } = await pod();
    await platform(s);
    const { text } = await call(s, 'set_room', { room: 'Deck', name: 'Garden', light: 'Dim' });
    expect(text).not.toMatch(/one room, with one light/);
    expect(record(s, 'Garden').light[0]!.group).not.toBe(record(s, 'Pod').light[0]!.group);
  });

  it('set_firing_point, and back to the station', async () => {
    const s = new Session(rootedFiles(root));
    await call(s, 'new_design', { name: 'Gunboat' });
    await call(s, 'add_room', { name: 'Fire', walls: 'plain', light: 'Bright', at: [0, 0, 0], size: [20, 20, 10] });
    await call(s, 'add_station_or_berth', { room: 'Fire', kind: 'station', type: 'StationFireControl', at: [0, 5, 4], facing_deg: 270 });
    const station = s.doc!.design.parts.find((p) => p.type === PART_TYPES.StationFireControl)!.id;
    await call(s, 'set_firing_point', { station, at: [0, 60, 5] });
    expect(firingPoint(design(s), companion(s), station)).toMatchObject({ at: [0, 60, 5], atStation: false, part: null });
    expect((await call(s, 'get_part', { id: station })).text).toMatch(/Firing point \(0, 60, 5\), in open space/);
    await call(s, 'set_firing_point', { station, at_station: true });
    expect(firingPoint(design(s), companion(s), station).atStation).toBe(true);
    await expect(call(s, 'set_firing_point', { station })).rejects.toThrow(/one of the two/);
  });

  it('add_station_or_berth takes a firing point in the same step', async () => {
    const s = new Session(rootedFiles(root));
    await call(s, 'new_design', { name: 'Gunboat' });
    await call(s, 'add_room', { name: 'Fire', walls: 'plain', light: 'Bright', at: [0, 0, 0], size: [20, 20, 10] });
    const before = s.doc!.design.parts;
    const { text } = await call(s, 'add_station_or_berth', { room: 'Fire', kind: 'station', type: 'StationFireControl', at: [0, 5, 4], facing_deg: 270, firing_point: [0, 60, 5] });
    expect(text).toMatch(/Firing point \(0, 60, 5\)/);
    await call(s, 'undo');
    expect(s.doc!.design.parts).toEqual(before);
  });

  it('pull_room_wall makes a platform in a room that floats', async () => {
    const { s } = await pod();
    await call(s, 'add_room', { name: 'Hall', walls: 'plain', light: 'Bright', at: [40, 0, 0], size: [20, 20, 10] });
    await call(s, 'set_room', { room: 'Hall', gravity: { down: 'none' } });
    const { text } = await call(s, 'pull_room_wall', { room: 'Hall', of: 'p1.1', stretch: [-4, 4], out: -6, as: 'platform' });
    expect(text).toMatch(/platform/);
    expect(rows(s).filter((r) => r.platform)).toHaveLength(1);
  });

  it('hull_distance is kept, from add_room_from_hull and from set_room', async () => {
    const { s, part } = await hull();
    await call(s, 'add_room_from_hull', { part, name: 'Pod', hull_distance: 3 });
    expect(record(s, 'Pod').walked).toMatchObject({ kind: 'filled', insetFt: 3 });
    await call(s, 'set_room', { room: 'Pod', hull_distance: 2 });
    expect(record(s, 'Pod').walked).toMatchObject({ kind: 'filled', insetFt: 2 });
  });

  it('pull_room_wall takes a wall of a hull part by a place on it', async () => {
    const { s } = await pod();
    const before = s.doc!.design;
    await expect(call(s, 'pull_room_wall', { room: 'Pod', of: 'hull', out: 10 })).rejects.toThrow(/\bat\b/);
    await expect(call(s, 'pull_room_wall', { room: 'Pod', of: 'p1.1', out: 10 })).rejects.toThrow(/\bat\b/);
    expect(s.doc!.design).toBe(before);
    await call(s, 'pull_room_wall', { room: 'Pod', at: [20, 0, 4], out: 15 });
    expect(rows(s)).toHaveLength(2);
  });

  it('list_rooms gives the middle a room has after a resize', async () => {
    const s = new Session(rootedFiles(root));
    await call(s, 'new_design', { name: 'Sizes' });
    await call(s, 'add_room', { name: 'Galley', walls: 'plain', light: 'Bright', at: [0, 0, 0], size: [12, 12, 9] });
    await call(s, 'resize_room', { room: 'Galley', side: 'front', by: 10 });
    expect((await call(s, 'list_rooms')).text).toMatch(/middle \(0, 5, 0\)/);
    expect((await call(s, 'list_rooms', { room: 'Galley' })).text).toMatch(/middle \(0, 5, 0\)/);
  });

  it('a room from a hull part says how far from the hull people stop, and takes inner walls', async () => {
    const { s } = await pod();
    expect((await call(s, 'list_rooms', { room: 'Pod' })).text).toMatch(/people stop up to [\d.]+ ft from the hull; no walls of its own/);
    await call(s, 'set_room', { room: 'Pod', inner_walls: true });
    expect((await call(s, 'list_rooms', { room: 'Pod' })).text).toMatch(/; walls of its own/);
    expect(record(s, 'Pod').seen.kind).toBe('parts');
  });
});
