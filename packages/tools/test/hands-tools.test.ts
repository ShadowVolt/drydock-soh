// SPDX-License-Identifier: MIT
// Claude's tools for rooms by hand (src/tools/hands.ts): a pull is the mouse's, a try changes nothing, and what is refused leaves the ship as it was.
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { linkedWith, roomGrab, roomList } from '@drydock-soh/core/api';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { Session } from '../src/session';
import { recordsOf } from '../src/tools/room-tool';

let root: string;
beforeEach(() => void (root = mkdtempSync(join(tmpdir(), 'drydock-hands-'))));
afterEach(() => rmSync(root, { recursive: true, force: true }));

const call = (s: Session, name: string, input: unknown = {}) => tools.find((t) => t.name === name)!.handler(s, input);
async function ship(): Promise<Session> {
  const s = new Session(rootedFiles(root));
  await call(s, 'new_design', { name: 'Hands' });
  await call(s, 'add_room', { name: 'Hall', walls: 'plain', light: 'Bright', at: [0, 0, 0], size: [30, 24, 10] });
  return s;
}
const names = (s: Session): string[] => roomList(s.doc!.design, s.doc!.companion).map((r) => r.name);
const records = (s: Session) => recordsOf(s.doc!.companion)!;
const keyOf = (s: Session, name: string): string => roomList(s.doc!.design, s.doc!.companion).find((r) => r.name === name)!.key!;

describe("Claude's hands on rooms", () => {
  it('pull_room_wall says what it would make, then makes it in one step', async () => {
    const s = await ship();
    const wall = { room: 'Hall', of: 'p1.1', stretch: [-4, 4], out: 30 };
    const before = s.doc!.design;
    const tried = await call(s, 'pull_room_wall', { ...wall, try: true });
    expect(tried.text).toMatch(/^Only tried, nothing was changed\. It would be: hallway/);
    expect(s.doc!.design).toBe(before);
    const { text } = await call(s, 'pull_room_wall', wall);
    expect(text).toMatch(/^Pulled p1\.1 of Hall: hallway\. New: /);
    expect(names(s)).toHaveLength(2);
    const links = Object.values(records(s).links);
    expect(links.map((l) => [l.kind, l.gap])).toEqual([['opening', null]]);
    await call(s, 'undo');
    expect(names(s)).toEqual(['Hall']);
  });

  it("pull_room_wall with try says what the pull itself would come to, and as: 'platform' names the low step", async () => {
    const s = await ship();
    const wall = { room: 'Hall', at: [15, 0, 4], out: -6, as: 'platform' };
    const free = await call(s, 'pull_room_wall', { ...wall, try: true });
    expect(free.text).toMatch(/It would be: platform\..*'raised'/);
    expect((await call(s, 'pull_room_wall', wall)).text).toMatch(/: platform\..*'raised'/);
    const before = s.doc!.design;
    const taken = await call(s, 'pull_room_wall', { ...wall, try: true });
    expect(taken.text).toMatch(/^Only tried, nothing was changed\. It would be refused: .*two platforms can't be in one place/);
    expect(s.doc!.design).toBe(before);
    await expect(call(s, 'pull_room_wall', wall)).rejects.toThrow(/two platforms can't be in one place/);
  });

  it("apply_edits and run_script say what as: 'platform' means too", async () => {
    for (const name of ['apply_edits', 'run_script']) {
      const s = await ship();
      const grab = roomGrab(s.doc!.design, s.doc!.companion, { room: keyOf(s, 'Hall'), at: [15, 0, 4], toward: [-15, 0, -3], nearFt: 0.5 })!;
      const to = { by: grab.out.map((x) => x * -6), as: 'platform' };
      const r = await call(s, name, name === 'apply_edits' ? { edits: [{ op: 'pullRoom', args: [grab, to] }] } : { description: 'pull', code: 'api.pullRoom(values.grab, values.to);', values: { grab, to } });
      expect(r.warnings?.join(' '), name).toMatch(/The low step is as: 'raised'/);
    }
  });

  it('pull_room_wall raises a part of the floor', async () => {
    const s = await ship();
    const { text } = await call(s, 'pull_room_wall', { room: 'Hall', at: [15, 0, 2], stretch: [-4, 4], out: -6, as: 'raised' });
    expect(text).toMatch(/of Hall: raised\./);
    const { seen } = records(s).rooms[keyOf(s, 'Hall')]!;
    expect(seen.kind === 'pieces' && seen.pieces.some((p) => Math.abs(p.floor.z - 2) < 0.01)).toBe(true);
  });

  it('pull_room_wall takes a place on the wall as well, and refuses what it cannot tell', async () => {
    const s = await ship();
    await call(s, 'pull_room_wall', { room: 'Hall', at: [15, 0, 5], whole: true, out: 3 });
    expect(names(s)).toEqual(['Hall']);
    const before = s.doc!.design;
    await expect(call(s, 'pull_room_wall', { room: 'Hall', out: 3 })).rejects.toThrow(/of, or give a place/);
    await expect(call(s, 'pull_room_wall', { room: 'Hall', of: 'p1.1' })).rejects.toThrow(/how far/);
    await expect(call(s, 'pull_room_wall', { room: 'Hall', of: 'p9.1', out: 3 })).rejects.toThrow(/has no p9\.1/);
    await expect(call(s, 'pull_room_wall', { room: 'Hall', of: 'p1.1', out: 3, by: [1, 0, 0] })).rejects.toThrow(/not both/);
    expect(s.doc!.design).toBe(before);
  });

  it('duplicate_rooms and array_rooms make linked copies, and unlink lets go of one', async () => {
    const s = await ship();
    await call(s, 'duplicate_rooms', { rooms: ['Hall'], by: [60, 0, 0] });
    expect(names(s)).toHaveLength(2);
    expect(linkedWith(s.doc!.companion, keyOf(s, 'Hall'))).toEqual([]);
    await call(s, 'undo');
    await call(s, 'array_rooms', { rooms: ['Hall'], count: 4, step: [40, 0, 0] });
    expect(names(s)).toHaveLength(4);
    expect(linkedWith(s.doc!.companion, keyOf(s, 'Hall'))).toHaveLength(3);
    await call(s, 'duplicate_rooms', { rooms: ['Hall'], unlink: true });
    expect(linkedWith(s.doc!.companion, keyOf(s, 'Hall'))).toEqual([]);
    await expect(call(s, 'duplicate_rooms', { rooms: ['Hall'], unlink: true })).rejects.toThrow(/no linked copies/);
    await expect(call(s, 'array_rooms', { rooms: ['Hall'], count: 4 })).rejects.toThrow(/step for a row or through for a ring/);
  });

  it('convert_room_to_shape keeps the room and says which part the hull tools take', async () => {
    const s = await ship();
    const { text } = await call(s, 'convert_room_to_shape', { room: 'Hall' });
    expect(text).toMatch(/^Hall is a body now\. The hull's tools take it as part \d+\./);
    expect(records(s).rooms[keyOf(s, 'Hall')]!.seen.kind).toBe('body');
    expect(names(s)).toEqual(['Hall']);
  });
});
