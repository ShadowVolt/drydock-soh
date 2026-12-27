// SPDX-License-Identifier: MIT
// A room seen from above (worker/interior/room-plan.ts), on the real core: rectangles, rooms of several
// pieces, a corridor, a room that was only found, and twins. And Make It Glow, whose edits the worker makes.
import { expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { sizeEdits } from '../src/renderer/interior/column/room-size';
import type { RoomListRow, RoomView } from '../src/shared/interior-protocol';
import { boundary } from '../src/worker/interior/room-plan';
import { checksWords, roomRows, roomsView, roomView } from '../src/worker/interior/rooms';

const at = (x: number, y: number, z: number, deg = 0): api.Mat4 => {
  const [c, s] = [Math.round(Math.cos((deg * Math.PI) / 180) * 1e9) / 1e9, Math.round(Math.sin((deg * Math.PI) / 180) * 1e9) / 1e9];
  return [c, -s, 0, x, s, c, 0, y, 0, 0, 1, z, 0, 0, 0, 1];
};

function ship(...edits: api.Edit[]) {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'First Ship') as never);
  doc.apply(api.commandOf(api.addPartOfType('Hull', { faces: api.box([-60, -80, -10], [60, 80, 30]) })));
  for (const e of edits) doc.apply(api.commandOf(e));
  const on = () => ({ design: doc.design, companion: doc.companion }) as never;
  const rows = (): readonly RoomListRow[] => roomRows(on(), api.roomList(doc.design as never, doc.companion as never));
  return { doc, on, rows, row: (name: string) => rows().find((r) => r.name === name)! };
}
const rect = (id: string, [x0, y0, x1, y1]: readonly number[], top = 9): api.Piece =>
  ({ id, outline: [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map((p) => ({ at: p })), floor: { z: 0, x: 0, y: 0 }, ceiling: { z: top, x: 0, y: 0 } }) as never;
const plain = { surfaces: { floor: 'plain', walls: 'plain', ceiling: 'plain' } } as const;

it('a rectangle is one outline in the ship, however its frame is turned', () => {
  const s = ship(api.makeRoom({ starter: 'box', size: [10, 20, 9], frame: at(5, 7, 1) }, { name: 'Cabin' }), api.makeRoom({ starter: 'box', size: [10, 20, 9], frame: at(-30, 0, 1, 90) }, { name: 'Mess' }));
  const span = (name: string): number[] => {
    const { outlines } = s.row(name).plan!;
    expect(outlines).toHaveLength(1);
    const [xs, ys] = [0, 1].map((k) => outlines[0]!.map((p) => p[k]!)) as [number[], number[]];
    return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
  };
  expect(span('Cabin')).toEqual([0, -3, 10, 17].map((x) => expect.closeTo(x, 6)));
  expect(span('Mess')).toEqual([-40, -5, -20, 5].map((x) => expect.closeTo(x, 6)));
  const cabin = s.row('Cabin').plan!;
  expect([cabin.floorZ, cabin.heightFt, cabin.areaFt2]).toEqual([1, 9, 200].map((x) => expect.closeTo(x, 6)));
});

it('two pieces that meet have one outline, with no wall between them', () => {
  const s = ship(api.makeRoom({ seen: { kind: 'pieces', pieces: [rect('p1', [0, 0, 26, 12]), rect('p2', [0, 12, 11, 27])] } as never, frame: at(0, 0, 0) }, { name: 'Mess' }));
  const { outlines, areaFt2 } = s.row('Mess').plan!;
  expect(outlines).toHaveLength(1);
  expect(outlines[0]).toHaveLength(6);
  expect(areaFt2).toBeCloseTo(26 * 12 + 11 * 15, 6);
});

it('a room bent up into a ring is as large as the wall it is walked on, and one on its side as its own floor', () => {
  const s = ship(api.makeRoom({ starter: 'box', size: [60, 12, 8], frame: at(0, 0, 0) }, { name: 'Ring' }));
  const e = s.on() as unknown as { design: api.Design; companion: api.Companion };
  const g = api.roomGrab(e.design, e.companion, { at: [0, 0, 0], toward: [0, 0, 1], nearFt: 0, room: 'room-1', of: 'l1' })!;
  s.doc.apply(api.commandOf(api.pullRoom(g, { bendDeg: [0, 360] })));
  // The floor keeps its length; a ring of flat stretches comes out a little under or over it.
  expect(Math.abs(s.row('Ring').plan!.areaFt2 / (60 * 12) - 1)).toBeLessThan(0.05);
  const t = ship(api.makeRoom({ starter: 'box', size: [10, 20, 9], frame: [0, 0, 1, 0, 0, 1, 0, 0, -1, 0, 0, 20, 0, 0, 0, 1] }, { name: 'Side' }));
  expect(t.row('Side').plan!.areaFt2).toBeCloseTo(200, 6);
});

it('a hole in a floor is an outline of its own, and no part of its area', () => {
  const ring = boundary([[[0, 0], [9, 0], [9, 3], [0, 3]], [[0, 6], [9, 6], [9, 9], [0, 9]], [[0, 3], [3, 3], [3, 6], [0, 6]], [[6, 3], [9, 3], [9, 6], [6, 6]]]);
  expect(ring.map((l) => l.length)).toEqual([4, 4]);
});

it('a corridor is as wide as its path says, along all of it', () => {
  const run = { start: [0, 0, 0], legs: [{ id: 'l1', to: [30, 0, 0] }, { id: 'l2', to: [30, 20, 0] }], closed: false, width: 6, height: 8 };
  const { areaFt2, outlines, heightFt } = ship(api.makeRoom({ seen: { kind: 'run', run } as never, frame: at(-20, -10, 0) }, { name: 'Hallway', corridor: true })).row('Hallway').plan!;
  // Two legs of 30 and 20 ft along the middle, the corner between them square.
  expect(areaFt2).toBeCloseTo(6 * 50, 6);
  expect([outlines.length, outlines[0]!.length]).toEqual([1, 6]);
  expect(heightFt).toBeCloseTo(8, 6);
});

it('a room Drydock only found is seen by the floor people walk on in it, and can’t be moved by its walls', () => {
  const s = ship(api.makeRoom({ starter: 'box', size: [10, 20, 9], frame: at(5, 7, 1) }, { name: 'Cabin' }));
  const walked = s.row('Cabin').parts;
  const c = walked.flatMap((id) => (api.getPart(s.doc.design as never, id)!.faces as api.Face[]).flatMap((f) => f.tris.flatMap((t) => t.map((q) => q.pos))));
  const span = (k: 0 | 1 | 2): number => Math.max(...c.map((p) => p[k])) - Math.min(...c.map((p) => p[k]));
  const found = roomRows({ design: s.doc.design, companion: api.EMPTY_COMPANION } as never, api.roomList(s.doc.design as never, api.EMPTY_COMPANION)).find((r) => r.key === null)!;
  expect(found.plan).toMatchObject({ twin: null });
  expect(found.plan!.outlines).toHaveLength(1);
  expect(found.plan!.areaFt2).toBeCloseTo(span(0) * span(1), 2);
  expect(found.plan!.heightFt).toBeCloseTo(span(2), 3);
});

it('a room for looks has none', () => {
  const s = ship(api.makeRoom({ seen: { kind: 'pieces', pieces: [rect('p1', [0, 0, 8, 8])] } as never, walked: null, frame: at(0, 0, 0) }, { name: 'Alcove' }));
  expect(s.row('Alcove').plan).toBeNull();
});

it('twins name each other', () => {
  const s = ship(api.makeRoom({ starter: 'box', size: [10, 20, 9], frame: at(15, 0, 0) }, { ...plain, name: 'Cabin', twin: true }));
  const [a, b] = [s.row('Cabin, starboard'), s.row('Cabin, port')];
  expect([a.plan!.twin, b.plan!.twin]).toEqual([b.id, a.id]);
});

it('Make It Glow is one step for all rooms named', () => {
  const s = ship(...['Cabin', 'Mess'].map((name, i) => api.makeRoom({ starter: 'box', size: [10, 20, 9], frame: at(20 * i, 0, 0) }, { ...plain, name })));
  // As rooms made before are.
  for (const r of s.rows()) s.doc.apply(api.commandOf(api.setRoom(r.key!, { ceilingGlows: false })));
  const dark = () => roomsView(s.on()).problems.filter((p) => p.problem.id === 'room-dark-ceiling');
  const [one, ...more] = dark();
  expect(more).toEqual([]);
  expect(one!.rooms).toEqual(s.rows().map((r) => r.id));
  expect(one!.mend.map((m) => [m.by, m.edits.length])).toEqual([['setRoom', 2]]);
  for (const e of one!.mend[0]!.edits) s.doc.apply(api.commandOf(e));
  expect(dark()).toEqual([]);
});

it('the middle after a typed size, turned and not, is the middle of the floor that is there', () => {
  for (const deg of [0, 90]) {
    const s = ship(api.makeRoom({ starter: 'box', size: [20, 20, 9], frame: at(10, 5, 1, deg) }, { name: 'Cabin' }));
    const view = (): RoomView => roomView(s.on(), 'room-1');
    expect(view().middle).toEqual([10, 5, 1].map((x) => expect.closeTo(x, 6)));
    for (const e of sizeEdits(view(), [40, 60, 9])) s.doc.apply(api.commandOf(e));
    const { outlines, floorZ } = s.row('Cabin').plan!;
    const half = (k: 0 | 1): number => (Math.min(...outlines[0]!.map((p) => p[k]!)) + Math.max(...outlines[0]!.map((p) => p[k]!))) / 2;
    const { middle, frame } = view();
    expect(middle).toEqual([half(0), half(1), floorZ].map((x) => expect.closeTo(x, 6)));
    // One side moved, so the point the drawing began at is not the middle any more.
    expect(Math.hypot(middle[0] - frame[3]!, middle[1] - frame[7]!)).toBeGreaterThan(1);
  }
});

it("a check's problem carries its room and the way out of it", () => {
  const s = ship(api.makeRoom({ starter: 'box', size: [10, 20, 9], frame: at(5, 7, 1) }, { name: 'Cabin' }));
  const problem = { id: 'walked-stacked', severity: 'warning', title: 'Two shells stand on one another', detail: '', fix: '', parts: s.row('Cabin').parts, repair: 'refitWalked' } as unknown as api.Problem;
  const [said] = checksWords(s.on(), [problem]);
  expect(said!.about).toMatchObject({ rooms: ['room-1'], link: null, mend: [{ by: 'refitWalked' }] });
});
