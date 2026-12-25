// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import { EVEN_PX, HANDLE_PX, handleAt, handleLock, layoutHandles } from '../src/renderer/view/handles';
import { KEYMAP, withKeys } from '../src/shared/keys';
import type { Frame } from '../src/renderer/view/orientation';

/** Looking straight down: x right, y up the screen, 10 px per foot, the origin drawn at (200, 200). */
const topDown = (p: api.Vec3): readonly [number, number] => [200 + 10 * p[0], 200 - 10 * p[1]];

describe('drag handles', () => {
  const l = layoutHandles([0, 0, 0], topDown, 0.1);

  it('a press on the X arrow is the X axis, and one between two arrows is the nearer', () => {
    const l = layoutHandles([0, 0, 0], topDown, 0.1); // topDown: x right, y up, 10 px per foot, pivot at (200, 200)
    expect(l.ends[0]).toEqual([290, 200]);
    expect(handleAt('move', [250, 204], l)).toBe(0);
    expect(handleAt('move', [250, 215], l)).toBeNull();
    // Between the X and Y arrows, nearer the Y one.
    expect(handleAt('move', [206, 150], l)).toBe(1);
    expect(l.pivotPx).toEqual([200, 200]);
  });

  it('an axis pointing at the camera is not offered', () => {
    // Z projects to the pivot, a point: never offered. [201, 201] is 1 px from the X segment and 1.4 px from the Y one, so X wins.
    expect(handleAt('move', [201, 201], l)).toBe(0);
    expect(handleAt('scale', [201, 201], l)).toBe(0);
    expect(l.ends[2]).toEqual([200, 200]);
  });

  it("a press on a ring is that ring's axis, and a ring seen edge-on is not offered", () => {
    // top-down: the Z ring is a circle of 80 px; the X and Y rings are seen edge-on (lines), so they are not offered
    const c = Math.SQRT1_2 * 80;
    expect(handleAt('rotate', [200 + c, 200 - c], l)).toBe(2); // on the Z ring only
    expect(handleAt('rotate', [120, 200], l)).toBe(2); // on the Z ring and on the edge-on Y ring's line: Y is not offered
    expect(handleAt('rotate', [200, 200], l)).toBeNull();
    expect(l.rings[2]).toHaveLength(48);
  });

  it('handles laid out in a frame turned 90° about z put the X end along +y', () => {
    const turned: Frame = [[0, 1, 0], [-1, 0, 0], [0, 0, 1]];
    const t = layoutHandles([0, 0, 0], topDown, 0.1, turned);
    const len = HANDLE_PX * 0.1;
    expect(t.ends[0]).toEqual(topDown([0, len, 0]));
    expect(t.ends[1]).toEqual(topDown([-len, 0, 0]));
    // The Z ring is still the circle seen from the top, and the X arrow is now pressed straight up the screen.
    expect(handleAt('move', [200, 150], t)).toBe(0);
    expect(handleAt('move', [150, 200], t)).toBe(1);
  });

  it('the select tool offers no handle', () => {
    for (const px of [[250, 200], [200, 120], [280, 200]] as const) expect(handleAt('select', px, l)).toBeNull();
  });
});

describe('even scaling on the handles, as Blender’s scale gizmo', () => {
  const l = layoutHandles([0, 0, 0], topDown, 0.1);

  it('the scale tool has an outer circle round the boxes: a press on it scales every axis evenly', () => {
    // EVEN_PX out from the pivot, all round, past the boxes at 90 px
    expect(EVEN_PX).toBeGreaterThan(HANDLE_PX + 8);
    expect(handleAt('scale', [200 + EVEN_PX, 200], l)).toBe('even');
    expect(handleAt('scale', [200, 200 - EVEN_PX - 5], l)).toBe('even');
    const c = Math.SQRT1_2 * EVEN_PX;
    expect(handleAt('scale', [200 - c, 200 + c], l)).toBe('even');
    // the boxes still win along their arrows, and the move and rotate tools have no such circle
    expect(handleAt('scale', [285, 200], l)).toBe(0);
    expect(handleAt('move', [200 + EVEN_PX, 200 + 30], l)).toBeNull();
    expect(handleAt('rotate', [200 - c, 200 + c], l)).toBeNull();
  });

  it('the circle scales evenly; Shift held on a box scales the other two axes, as Shift+X does in S', () => {
    expect(handleLock('even', false)).toBeUndefined();
    expect(handleLock('even', true)).toBeUndefined();
    expect(handleLock(1, false)).toEqual({ kind: 'axis', axis: 1 });
    expect(handleLock(1, true)).toEqual({ kind: 'plane', normal: 1 });
  });

  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('the Scale tool and F1 say how: the circle, Shift on a box, and S', () => {
    const scale = KEYMAP.find((b) => b.action === 'tool.scale')!;
    expect(scale.what).toMatch(/circle/);
    expect(scale.what).toMatch(/Shift/);
    expect(withKeys(scale.what, KEYMAP)).toMatch(/\bS\b/);
    const handle = KEYMAP.find((b) => b.action === 'transform.handle')!;
    expect(handle.what).toMatch(/evenly/);
  });
});
