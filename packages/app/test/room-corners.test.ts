// SPDX-License-Identifier: MIT
// The corners of a placed room that can be dragged (renderer/interior/hands/room-corners.ts).
import { describe, expect, it } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import * as core from '@drydock-soh/core/api';
import { cornerGoes, cornersOf, holdsTogether, topsOf, turnAt, withCornerAt, withCornerIn, withoutCorner } from '../src/renderer/interior/hands/room-corners';

const HERE: api.Mat4 = [1, 0, 0, 5, 0, 1, 0, 0, 0, 0, 1, 2, 0, 0, 0, 1];
const flat = (z: number): api.Piece['floor'] => ({ z, x: 0, y: 0 });
const box = (id: string, x0: number, x1: number, z: number): api.Piece => ({ id, outline: ([[x0, 0], [x1, 0], [x1, 10], [x0, 10]] as api.Vec2[]).map((at) => ({ at })), floor: flat(z), ceiling: flat(9) });

describe("a placed room's corners", () => {
  it('stand on its floor in the ship, once where two pieces share one', () => {
    const all = cornersOf(HERE, [box('p1', 0, 10, 0), box('p2', 10, 20, 3)]);
    expect(all).toHaveLength(6);
    expect(all.find((c) => c.uv[0] === 10 && c.uv[1] === 0)).toMatchObject({ at: [15, 0, 2], of: [{ piece: 0, i: 1 }, { piece: 1, i: 0 }] });
  });
  it('take every piece that shares the corner along, and leave the rest as it is', () => {
    const pieces = [box('p1', 0, 10, 0), box('p2', 10, 20, 0)];
    const c = cornersOf(HERE, pieces).find((x) => x.of.length === 2)!;
    const now = withCornerAt(pieces, c, [12, -1]);
    expect([now[0]!.outline[1]!.at, now[1]!.outline[0]!.at, now[0]!.outline[0]!.at]).toEqual([[12, -1], [12, -1], [0, 0]]);
    expect(withCornerAt([pieces[0]!], { of: [] }, [0, 0])[0]).toBe(pieces[0]);
  });
  describe('where a section was pulled out of a wall', () => {
    /** 10 by 10 with a bay 4 wide and 3 deep on its wall at x = 10, from y = 3 to 7. */
    const bay: api.Piece = { ...box('p2', 0, 1, 0), outline: ([[10, 3], [13, 3], [13, 7], [10, 7]] as api.Vec2[]).map((at) => ({ at })) };
    const pieces = [box('p1', 0, 10, 0), bay];
    const at = (x: number, y: number) => cornersOf(HERE, pieces).find((c) => c.uv[0] === x && c.uv[1] === y)!;
    const spots = (p: api.Piece): readonly (readonly number[])[] => p.outline.map((o) => o.at.map((v) => Math.round(v * 1000) / 1000 + 0));

    it('its corners at the room slide along the wall, and stay on their side of each other', () => {
      expect(cornerGoes(pieces, at(10, 3), [15, 1])).toEqual([10, 1]);
      expect(cornerGoes(pieces, at(10, 3), [4, 20])).toEqual([10, 6.5]);
      expect(cornerGoes(pieces, at(10, 7), [30, 40])).toEqual([10, 10]);
      expect(cornerGoes(pieces, at(13, 3), [15, 1])).toEqual([15, 1]);
      expect(cornerGoes(pieces, at(0, 0), [-3, -2])).toEqual([-3, -2]);
    });
    it('it goes along with its wall, as it is', () => {
      // The far end of the wall goes out: the wall turns about (10, 0), and the bay with it.
      const now = withCornerAt(pieces, at(10, 10), [20, 10]);
      const h = Math.SQRT1_2;
      expect(spots(now[1]!)[0]).toEqual([10 + 3 * h, 3 * h].map((v) => Math.round(v * 1000) / 1000));
      expect(spots(now[1]!)[3]).toEqual([10 + 7 * h, 7 * h].map((v) => Math.round(v * 1000) / 1000));
      const [a, b] = [now[1]!.outline[0]!.at, now[1]!.outline[1]!.at];
      expect(Math.hypot(a[0] - b[0], a[1] - b[1])).toBeCloseTo(3);
      // A corner of another wall leaves it where it is, and a wall that gets too short pushes it along.
      expect(withCornerAt(pieces, at(0, 10), [-2, 12])[1]).toBe(bay);
      expect(spots(withCornerAt(pieces, at(10, 10), [10, 5])[1]!)).toEqual([[10, 1], [13, 1], [13, 5], [10, 5]]);
    });
    it('no corner goes that holds the two together', () => {
      expect([[10, 3], [10, 7], [10, 0], [10, 10], [13, 3], [0, 0]].map(([x, y]) => holdsTogether(pieces, at(x!, y!)))).toEqual([true, true, true, true, false, false]);
    });
  });
  it('stand at the top of its walls too', () => {
    expect(topsOf(HERE, [box('p1', 0, 10, 0)]).map((c) => c.at[2])).toEqual([11, 11, 11, 11]);
  });
  it('come one more into a wall, also into the piece on its other side, and go again', () => {
    const pieces = [box('p1', 0, 10, 0), box('p2', 10, 20, 0)];
    const now = withCornerIn(pieces, { piece: 0, side: 1, t: 0.25 });
    expect(now.map((p) => p.outline.length)).toEqual([5, 5]);
    expect(now[0]!.outline[2]!.at).toEqual([10, 2.5]);
    expect(now[1]!.outline[4]!.at).toEqual([10, 2.5]);
    const c = cornersOf(HERE, now).find((x) => x.uv[1] === 2.5)!;
    expect(withoutCorner(now, c)).toEqual(pieces);
    expect(withoutCorner([{ ...pieces[0]!, outline: pieces[0]!.outline.slice(0, 3) }], { of: [{ piece: 0, i: 0 }] })).toBeNull();
  });
  it('leave a bent wall its bend', () => {
    const p = { ...box('p1', 0, 10, 0) };
    const bent = { ...p, outline: p.outline.map((o, i) => (i === 0 ? { ...o, bulge: 1 } : o)) };
    const [a, b] = withCornerIn([bent], { piece: 0, side: 0, t: 0.5 })[0]!.outline;
    expect(a!.bulge).toBeCloseTo(Math.SQRT2 - 1);
    expect(b!.bulge).toBeCloseTo(Math.SQRT2 - 1);
    expect(b!.at[0]).toBeCloseTo(5);
    expect(Math.abs(b!.at[1])).toBeCloseTo(5);
  });
  it('are taken by the core, one in a straight wall as well', () => {
    const doc = new core.DesignDocument(core.newDesign('spacecraft', 'T') as never);
    doc.apply(core.commandOf(core.makeRoom({ starter: 'box', size: [20, 10, 8], frame: HERE })));
    const [key, r] = Object.entries(doc.companion.rooms!.rooms)[0]!;
    if (r.seen.kind !== 'pieces') throw new Error('no pieces');
    doc.apply(core.commandOf(core.reshapeRoom(key, { seen: { kind: 'pieces', pieces: withCornerIn(r.seen.pieces, { piece: 0, side: 0, t: 0.5 }) } })));
    const { seen } = doc.companion.rooms!.rooms[key]!;
    expect(seen.kind === 'pieces' && seen.pieces[0]!.outline.length).toBe(5);
  });
});

describe('how sharp a corner is', () => {
  it('a square turns by 90 degrees, a round of 24 sides by 15, and a corner of two pieces by the sharper', () => {
    const square = [box('p1', 0, 10, 0)];
    expect(cornersOf(HERE, square).map((c) => Math.round(turnAt(square, c)))).toEqual([90, 90, 90, 90]);
    const round = [{ ...square[0]!, outline: Array.from({ length: 24 }, (_, i) => ({ at: [Math.cos((i * Math.PI) / 12), Math.sin((i * Math.PI) / 12)] as const })) }];
    expect(cornersOf(HERE, round).map((c) => Math.round(turnAt(round, c)))).toEqual(Array(24).fill(15));
    const two = [square[0]!, round[0]!];
    expect(turnAt(two, { of: [{ piece: 0, i: 0 }, { piece: 1, i: 0 }] })).toBeCloseTo(90, 6);
  });
});
