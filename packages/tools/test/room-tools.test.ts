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
import { op, PREVIEW_HELD, type PreviewFrame } from '@drydock-soh/core-rs';
import { fitDone } from '../src/tools/rooms';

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

  it('fit_walked_space says how far a floor is off the ground, and where', async () => {
    const s = await ship();
    // Bumps up to 2.4 ft high every 4 ft, 96 ft square, 100 ft to the right of the middle, and a roof.
    const n = 24;
    const high = (i: number, j: number) => ((i * 7 + j * 13) % 5) * 0.6;
    const points = Array.from({ length: (n + 1) ** 2 }, (_, k) => [100 + 4 * (k % (n + 1)), 4 * Math.floor(k / (n + 1)), high(k % (n + 1), Math.floor(k / (n + 1)))]);
    const floor = Array.from({ length: n * n }, (_, k) => k + Math.floor(k / n)).flatMap((a) => [[a, a + 1, a + n + 2], [a, a + n + 2, a + n + 1]]);
    const mesh = (shape: string) => `api.addPartOfType('Mesh', { faces: { shapes: [{ shape: 'mesh', args: ${shape} }] } }, {}, { group: 'Cave', flatColor: true });`;
    await call(s, 'run_script', { description: 'a cave', code: `${mesh(JSON.stringify([points, floor]))}${mesh('[[[100, 0, 14], [196, 0, 14], [196, 96, 14], [100, 96, 14]], [[3, 2, 1, 0]]]')}return 1;` });
    await call(s, 'add_room', { name: 'Cave', walls: 'none', light: 'Bright', parts: [1, 2] });
    const tried = (await call(s, 'fit_walked_space', { room: 'Cave', try: true })).text!;
    const { text } = await call(s, 'fit_walked_space', { room: 'Cave' });
    // Under the 1.6 ft people notice.
    // The room had no walkable space, so there is none for undo to bring back. The next fit replaces this one.
    expect(text).toMatch(/^The walkable space of Cave is fitted and in place\.\n/);
    expect(text).not.toMatch(/It fits poorly: the floor is rough/);
    expect((await call(s, 'fit_walked_space', { room: 'Cave' })).text).toMatch(/^The walkable space of Cave is fitted and in place; undo brings the old one back\./);
    for (const t of [tried, text!]) {
      const [, off, x, y, z] = t.match(/up to ([\d.]+) ft off the ground at \((-?[\d.]+), (-?[\d.]+), (-?[\d.]+)\)/)!.map(Number);
      expect(off).toBeGreaterThan(0.4);
      // In the ship, on the ground there.
      expect(x).toBeGreaterThan(100);
      expect(x).toBeLessThan(196);
      const [i, j] = [(x! - 100) / 4, y! / 4];
      const [a, b] = [Math.floor(i), Math.floor(j)];
      const [u, v] = [i - a, j - b];
      const ground = u >= v ? high(a, b) + u * (high(a + 1, b) - high(a, b)) + v * (high(a + 1, b + 1) - high(a + 1, b)) : high(a, b) + v * (high(a, b + 1) - high(a, b)) + u * (high(a + 1, b + 1) - high(a, b + 1));
      expect(Math.abs(z! - ground)).toBeLessThan(0.1);
    }
  });

  it('fit_walked_space calls a floor unfinished only from 1.6 ft off on', () => {
    const still = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as Parameters<typeof fitDone>[2];
    const words = (off: number, had = true) => fitDone('Cave', { floorErrorFt: off, floorErrorAt: [1, 2, 3], keptShare: 1, mended: 0, madeFrom: '', poor: off > 0.5 ? ['rough-floor'] : [], shells: [], pieces: [] }, still, had).join('\n');
    expect(words(0.3, false).split('\n')[0]).toBe('The walkable space of Cave is fitted and in place.');
    expect(words(1.7, false).split('\n')[0]).toBe("Cave isn't done: its walkable space doesn't follow the floor. The new one is in place.");
    expect(words(0.3)).toBe("The walkable space of Cave is fitted and in place; undo brings the old one back.\nThe floor people walk on is at most 0.3 ft off the model's, and 100% of the floor they could stand on is kept, in 0 faces.");
    expect(words(0.6)).toBe('The walkable space of Cave is fitted and in place; undo brings the old one back.\nThe floor people walk on is up to 0.6 ft off the ground at (1, 2, 3), and 100% of the floor they could stand on is kept, in 0 faces.');
    expect(words(1.7)).toBe("Cave isn't done: its walkable space doesn't follow the floor. The new one is in place; undo brings the old one back.\nThe floor people walk on is up to 1.7 ft off the ground at (1, 2, 3), and 100% of the floor they could stand on is kept, in 0 faces.\nIt fits poorly: the floor is rough. Drawing the walkable space is better: set_room_shape with an outline and a height.");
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
    await expect(call(s, 'add_room', { ...bare, walls: 'none', inside: [0, 0, 60] })).rejects.toThrow(/is outside the ship/);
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

  it.each([
    ['a new width', { width: 8 }],
    ['a new height', { height: 12 }],
    ['a new path', { path: [[0, 0, 0], [0, 30, 0], [20, 50, 0]] }],
    ['a new roll', { roll_deg: [15] }],
  ] as const)('add_corridor with %s keeps a cross-section of its own', async (_, change) => {
    const s = await ship();
    await call(s, 'add_corridor', { name: 'Hall', path: [[0, 0, 0], [0, 40, 0]], width: 10, height: 10, walls: 'plain' });
    const at = (id: string, to: number) => ({ id, at: to, places: [[0.5, 0], [0.5, 0.6], [0.2, 1]], radii: [0, 0, 0] });
    const shape = { corners: ['a', 'b', 'c'], half: true, smooth: false, sections: [at('s1', 0), at('s2', 1)] };
    const key = rows(s)[0]!.key!;
    await call(s, 'apply_edits', { edits: [{ op: 'editCorridor', args: [key, { ...run(s, 'Hall'), shape }] }] });
    expect(run(s, 'Hall').shape).toEqual(shape);
    await call(s, 'add_corridor', { corridor: 'Hall', ...change });
    // The record holds it in shares of the width, the height and the length, so it grows with them, as in the app.
    expect(run(s, 'Hall').shape).toEqual(shape);
  });

  describe('a corridor that turns over on its way', () => {
    /** An upright room and one whose floor faces `up`, their walls at y 60 and -40 with the floors' middles at `floors`, in a hull. */
    async function twoWays(up: number[], floors: readonly [number[], number[]], apart = 100): Promise<Session> {
      const s = await ship();
      await call(s, 'add_shape', { shape: { primitive: { kind: 'box', sizeFt: [200, 300, 200] } } });
      await call(s, 'add_room', { ...room('Upright', 0), size: [40, 40, 14], at: [floors[0][0], 80, floors[0][2]] });
      await call(s, 'add_room', { ...room('Turned', 0), size: [40, 40, 14], at: [floors[1][0], 40 - apart, floors[1][2]], up });
      return s;
    }
    const from = [0, 60, -7], over = [0, -40, 7], aside = [7, -40, 0], other = [-7, -40, 0];
    const between = (a: number[], b: number[], n: number): number[][] => Array.from({ length: n + 1 }, (_, i) => a.map((x, k) => x + ((b[k]! - x) * i) / n));
    const found = (s: Session): string[] => interiorProblems(s.doc!.design, s.doc!.companion).map((p) => p.id).filter((id) => id !== 'room-turned-unlit');

    it.each([
      ['over in one leg', [0, 0, -1], over, [180], 10, 11],
      ['over in one leg, the other way round', [0, 0, -1], over, [-180], 10, 11],
      ['over in four legs', [0, 0, -1], over, [45, 90, 135, 180], 10, 11],
      ['over in the two legs in the middle', [0, 0, -1], over, [0, 90, 180, 180], 10, 11],
      ['over in four, the other way round', [0, 0, -1], over, [-45, -90, -135, -180], 10, 11],
      ['over, narrow and low', [0, 0, -1], over, [180], 6, 8],
      ['over, higher than it is wide, in two legs', [0, 0, -1], over, [90, 180], 7, 12],
      ['on its side', [-1, 0, 0], aside, [90], 10, 11],
      ['on its other side', [1, 0, 0], other, [-90], 10, 11],
      ['on its side in three legs', [-1, 0, 0], aside, [30, 60, 90], 8, 9],
    ] as const)('%s: open at both floors, and nothing is wrong', async (_, up, to, roll_deg, width, height) => {
      const s = await twoWays([...up], [from, to]);
      const path = between(from, to, roll_deg.length);
      const { text } = await call(s, 'add_corridor', { name: 'Twist', path, width, height, roll_deg: [...roll_deg], walls: 'plain' });
      const links = Object.values(records(s).links);
      expect([links.length, text]).toEqual([2, expect.not.stringMatching(/runs through/)]);
      expect(found(s)).toEqual([]);
      // Each opening is the corridor's whole end, and stands on the floor of its room.
      for (const [l, p, n] of [[links[0]!, from, [0, 0, 1]], [links[1]!, to, up]] as const) {
        const end = l.ends[0] as { room: string; at: readonly number[] }, at = end.at, frame = records(s).rooms[end.room]!.frame as readonly number[];
        const ship = (v: readonly number[], w: number): number[] => [0, 1, 2].map((r) => frame[4 * r]! * v[0]! + frame[4 * r + 1]! * v[1]! + frame[4 * r + 2]! * v[2]! + w * frame[4 * r + 3]!);
        const corners = l.outline.map(({ at: [x, y] }) => ship([0, 1, 2].map((r) => at[4 * r]! * x + at[4 * r + 1]! * y + at[4 * r + 3]!), 1));
        const high = corners.map((c) => c.reduce((sum, v, k) => sum + (v - p[k]!) * n[k]!, 0));
        // One that comes to the wall a little askew ends just before it.
        expect(Math.max(Math.abs(Math.min(...high)), Math.abs(Math.max(...high) - height))).toBeLessThan(0.1);
      }
    });

    const dot = (a: readonly number[], b: readonly number[]): number => a.reduce((sum, x, k) => sum + x * b[k]!, 0);
    /** The middle of the corridor's floor every foot along it, in the ship: the section turns about its own middle, eased along each leg (core-rs, interior/runs.rs). */
    function floorOf(s: Session): number[][] {
      const { frame: f, seen } = Object.values(records(s).rooms).find((r) => r.name === 'Twist') as unknown as { frame: number[]; seen: { run: Run } };
      const { start, legs, height } = seen.run;
      let before = 0;
      return legs.flatMap(({ to, roll = 0 }, i) => {
        const from = i ? legs[i - 1]!.to : start, [dx, dy] = [to[0] - from[0], to[1] - from[1]], flat = Math.hypot(dx, dy), n = Math.ceil(flat);
        const out = Array.from({ length: n }, (_, k) => {
          const t = (k + 1) / n, r = before + roll * t * t * (3 - 2 * t), up = [(dy / flat) * Math.sin(r), (-dx / flat) * Math.sin(r), Math.cos(r)];
          return up.map((u, j) => from[j]! + (to[j]! - from[j]!) * t + ((j === 2 ? 1 : 0) - u) * (height / 2) + f[4 * j + 3]!);
        });
        before += roll;
        return out;
      });
    }
    /** Preview's own person, set down on the first of these places and led from each to the next by turning toward it; `up` is theirs at the start. */
    function walk(s: Session, way: readonly number[][], up: readonly number[]): { rooms: (string | null)[]; farthest: number; at: number[]; up: number[] } {
      const toward = [0, Math.sign(way.at(-1)![1]! - way[0]![1]!), 0] as const;
      const { run: id, frame } = op('preview.enter', { on: s.doc!.design as never, choices: { setting: 'air', powerOn: false, view: 'first', body: null, keys: 'classic', starlight: null }, eye: way[0]!.map((x, k) => x + 5.4 * up[k]!) as never, toward, lookedAt: null, aboard: false });
      let f: PreviewFrame = frame, i = 1, farthest = 0;
      const axis = (k: number): number[] => [f.body[k]!, f.body[4 + k]!, f.body[8 + k]!];
      const rooms = [f.room];
      for (let ticks = 0; ticks < 5000; ticks++) {
        const [right, ahead, own, was] = [axis(0), axis(1), axis(2), axis(3)];
        const off = (): number[] => way[i]!.map((x, k) => x - was[k]!);
        while (i < way.length && Math.hypot(dot(off(), right), dot(off(), ahead)) < 2) i++;
        if (i === way.length) return { rooms, farthest, at: was, up: own };
        const turn = Math.max(-1, Math.min(1, Math.atan2(dot(off(), right), dot(off(), ahead)))) * 10_430;
        f = op('preview.step', { run: id, held: new Uint32Array([ticks < 30 ? 0 : PREVIEW_HELD.forward]), turn: new Int32Array([Math.round(turn)]), look: new Int32Array(1), does: [] });
        if (rooms.at(-1) !== f.room) rooms.push(f.room);
        farthest = Math.max(farthest, Math.hypot(...axis(3).map((x, k) => x - was[k]!)));
      }
      return { rooms: [...rooms, 'never there'], farthest, at: axis(3), up: axis(2) };
    }

    it.each([
      ['over in one leg', [0, 0, -1], over, [180], 10, 11],
      ['over in one leg, the other way round', [0, 0, -1], over, [-180], 10, 11],
      ['over in four legs', [0, 0, -1], over, [45, 90, 135, 180], 10, 11],
      ['over, narrow and low', [0, 0, -1], over, [180], 6, 8],
      ['on its side', [-1, 0, 0], aside, [90], 10, 11],
      ['on its other side in three legs', [1, 0, 0], other, [-30, -60, -90], 8, 9],
    ] as const)('%s: people walk from the floor of one room to that of the other, and back', async (_, up, to, roll_deg, width, height) => {
      const s = await twoWays([...up], [from, to]);
      await call(s, 'add_corridor', { name: 'Twist', path: between(from, to, roll_deg.length), width, height, roll_deg: [...roll_deg], walls: 'plain' });
      const there = [...between([from[0]!, 72, from[2]!], from, 12), ...floorOf(s), ...between(to, [to[0]!, -52, to[2]!], 12)];
      for (const [way, rooms, first, last] of [[there, ['Upright', 'Twist', 'Turned'], [0, 0, 1], up], [[...there].reverse(), ['Turned', 'Twist', 'Upright'], up, [0, 0, 1]]] as const) {
        const w = walk(s, way, first);
        // Never in no room, and never moved by more than a step at once: up onto something, or down off it.
        expect([w.rooms, w.farthest < 0.2]).toEqual([rooms, true]);
        expect([dot(w.at.map((x, k) => x - way.at(-1)![k]!), last), dot(w.up, last)]).toEqual([expect.closeTo(3.15, 0), expect.closeTo(1, 3)]);
      }
    });

    it('what a turned room is not checked for is one line, said once', async () => {
      const s = await twoWays([0, 0, -1], [from, over]);
      const lines = (text: string): string[] => text.split('\n').filter((l) => l.includes('Coverage not checked') || l.includes('more like it'));
      const first = await call(s, 'add_corridor', { name: 'Twist', path: between(from, over, 4), width: 10, height: 11, roll_deg: [45, 90, 135, 180], walls: 'plain' });
      expect(lines(first.text)).toEqual([expect.stringContaining('Coverage not checked: Turned and Twist have turned gravity.')]);
      // All its parts are made again, and the room at its end with them.
      const again = await call(s, 'add_corridor', { corridor: 'Twist', width: 9 });
      expect(lines(again.text)).toEqual([]);
    });

    it.each([['one leg', [180]], ['two legs', [90, 180]]] as const)('in %s: its path as listed, given back, is the same path, and another height leaves its floors where they are', async (_, roll_deg) => {
      const s = await twoWays([0, 0, -1], [from, over]);
      const path = between(from, over, roll_deg.length);
      await call(s, 'add_corridor', { name: 'Twist', path, width: 10, height: 11, roll_deg: [...roll_deg], walls: 'plain' });
      const was = run(s, 'Twist');
      const listed = async (): Promise<number[][]> => [...(await call(s, 'list_rooms', { room: 'Twist' })).text.match(/Path: (.*)/)![1]!.matchAll(/\(([^)]*)\)/g)].map((m) => m[1]!.split(', ').map(Number));
      const first = await listed();
      const rolled = (await call(s, 'list_rooms', { room: 'Twist' })).text;
      expect(rolled).toContain(`Rolled by the end of each leg: ${roll_deg.join(', ')}`);
      // One that bows on its way comes to the walls askew, and ends just before them.
      for (const [k, p] of first.entries()) expect(Math.hypot(...p.map((x, i) => x - path[k]![i]!))).toBeLessThan(roll_deg.length === 1 ? 1e-9 : 0.7);
      await call(s, 'add_corridor', { corridor: 'Twist', path: first, width: 9 });
      expect(run(s, 'Twist')).toEqual({ ...was, width: 9 });
      await call(s, 'add_corridor', { corridor: 'Twist', height: 9 });
      expect(await listed()).toEqual(first);
      expect(found(s)).toEqual([]);
      // Given again, the same turn changes nothing.
      const lower = run(s, 'Twist');
      await call(s, 'add_corridor', { corridor: 'Twist', roll_deg: [...roll_deg] }).catch(() => undefined);
      expect(run(s, 'Twist')).toEqual(lower);
    });

    it.each([['first', 54], ['last', -34]] as const)('one saved with its %s 6 ft turning keeps its line when the width changes, and when its path is given back', async (which, y) => {
      const s = await twoWays([0, 0, -1], [from, over]);
      // The core's own line, level, as 1.0.1 saved it: the floor is the hall's height over it once it has turned over.
      const z = (at: number): number => -7 + (3 * (60 - at)) / 100;
      const legs = [{ id: 'l1', to: [0, y, z(y)], ...(which === 'first' ? { roll: Math.PI } : {}) }, { id: 'l2', to: [0, -40, -4], ...(which === 'last' ? { roll: Math.PI } : {}) }];
      await call(s, 'apply_edits', { edits: [{ op: 'addCorridor', args: [{ run: { start: from, legs, closed: false, width: 10, height: 11 }, name: 'Twist' }] }] });
      const was = run(s, 'Twist');
      expect(Object.keys(records(s).links)).toHaveLength(2);
      await call(s, 'add_corridor', { corridor: 'Twist', width: 9 });
      expect(run(s, 'Twist')).toEqual({ ...was, width: 9 });
      expect([Object.keys(records(s).links).length, found(s)]).toEqual([2, []]);
      const listed = [...(await call(s, 'list_rooms', { room: 'Twist' })).text.match(/Path: (.*)/)![1]!.matchAll(/\(([^)]*)\)/g)].map((m) => m[1]!.split(', ').map(Number));
      await call(s, 'add_corridor', { corridor: 'Twist', path: listed, width: 10 });
      const back = run(s, 'Twist');
      back.legs.forEach((l, i) => l.to.forEach((x, k) => expect(x).toBeCloseTo(was.legs[i]!.to[k]!, 1)));
      expect([Object.keys(records(s).links).length, found(s)]).toEqual([2, []]);
    });

    it('turns over between rooms 7 ft apart', async () => {
      const s = await twoWays([0, 0, -1], [from, over], 7);
      const { text } = await call(s, 'add_corridor', { name: 'Twist', path: [from, [0, 53, 7]], width: 10, height: 11, roll_deg: [180], walls: 'plain' });
      expect([Object.keys(records(s).links).length, found(s)]).toEqual([2, []]);
      expect(text).not.toMatch(/runs through/);
    });

    it('a turn the legs are too short for is refused, and nothing changes', async () => {
      const s = await twoWays([0, 0, -1], [from, over], 15);
      const before = s.doc!.design;
      await expect(call(s, 'add_corridor', { name: 'Twist', path: between(from, [0, 45, 7], 4), width: 10, height: 11, roll_deg: [45, 90, 135, 180], walls: 'plain' })).rejects.toThrow(/too short/);
      expect(s.doc!.design).toBe(before);
    });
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

