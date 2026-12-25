// SPDX-License-Identifier: MIT
import { describe, expect, test } from 'vitest';
import { interiorMeets, interiorMenuStateOf } from '../src/shared/interior-menu';

describe('the menus of what stands in rooms', () => {
  test('align and space need two things, placing needs one', () => {
    const one = { rooms: 0, deck: false, snap: true, things: 1, keepTurn: false };
    expect(interiorMeets('things', one)).toBe(true);
    expect(interiorMeets('twoThings', one)).toBe(false);
  });
  test('a state without a count of things is refused', () => {
    expect(interiorMenuStateOf({ rooms: 0, deck: false, snap: true })).toBeNull();
  });
});
