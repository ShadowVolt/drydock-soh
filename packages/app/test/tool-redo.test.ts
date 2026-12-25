// SPDX-License-Identifier: MIT
// Ctrl+Shift+Z in a drawing tool of the Interior tab (renderer/interior/undone.ts): a corner Ctrl+Z took comes back, until something else is drawn.
import { expect, it } from 'vitest';
import { Undone, type Sketched } from '../src/renderer/interior/undone';

/** A tool of numbers for corners. */
function drawer() {
  let corners: readonly number[] = [];
  const tool: Sketched = {
    sketch: () => {
      const was = corners;
      return { of: [was], put: () => void (corners = was) };
    },
  };
  return { tool, add: (n: number) => void (corners = [...corners, n]), back: () => void (corners = corners.slice(0, -1)), now: () => corners };
}

it('puts back corner after corner, and nothing once another is drawn', () => {
  const u = new Undone();
  const d = drawer();
  [1, 2, 3].forEach(d.add);
  u.take(d.tool, d.back);
  u.take(d.tool, d.back);
  expect(d.now()).toEqual([1]);
  u.redo(d.tool)!();
  u.redo(d.tool)!();
  expect(d.now()).toEqual([1, 2, 3]);
  expect(u.redo(d.tool)).toBeNull();
  u.take(d.tool, d.back);
  d.add(4);
  expect(u.redo(d.tool)).toBeNull();
  u.take(d.tool, d.back);
  u.redo(d.tool)!();
  expect(d.now()).toEqual([1, 2, 4]);
  expect(u.redo(d.tool)).toBeNull();
});
