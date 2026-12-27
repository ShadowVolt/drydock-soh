// SPDX-License-Identifier: MIT
// What of a room is under the pointer (renderer/interior/hands/under.ts), over a drawn room, a real camera and the real core.
import { describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { under } from '../src/renderer/interior/hands/under';
import { linedUp } from '../src/renderer/interior/hands/wall-line';
import { extent, outlineOf } from '../src/renderer/interior/hands/rooms-place';
import { drawnRooms } from './helpers/drawn-rooms';

vi.mock('../src/renderer/interior/app-settings', () => ({ appSettings: async () => ({}), settingsSoFar: () => null, hallwayEnds: () => ({}) }));

function room(): { design: api.Design; companion: api.Companion } {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
  doc.apply(api.commandOf(api.makeRoom({ starter: 'box', size: [16, 12, 9] }, { name: 'Room' })) as never);
  return { design: doc.design as unknown as api.Design, companion: doc.companion as unknown as api.Companion };
}

describe('a room that is small on the screen', () => {
  // Straight down on it from so high that its 12 ft are about so many pixels.
  for (const [px, high] of [[400, 23], [30, 312], [20, 468]] as const) {
    it(`at ${px} pixels is still taken by its floor in the middle, and by an edge at its side where that is long enough to be offered`, () => {
      const { d, project } = drawnRooms(room(), [0, -0.01, high], [0, 0, 0]);
      const [a, b] = [project([-8, 0, 0]), project([8, 0, 0])];
      const at = (t: number): api.Held | undefined => under(d, [a[0] + (b[0] - a[0]) * t, a[1]], null)?.grab?.held;
      expect([0.35, 0.5, 0.65].map(at)).toEqual(['floor', 'floor', 'floor']);
      // The core offers no edge of a wall that is less than twice as high as an edge reaches.
      if (px === 20) return expect(at(1 - 1 / (b[0] - a[0]))).toBe('floor');
      expect(at(1 - 1 / (b[0] - a[0]))).toBe('edge');
      // What the pointer was on before is kept only as near.
      const edge = under(d, [b[0] - 1, b[1]], null)!.grab;
      expect(under(d, [(a[0] + b[0]) / 2, a[1]], edge)?.grab?.held).toBe('floor');
    });
  }
});

/** A hull box, and the room that is all of its inside. */
function pod(): { design: api.Design; companion: api.Companion } {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
  doc.apply(api.commandOf(api.addPartOfType('Hull', { faces: api.box([-20, -20, 0], [20, 20, 20]) })) as never);
  doc.apply(api.commandOf(api.makeRoom({ inside: doc.design.parts[0]!.id }, { name: 'Pod' })) as never);
  return { design: doc.design as unknown as api.Design, companion: doc.companion as unknown as api.Companion };
}

describe('a room made of a hull part', () => {
  it('has its wall taken from inside the part, and not lined up with a middle', () => {
    const { d, project } = drawnRooms(pod(), [-5, 0, 8], [20, 0, 8]);
    const px = project([20, 3, 6]);
    const got = under(d, px, null)!;
    expect(got.grab).toMatchObject({ held: 'wall', of: 'hull' });
    expect(got.at[0]).toBeCloseTo(20, 3);
    expect(linedUp(d, got.grab!, px, false)).toBeNull();
  });

  it('is drawn by the space where people can be, which reaches nearly to the hull all round', () => {
    const { d } = drawnRooms(pod(), [-80, 0, 8], [0, 0, 8]);
    const [id] = Object.keys(d.host().companion.rooms!.rooms);
    const { min, max } = extent(outlineOf(d, id!).flat());
    for (const [i, [least, most]] of ([[-20, 20], [-20, 20], [0, 20]] as const).entries()) {
      expect(min[i]!).toBeGreaterThanOrEqual(least);
      expect(min[i]! - least).toBeLessThan(3);
      expect(max[i]!).toBeLessThanOrEqual(most);
      expect(most - max[i]!).toBeLessThan(3);
    }
  });

  it('is not taken through the hull that one sees from outside', () => {
    const { d, project } = drawnRooms(pod(), [-80, 0, 8], [0, 0, 8]);
    expect(under(d, project([-20, 3, 6]), null)).toBeNull();
  });
});
