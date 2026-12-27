// SPDX-License-Identifier: MIT
// How high a drawing starts (renderer/interior/land-height.ts): each rule by itself, what comes before what, and the stretches of the pointer's line that the rules go by.
import { describe, expect, it } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import { heightFor, joined, pointedFirst, sectionAt, spansOf, type Along, type Crossing, type Met } from '../src/renderer/interior/land-height';

const part = (id: number, enter: api.Vec3, leave: api.Vec3 | null, more: Partial<Met> = {}): Met => ({ of: { part: id }, enter, leave, floorZ: null, floats: false, ...more });
const room = (id: string, enter: api.Vec3, leave: api.Vec3 | null, more: Partial<Met> = {}): Met => ({ of: { room: id }, enter, leave, floorZ: null, floats: false, ...more });
const ask = (o: Partial<Parameters<typeof heightFor>[0]>): ReturnType<typeof heightFor> => heightFor({ met: [], behind: 0, picked: null, floors: [], reachFt: 3, middleFt: 0, typed: null, ...o });
/** A hull 40 ft high, met on a line that goes down through it. */
const HULL = part(5, [0, 0, 720], [40, 0, 680]);
const picked = (floorZ: number, ...parts: number[]): { floorZ: number; inParts: ReadonlySet<number> } => ({ floorZ, inParts: new Set(parts) });

describe('the height a drawing starts at', () => {
  it("a room's middle lies halfway", () => {
    const h = ask({ met: [HULL], middleFt: 4, round: true });
    expect([h.at, h.z, h.from, h.of]).toEqual([[20, 0, 696], 696, 'hull', { part: 5 }]);
  });
  it("a platform's top lies halfway", () => {
    expect(ask({ met: [HULL] }).at).toEqual([20, 0, 700]);
  });
  it('a corner lies on the pointer’s line at that height, and under its middle where the line has no such height there', () => {
    expect(ask({ met: [HULL], middleFt: 4 }).at).toEqual([24, 0, 696]);
    // Seen from the side.
    expect(ask({ met: [part(5, [0, 0, 700], [40, 0, 700])], middleFt: 4 }).at).toEqual([20, 0, 696]);
    // Seen from below.
    expect(ask({ met: [part(5, [0, 0, 680], [40, 0, 720])], middleFt: 4 }).at).toEqual([16, 0, 696]);
  });
  it('a room that floats is met halfway as well, and one with a floor on its floor', () => {
    expect(ask({ met: [room('room-1', [0, 0, 720], [40, 0, 680], { floats: true })] })).toMatchObject({ z: 700, from: 'floating', of: { room: 'room-1' } });
    expect(ask({ met: [room('room-1', [0, 0, 720], [40, 0, 680], { floorZ: 681 })], middleFt: 4 })).toMatchObject({ z: 681, from: 'room' });
  });
  it('a room that floats goes by no floor of its own', () => {
    expect(ask({ met: [room('room-1', [0, 0, 720], [40, 0, 680], { floorZ: 681, floats: true })] })).toMatchObject({ z: 700, from: 'floating' });
  });
  it('near a floor it is level with that', () => {
    const at = (floors: number[]): number => ask({ met: [HULL], floors }).z;
    expect(at([690, 702.5, 698])).toBe(698);
    expect(at([690])).toBe(700);
    // It is the floor of what is drawn that is level with it, not its middle.
    expect(ask({ met: [HULL], floors: [695], middleFt: 4 }).z).toBe(695);
  });
  it('a second room beside the first is level with it', () => {
    expect(ask({ met: [HULL], picked: picked(684, 5), middleFt: 4 })).toMatchObject({ z: 684, from: 'picked', at: [36, 0, 684] });
    // No hull part there: wherever the pointer meets that floor.
    expect(ask({ picked: picked(684) })).toMatchObject({ z: 684, from: 'picked', at: null, of: null });
    // In a room made of that hull part too.
    expect(ask({ met: [room('room-1', [0, 0, 720], [40, 0, 680], { floats: true, madeOf: [5] })], picked: picked(684, 5) }).z).toBe(684);
  });
  it("in another hull part it isn't", () => {
    expect(ask({ met: [HULL], picked: picked(684), middleFt: 4 })).toMatchObject({ z: 696, from: 'hull' });
  });
  it('T goes to the part behind and round again', () => {
    const met = [part(1, [0, 0, 10], [10, 0, 0]), HULL];
    const at = [0, 1, 2, 3].map((behind) => ask({ met, behind }));
    expect(at.map((h) => h.z)).toEqual([5, 700, 5, 700]);
    expect(at.map((h) => h.more)).toEqual([true, true, true, true]);
    expect(ask({ met: [HULL], behind: 3 })).toMatchObject({ z: 700, more: false });
  });
  it('a typed height counts first', () => {
    const met = [room('room-1', [0, 0, 720], [40, 0, 680], { floorZ: 681 })];
    expect(ask({ met, picked: picked(684, 5), typed: 690 })).toMatchObject({ z: 690, from: 'typed', at: [30, 0, 690], of: { room: 'room-1' } });
    expect(ask({ typed: -12 })).toMatchObject({ z: -12, from: 'typed', at: null });
  });
  it('an empty ship lands at zero', () => {
    expect(ask({})).toEqual({ at: null, z: 0, from: 'zero', of: null, more: false });
    // An open sheet has no inside.
    expect(ask({ met: [part(5, [0, 0, 720], null)] })).toMatchObject({ z: 0, from: 'zero' });
  });
});

const over = (...at: readonly (readonly [number, boolean])[]): Crossing[] => at.map(([x, into]) => ({ at: x, into }));

describe('the stretches of a line in a thing', () => {
  it('are from the way in to the way out, each time it goes through', () => {
    expect(spansOf(over([10, true], [20, false], [40, true], [50, false]), false)).toEqual([[10, 20], [40, 50]]);
  });
  it('count shells that run into each other as one', () => {
    expect(spansOf(over([10, true], [15, true], [20, false], [30, false]), false)).toEqual([[10, 30]]);
  });
  it('begin at an eye that is inside', () => {
    expect(spansOf(over([20, false], [40, true], [50, false]), true)).toEqual([[0, 20], [40, 50]]);
  });
  it('are none in a sheet, from before or behind, and an edge that counts twice changes nothing', () => {
    expect(spansOf(over([10, true]), false)).toEqual([]);
    expect(spansOf(over([10, false]), false)).toEqual([]);
    expect(spansOf(over([10, true], [10, true], [20, false]), false)).toEqual([[10, 20]]);
    expect(spansOf(over([10, true], [20, false], [20, false]), false)).toEqual([[10, 20]]);
  });
  it('are one where they meet', () => {
    expect(joined([[10, 20.05], [0, 5], [20, 30]])).toEqual([[0, 5], [10, 30]]);
  });
});

describe('what is pointed at first', () => {
  const along = (of: Met['of'], from: number, to: number): Along => ({ of, enter: [from, 0, 0], leave: [to, 0, 0], floorZ: null, floats: false, from, to });
  const hull = (id: number, from: number, to: number): Along => along({ part: id }, from, to);
  const inn = (id: string, from: number, to: number): Along => along({ room: id }, from, to);
  const order = (...things: Along[]): (string | number)[] => pointedFirst(things).map((t) => ('room' in t.of ? t.of.room : t.of.part));

  it('is the nearest, and the next along the line comes after it', () => {
    expect(order(hull(2, 50, 90), hull(1, 10, 20))).toEqual([1, 2]);
  });
  it('is the room in a hull before the hull, and the hull comes last', () => {
    expect(order(hull(1, 0, 100), inn('a', 40, 60), inn('b', 70, 90))).toEqual(['a', 'b', 1]);
  });
  it('is the room in a hull of several parts, but no room behind a part that stands alone before it', () => {
    expect(order(hull(1, 0, 10), hull(2, 11, 100), inn('a', 40, 60))).toEqual(['a', 1, 2]);
    expect(order(hull(1, 0, 10), hull(2, 30, 100), inn('a', 40, 60))).toEqual([1, 2, 'a']);
  });
  it('is the platform in a room before the room, and not the room beside it', () => {
    expect(order(inn('dome', 0, 100), inn('platform', 40, 55))).toEqual(['platform', 'dome']);
    expect(order(inn('a', 0, 20), inn('b', 19.95, 40))).toEqual(['a', 'b']);
  });
});

it('the line round a form at a height', () => {
  // A triangle that stands on its edge, and one that lies under the height.
  const lines = sectionAt([0, 0, 0, 10, 0, 0, 0, 0, 10, 0, 0, 0, 1, 0, 0, 0, 1, 0], 5);
  expect(lines).toHaveLength(1);
  expect([...lines[0]!].sort((a, b) => a[0] - b[0])).toEqual([[0, 0, 5], [5, 0, 5]]);
});
