// SPDX-License-Identifier: MIT
// Openings to space without a door, by Claude's tools: join_rooms through a floor, a ceiling or a wall, with any outline, held at the rim or not, and a ship tried in the bay.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { pathBlocker, type RoomLink, type Vec3 } from '@drydock-soh/core/api';
import { recordsOf } from '../src/tools/room-tool';

let root: string;
beforeEach(() => void (root = mkdtempSync(join(tmpdir(), 'drydock-bay-'))));
afterEach(() => rmSync(root, { recursive: true, force: true }));

const call = (s: Session, name: string, input: unknown = {}) => tools.find((t) => t.name === name)!.handler(s, input);
/** A bay 60 by 100 ft and 30 high, its floor at z 0, in a hull from z -20 to 60. */
async function bay(): Promise<Session> {
  const s = new Session(rootedFiles(root));
  await call(s, 'new_design', { name: 'Carrier' });
  await call(s, 'add_part_of_type', { type: 'Hull', geom: { faces: { shapes: [{ shape: 'box', args: [[-60, -90, -20], [60, 63, 60]] }] } } });
  await call(s, 'add_room', { name: 'Bay', walls: 'plain', light: 'Bright', at: [0, 0, 0], size: [60, 100, 30] });
  return s;
}
const link = (s: Session): RoomLink => Object.values(recordsOf(s.doc!.companion)!.links)[0]! as RoomLink;
const free = (s: Session, a: Vec3, b: Vec3): boolean => pathBlocker(s.doc!.design, a, b) === null;
const held = (s: Session): boolean => link(s).parts.some((p) => p.key === 'rim' && p.part !== null);

describe('open bays', () => {
  it('join_rooms opens a floor to space', async () => {
    const s = await bay();
    const { text } = await call(s, 'join_rooms', { from: 'Bay', to: 'outside', by: 'opening', at: [0, 5, 0], width: 20, height: 40, hold: true });
    expect(text).toMatch(/in the floor at \(0, 5, 0\)/);
    expect(text).not.toMatch(/ladder/);
    expect(link(s).gap).toBeNull();
    expect(held(s)).toBe(true);
    expect(free(s, [0, 5, 15], [0, 5, -40])).toBe(true);
    // Its 40 ft lie along the room's y.
    expect([free(s, [0, 22, 15], [0, 22, -40]), free(s, [15, 5, 15], [15, 5, -40])]).toEqual([true, false]);
    expect((await call(s, 'list_rooms', { room: 'Bay' })).text).toMatch(/20 by 40 ft in the floor at \(0, 5, 0\), people held at its rim/);
  });

  it('takes a ceiling, a wall near by, and an outline seen from above in both', async () => {
    const corners = [[-10, -15], [10, -15], [10, 0], [0, 0], [0, 15], [-10, 15]];
    // Each line starts past the hull's middle, at z 20: the game stops a single move that passes a hull's middle and ends outside it, open or not.
    for (const [at, from, to] of [[[0, 0, 0], 15, -40], [[0, 0, 30], 25, 80]] as [Vec3, number, number][]) {
      const s = await bay();
      await call(s, 'join_rooms', { from: 'Bay', to: 'outside', by: 'opening', at, shape: corners });
      expect(link(s).gap).toBeNull();
      // The foot of the L goes to starboard, its leg to the bow, whichever way one looks through it.
      expect([[5, -8], [-5, 10], [5, 8]].map(([x, y]) => free(s, [x!, y!, from], [x!, y!, to]))).toEqual([true, true, false]);
    }
    const s = await bay();
    // 2 ft before the wall means the wall, unless the floor is asked for.
    await call(s, 'join_rooms', { from: 'Bay', to: 'outside', by: 'opening', at: [0, 48, 0], width: 20, height: 16 });
    expect(free(s, [0, 30, 8], [0, 80, 8])).toBe(true);
    await call(s, 'undo');
    await call(s, 'join_rooms', { from: 'Bay', to: 'outside', by: 'opening', in: 'floor', at: [0, 44, 0], width: 8, height: 8 });
    expect(free(s, [0, 44, 15], [0, 44, -40])).toBe(true);
  });

  it('hold and place are set again on one that is there', async () => {
    const s = await bay();
    await call(s, 'join_rooms', { from: 'Bay', to: 'outside', by: 'opening', at: [0, 0, 0], width: 20, height: 40, hold: false });
    expect(held(s)).toBe(false);
    const [key] = Object.keys(recordsOf(s.doc!.companion)!.links);
    await call(s, 'set_room_joint', { link: key, hold: true });
    expect(held(s)).toBe(true);
    await call(s, 'set_room_joint', { link: key, at: [5, 10, 0], width: 16 });
    expect((await call(s, 'list_rooms', { room: 'Bay' })).text).toMatch(/16 by 40 ft in the floor at \(5, 10, 0\)/);
    expect([free(s, [5, 28, 15], [5, 28, -40]), free(s, [-5, 10, 15], [-5, 10, -40])]).toEqual([true, false]);
  });

  it('says what goes with what', async () => {
    const s = await bay();
    const ask = (more: object) => call(s, 'join_rooms', { from: 'Bay', to: 'outside', by: 'opening', at: [0, 0, 0], ...more });
    const parts = s.doc!.design.parts.length;
    await expect(ask({ by: 'window', hold: true })).rejects.toThrow(/hold/);
    await expect(ask({ shape: [[0, 0], [5, 0], [0, 5]], width: 4 })).rejects.toThrow(/shape/);
    await expect(ask({ sill: 2 })).rejects.toThrow(/sill/);
    await expect(ask({ at: [0, 0, 15] })).rejects.toThrow(/wall, floor or ceiling/);
    expect(s.doc!.design.parts).toHaveLength(parts);
  });

  it('try_ship_in_room gives a place beside the opening, or says that none does', async () => {
    const s = await bay();
    await call(s, 'join_rooms', { from: 'Bay', to: 'outside', by: 'opening', at: [0, 0, 0], width: 20, height: 40 });
    const fits = (await call(s, 'try_ship_in_room', { room: 'Bay', size: [14, 30, 8] })).text;
    expect(fits).toMatch(/Its place: pivot at/);
    expect(fits).toMatch(/way in: .*, then /);
    expect(fits).toMatch(/spare: clear/);
    const long = (await call(s, 'try_ship_in_room', { room: 'Bay', size: [12, 60, 8] })).text;
    expect(long).toMatch(/None of \d+ places/);
    expect(long).toMatch(/not clear.* along the way in/);
    expect(long).not.toMatch(/no door/);
  });
});
