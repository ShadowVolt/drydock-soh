// SPDX-License-Identifier: MIT
// The floating menu's DOM-free rules (renderer/view/floating-menu.ts): where it opens, kept inside the view, and which
// entry the arrow keys move to, skipping greyed ones (Task 10 review m-6).
import { describe, expect, it } from 'vitest';
import { menuPlace, nextEnabled } from '../src/renderer/view/floating-menu';

describe('the floating menu', () => {
  it('opens at the pointer, moved back inside the view when it would run past an edge', () => {
    expect(menuPlace([100, 80], [160, 90], [800, 600])).toEqual([100, 80]);
    expect(menuPlace([780, 580], [160, 90], [800, 600])).toEqual([640, 510]); // near the bottom right corner
    expect(menuPlace([-5, -5], [160, 90], [800, 600])).toEqual([0, 0]);
    expect(menuPlace([50, 50], [900, 90], [800, 600])).toEqual([0, 50]); // wider than the view: its left edge shows
  });

  it('the arrow keys move to the next entry that can be chosen, round the end', () => {
    const on = [true, false, true, true];
    expect(nextEnabled(on, -1, 1)).toBe(0);
    expect(nextEnabled(on, 0, 1)).toBe(2);
    expect(nextEnabled(on, 3, 1)).toBe(0);
    expect(nextEnabled(on, 0, -1)).toBe(3);
    expect(nextEnabled(on, -1, -1)).toBe(3);
    expect(nextEnabled([false, false], -1, 1)).toBe(-1);
  });
});
