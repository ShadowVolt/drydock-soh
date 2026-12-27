// SPDX-License-Identifier: MIT
// The outline tool's handles (renderer/interior/outline-tool.ts), without its panel.
import { expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { levelAt } from '../src/renderer/interior/level-surface';
import { OutlineDraft, OutlineTool } from '../src/renderer/interior/outline-tool';

const sent = vi.hoisted(() => [] as unknown[][]);
vi.mock('../src/renderer/interior/place-tool', async (own) => ({ ...(await own<object>()), makePlatform: async (_d: unknown, ...what: unknown[]) => (sent.push(what), 'room-2') }));

/** A closed square of 10 ft, 700 ft up. */
function square(): OutlineDraft {
  const draft = new OutlineDraft(levelAt(700));
  for (const c of [[0, 0], [10, 0], [10, 10], [0, 10]] as api.Vec2[]) draft.add(c, 0);
  draft.closed = true;
  return draft;
}
const platform = (more: object): object =>
  Object.assign(Object.create(OutlineTool.prototype), { pieces: [{ draft: square(), floor: { z: 0, x: 0, y: 0 }, ceiling: { z: -1, x: 0, y: 0 } }], current: 0, slopes: 'none', path: false, what: 'platform', d: { host: () => ({ companion: {} }) }, ...more });

it('a platform is made in the room its first corner was put in, its top where that was', async () => {
  const tool = platform({ host: 'room-1' }) as { makePlatform(): Promise<boolean> };
  expect(await tool.makePlatform()).toBe(true);
  const [shape, how] = sent[0] as [api.SpaceShape, object];
  expect(how).toEqual({ in: 'room-1' });
  expect(shape.frame![11]).toBe(700);
  const [piece] = (shape.seen as Extract<api.Space, { kind: 'pieces' }>).pieces;
  expect(piece!.outline.map((c) => c.at)).toEqual([[0, 0], [10, 0], [10, 10], [0, 10]]);
  expect([piece!.floor.z, (piece!.ceiling as api.Piece['floor']).z > 0]).toEqual([0, true]);
  expect(await (platform({ host: null }) as typeof tool).makePlatform()).toBe(false);
});
it('a platform has corners and sides to drag, and no heights', () => {
  const kinds = (platform({}) as { gripList(): { kind: string }[] }).gripList().map((g) => g.kind);
  expect([...new Set(kinds)]).toEqual(['corner', 'bend']);
});

it('leaves out the bend handles of a piece while its slope handles are on', () => {
  const draft = new OutlineDraft(levelAt(0));
  for (const c of [[0, 0], [10, 0], [10, 10], [0, 10]] as api.Vec2[]) draft.add(c, 0);
  draft.closed = true;
  // Seen at a slant, so that the floor's and the ceiling's handles stand apart.
  const viewport = { project: ([x, y, z]: api.Vec3) => ({ x: x * 10, y: (y + z) * 10 }) };
  const kinds = (slopes: 'none' | 'floor'): string[] => {
    const tool = Object.assign(Object.create(OutlineTool.prototype), {
      pieces: [{ draft, floor: { z: 0, x: 0, y: 0 }, ceiling: { z: 10, x: 0, y: 0 } }],
      current: 0, slopes, path: false, what: 'room', d: { ctx: { view: { viewport } } },
    }) as { gripList(): { kind: string }[] };
    return tool.gripList().map((g) => g.kind);
  };
  expect(kinds('none').filter((k) => k === 'bend')).toHaveLength(4);
  expect(kinds('floor')).not.toContain('bend');
  expect(kinds('floor').filter((k) => k === 'slope')).toHaveLength(2);
});
