// SPDX-License-Identifier: MIT
// The outline tool's handles (renderer/interior/outline-tool.ts), without its panel.
import { expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { levelAt } from '../src/renderer/interior/level-surface';
import { OutlineDraft, OutlineTool } from '../src/renderer/interior/outline-tool';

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
