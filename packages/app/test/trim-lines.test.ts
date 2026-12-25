// SPDX-License-Identifier: MIT
// Strips and pieces drawn on a picture: what a press takes hold of, and what a drag makes, in whole pixels.
import { describe, expect, it } from 'vitest';
import { dragged, drawn, gapAt, holdAt, type Region } from '../src/renderer/surface/sheets/trim-lines';

const size = [200, 100] as const;
const strip = (id: string, y: number, h: number): Region => ({ id, piece: false, box: [0, y, 200, h] });
/** a and b share row 30; free rows 60 to 80; c to the bottom; a piece on b. */
const all: Region[] = [strip('a', 0, 30), strip('b', 30, 30), strip('c', 80, 20), { id: 'vent', piece: true, box: [50, 35, 20, 20] }];
const moved = (...a: Parameters<typeof dragged>) => Object.fromEntries(dragged(...a)!);

describe('strips and pieces on a picture', () => {
  it('a press takes the edge within reach, a piece before the strip under it, else what it is in', () => {
    expect(holdAt(all, [10, 58.5], 3)).toEqual({ id: 'b', x: 0, y: 1 });
    expect(holdAt(all, [51, 45], 3)).toEqual({ id: 'vent', x: -1, y: 0 });
    expect(holdAt(all, [69, 54], 3)).toEqual({ id: 'vent', x: 1, y: 1 });
    expect(holdAt(all, [60, 45], 3)).toEqual({ id: 'vent', x: 0, y: 0 });
    expect(holdAt(all, [10, 45], 3)).toEqual({ id: 'b', x: 0, y: 0 });
    expect(holdAt(all, [10, 70], 3)).toBeNull();
    // Right beside a strip the next one begins; its own edge is taken from inside.
    expect(holdAt(all, [10, 60.5], 3)).toBeNull();
  });

  it('a new strip runs the whole width, in whole pixels, and stops at the strips beside it', () => {
    expect(gapAt(all, 65, 100)).toEqual([60, 80]);
    expect(drawn(all, [5, 64.6], [9, 71.4], false, size)).toEqual([0, 65, 200, 6]);
    expect(drawn(all, [5, 70], [9, 5], false, size)).toEqual([0, 60, 200, 10]);
    expect(drawn(all, [5, 70], [9, 300], false, size)).toEqual([0, 70, 200, 10]);
    expect(drawn(all, [5, 10], [9, 20], false, size)).toBeNull();
    expect(drawn(all, [5, 62], [9, 72], false, size, 3)).toEqual([0, 60, 200, 12]);
    expect(drawn(all, [5, 78], [9, 65], false, size, 3)).toEqual([0, 65, 200, 15]);
    expect(drawn(all, [5, 70], [90, 70.2], false, size)).toBeNull();
  });

  it('a new piece is a box anywhere on the picture', () => {
    expect(drawn(all, [190, 20], [150.4, 9.6], true, size)).toEqual([150, 10, 40, 10]);
    expect(drawn(all, [190, 90], [900, 900], true, size)).toEqual([190, 90, 10, 10]);
    // Not over another one, drawn or moved.
    expect(drawn(all, [40, 30], [60, 45], true, size)).toBeNull();
    expect(dragged([...all, { id: 'hatch', piece: true, box: [80, 35, 20, 20] }], { id: 'vent', x: 0, y: 0 }, [15, 0], size)).toBeNull();
  });

  it('an edge two strips share moves both and leaves each a row; a free edge stops at the next strip', () => {
    expect(moved(all, { id: 'b', x: 0, y: -1 }, [0, -4.4], size)).toEqual({ a: [0, 0, 200, 26], b: [0, 26, 200, 34] });
    expect(moved(all, { id: 'a', x: 0, y: 1 }, [0, 500], size)).toEqual({ a: [0, 0, 200, 59], b: [0, 59, 200, 1] });
    expect(moved(all, { id: 'b', x: 0, y: 1 }, [0, 500], size)).toEqual({ b: [0, 30, 200, 50] });
    expect(moved(all, { id: 'c', x: 0, y: -1 }, [0, 500], size)).toEqual({ c: [0, 99, 200, 1] });
  });

  it('a strip or a piece moves whole within its room, and a drag that changes nothing names nothing', () => {
    expect(moved(all, { id: 'b', x: 0, y: 0 }, [40, 500], size)).toEqual({ b: [0, 50, 200, 30] });
    expect(moved(all, { id: 'vent', x: 0, y: 0 }, [-500, 3], size)).toEqual({ vent: [0, 38, 20, 20] });
    expect(moved(all, { id: 'vent', x: 1, y: 0 }, [-500, 9], size)).toEqual({ vent: [50, 35, 1, 20] });
    expect(moved(all, { id: 'vent', x: 0, y: 0 }, [0.3, 0], size)).toEqual({});
    expect(moved(all, { id: 'gone', x: 0, y: 0 }, [9, 9], size)).toEqual({});
  });
});
