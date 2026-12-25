// SPDX-License-Identifier: MIT
// The turret's map (renderer/systems/sweep-map.ts): which cell of a sweep lies where on the picture, and where keys go.
import { describe, expect, it } from 'vitest';
import { cellAt, middleCell, movedCell, recell } from '../src/renderer/systems/sweep-map';
import { wayOf } from '../src/renderer/systems/turret-view';

const size = { turns: 60, tilts: 30 };

describe("the turret's map", () => {
  it("has the gunner's left on the left and the mount's side on top", () => {
    // A sweep counts turn right-handed (to the gunner's left) and tilt upward, both from the far end.
    expect(cellAt(0, 0, size)).toEqual({ turn: 59, tilt: 29 });
    expect(cellAt(0.999, 0.999, size)).toEqual({ turn: 0, tilt: 0 });
    expect(cellAt(1, 1, size)).toEqual({ turn: 0, tilt: 0 });
  });

  it('moves by the arrows the way the picture shows, round in turn and stopping in tilt', () => {
    const at = { turn: 59, tilt: 29 };
    expect(movedCell(at, 'ArrowLeft', 1, size)).toEqual({ turn: 0, tilt: 29 });
    expect(movedCell(at, 'ArrowRight', 5, size)).toEqual({ turn: 54, tilt: 29 });
    expect(movedCell(at, 'ArrowUp', 1, size)).toEqual(at);
    expect(movedCell(at, 'ArrowDown', 1, size)).toEqual({ turn: 59, tilt: 28 });
    expect(movedCell(at, 'Home', 1, size)).toEqual(middleCell(size));
    expect(movedCell(at, 'a', 1, size)).toBeNull();
  });

  it('keeps the gun where it was when the fine map comes', () => {
    const fine = { turns: 180, tilts: 90 };
    expect(recell({ turn: 0, tilt: 0 }, size, fine)).toEqual({ turn: 1, tilt: 1 });
    expect(recell({ turn: 59, tilt: 29 }, size, fine)).toEqual({ turn: 178, tilt: 88 });
  });

  it('names the side of the ship a direction is nearest to', () => {
    expect([wayOf([0, 1, 0]), wayOf([0, -1, 0]), wayOf([-1, 0.2, 0]), wayOf([1, 0, 0.2]), wayOf([0, 0, -1])]).toEqual(['forward', 'aft', 'port', 'starboard', 'down']);
  });
});
