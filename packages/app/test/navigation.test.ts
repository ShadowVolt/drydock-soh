// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import { isClick, lostCaptureDrops } from '../src/renderer/view/navigation';

describe('navigation', () => {
  // Which button orbits or pans comes from the keymap now: mouse-map.test.ts (plan E1 Task 3).

  it('a press that moves 4 px is a drag, not a click', () => {
    expect(isClick([10, 10], [10, 10])).toBe(true);
    expect(isClick([10, 10], [13, 10])).toBe(true);
    expect(isClick([10, 10], [14, 10])).toBe(false);
    expect(isClick([10, 10], [12, 12])).toBe(true);
    expect(isClick([10, 10], [13, 13])).toBe(false);
  });

  it('a lost pointer capture drops only a press still held, not the one a release just ended (Task 10 review m-3)', () => {
    expect(lostCaptureDrops(0)).toBe(false); // after every normal release: the press is already done
    expect(lostCaptureDrops(1)).toBe(true); // the system took the pointer while the left button was down
    expect(lostCaptureDrops(4)).toBe(true); // the middle one
  });
});
