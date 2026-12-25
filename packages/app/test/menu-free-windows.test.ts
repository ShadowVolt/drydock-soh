// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import { dropMenus } from '../src/main/menu-free-windows';

const fake = (destroyed = false) => {
  const w = { removed: 0, isDestroyed: () => destroyed, removeMenu: () => void (w.removed += 1) };
  return w;
};

describe('dropMenus', () => {
  it('removes the menu from every open window and skips missing and destroyed ones', () => {
    const a = fake();
    const b = fake();
    const gone = fake(true);
    dropMenus([a, null, gone, undefined, b]);
    expect([a.removed, b.removed, gone.removed]).toEqual([1, 1, 0]);
  });
});
