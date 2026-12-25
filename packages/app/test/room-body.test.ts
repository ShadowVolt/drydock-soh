// SPDX-License-Identifier: MIT
// Tab on a room: what edit mode opens on, the net it works on, and how the first change goes out (renderer/interior/hands/edit-room.ts, model/body/room-net.ts, body-state.ts).
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../src/shared/text';
import type { InteriorDeps } from '../src/renderer/interior/deps';
import { roomToEdit } from '../src/renderer/interior/hands/edit-room';
import { BodyState } from '../src/renderer/model/body/body-state';
import { keptRoomOf, nearAreas, roomPartOf, seenOf } from '../src/renderer/model/body/room-net';
import { takesSymmetry, turnSymmetry } from '../src/renderer/model/symmetry-switch';
import type { DocumentHost } from '../src/renderer/worker-host';
import { loopHost } from './helpers/loop-host';

const box = (): api.Edit => api.makeRoom({ starter: 'box', size: [12, 16, 10] }, { name: 'Cabin' });
async function open(first: api.Edit = box()): Promise<{ host: DocumentHost; key: string; state: BodyState; deps: InteriorDeps }> {
  const host = await loopHost(api.saveDesign(api.newDesign('spacecraft', 'T')));
  await host.edit('room', [first]);
  const key = Object.keys(host.companion.rooms!.rooms)[0]!;
  const deps = { host: () => host, state: { activeRoom: key, row: () => null } } as unknown as InteriorDeps;
  return { host, key, deps, state: new BodyState({ host: () => host }) };
}
const kind = (h: DocumentHost, key: string): string => h.companion.rooms!.rooms[key]!.seen.kind;

describe('Tab on a room', () => {
  it('opens its Room part with the net it would have, and changes nothing by that', async () => {
    const { host, key, deps, state } = await open();
    const t = roomToEdit(deps);
    expect(t).toEqual({ part: roomPartOf(host.companion.rooms!.rooms[key]!) });
    const { part } = t as { part: number };
    state.follow(part);
    expect(state.subject).toEqual({ part, cut: null });
    expect([state.shape!.points.length, state.shape!.lines.length, state.shape!.areas.length]).toEqual([8, 12, 6]);
    expect(kind(host, key)).toBe('pieces');
    state.follow(null);
    expect(kind(host, key)).toBe('pieces');
  });

  it('sends roomToBody with the first change alone, as one step, and undo brings the outline back', async () => {
    const { host, key, deps, state } = await open();
    const { part } = roomToEdit(deps) as { part: number };
    state.follow(part);
    const wall = state.shape!.areas.at(-1)!.id;
    const pull = [api.pushPull(part, { areas: [wall] }, { distance: -2 })];
    const out = state.commits(pull);
    expect(out.map((e) => e.op)).toEqual(['roomToBody', 'pushPull']);
    await host.edit(state.step('Push-pull'), out);
    expect(kind(host, key)).toBe('body');
    state.follow(part);
    expect(state.subject).toEqual({ part, cut: null });
    expect(state.shape!.areas.some((a) => a.id === wall)).toBe(true);
    expect(state.commits(pull)).toBe(pull);
    await host.undo();
    expect(kind(host, key)).toBe('pieces');
    state.follow(part);
    expect(state.shape!.points).toHaveLength(8);
  });

  it('takes the header\'s Symmetry without a question, and the first change is on both sides', async () => {
    const { host, key, deps, state } = await open();
    const { part } = roomToEdit(deps) as { part: number };
    const never = (): Promise<number> => Promise.reject(new Error('it asked'));
    expect(takesSymmetry(host.design, host.companion, part)).toBe(true);
    expect(await turnSymmetry(host, part, 'x', never)).toBe('on');
    expect(host.companion.symmetry[String(part)]).toMatchObject({ axis: 'x', at: 0 });
    state.follow(part);
    const at = new Map(state.shape!.points.map((p) => [p.id, p.at]));
    const xs = (s: api.BodyShape): number[] => [...new Set(s.points.map((p) => Math.round(p.at[0] * 1e6) / 1e6))].sort((a, b) => a - b);
    const [low, high] = [xs(state.shape!)[0]!, xs(state.shape!).at(-1)!];
    const wall = state.shape!.areas.find((a) => a.ring.every((p) => Math.abs(at.get(p)![0] - high) < 1e-6))!.id;
    const pull = api.handEdits([api.moveElements(part, { areas: [wall] }, api.translation([3, 0, 0]))], host.companion);
    await host.edit(state.step('Move'), state.commits(pull));
    expect(kind(host, key)).toBe('body');
    expect(xs(api.netOfRoom(host.design, host.companion, key)!)).toEqual([low - 3, high + 3]);
    expect(await turnSymmetry(host, part, null, never)).toBe('off');
    expect(host.companion.symmetry[String(part)]).toBeUndefined();
  });

  it('says why where there is nothing to open, and leaves a Mesh part alone', async () => {
    const { host, deps } = await open();
    expect(roomToEdit({ ...deps, state: { activeRoom: null } } as unknown as InteriorDeps)).toBeNull();
    expect(keptRoomOf(host.companion, 999_999)).toBeNull();
    expect(TEXT.interior.shapeRoom.hallway).not.toBe('');
  });
});

describe('the walls between the viewer and the room', () => {
  it('are those that turn their backs, with the points and lines of no other', () => {
    // A floor that looks up and a wall beside it that looks along +x, into the room.
    const at: api.Vec3[] = [[0, 0, 0], [4, 0, 0], [4, 4, 0], [0, 4, 0], [0, 0, 3], [0, 4, 3]];
    const rings = [[0, 1, 2, 3], [0, 3, 5, 4]];
    // As stored faces, clockwise from the side they show.
    const tris = rings.flatMap((r, f) => [[r[0]!, r[2]!, r[1]!], [r[0]!, r[3]!, r[2]!]].map((t) => ({ f, t })));
    const view = { positions: Float32Array.from(tris.flatMap(({ t }) => t.flatMap((i) => [...at[i]!]))), area: Uint32Array.from(tris.map(({ f }) => f)) } as unknown as api.BodyView;
    const edges: [number, number][] = [[0, 1], [1, 2], [2, 3], [0, 3], [3, 5], [4, 5], [0, 4]];
    const t = { points: at, edges, faces: rings } as unknown as Parameters<typeof nearAreas>[0];
    const outside = nearAreas(t, view, { at: [-10, 2, 5] });
    expect([...outside.areas]).toEqual([1]);
    // What the wall shares with the floor stays.
    expect([0, 3, 4, 5].map((i) => outside.isNear('points', i))).toEqual([false, false, true, true]);
    expect([outside.isNear('edges', 3), outside.isNear('edges', 5)]).toEqual([false, true]);
    // A loop over both takes the floor alone, and of the lines those that the floor has.
    expect(seenOf([7, 9], [9, 7], 'faces', outside)).toEqual([0]);
    expect(seenOf([20, 21, 22, 23, 24, 25, 26], [23, 25, 26], 'edges', outside)).toEqual([3]);
    expect(seenOf([7, 9], [9, 7], 'faces', null)).toEqual([0, 1]);
    expect([...nearAreas(t, view, { at: [2, 2, 2] }).areas]).toEqual([]);
    expect([...nearAreas(t, view, { toward: [-1, 0, 0.5] }).areas]).toEqual([1]);
  });
});
