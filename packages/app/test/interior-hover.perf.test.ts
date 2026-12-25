// SPDX-License-Identifier: MIT
// What a move of the pointer costs in a ship of 200 rooms: what of a room is under it (renderer/interior/hands/under.ts), over the drawn ship and the real core. It runs at each frame that the
// pointer moved, so 4 ms is all it may take. In the perf group, one file at a time.
import { describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { Px } from '../src/renderer/interior/deps';
import { under } from '../src/renderer/interior/hands/under';
import { drawnRooms } from './helpers/drawn-rooms';

vi.mock('../src/renderer/interior/app-settings', () => ({ appSettings: async () => ({}), settingsSoFar: () => null, hallwayEnds: () => ({}) }));

const [ACROSS, ALONG] = [10, 20];
const [WIDE, LONG, HIGH] = [16, 12, 9];

/** 200 rooms side by side with five things in each, and one model of 60,000 triangles beside them that every ray has to pass by its box. */
function ship(): { design: api.Design; companion: api.Companion } {
  const at = (i: number): readonly [number, number] => [(i % ACROSS) * (WIDE + 1), Math.floor(i / ACROSS) * (LONG + 1)];
  const all = [...Array(ACROSS * ALONG).keys()].map(at);
  const [vs, polys]: [api.Vec3[], number[][]] = [[], []];
  const [w, h] = [150, 200];
  for (let y = 0; y <= h; y++) for (let x = 0; x <= w; x++) vs.push([x, y, -20 + Math.sin(x / 9) * Math.cos(y / 9)]);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) polys.push([y * (w + 1) + x, y * (w + 1) + x + 1, (y + 1) * (w + 1) + x + 1, (y + 1) * (w + 1) + x]);
  // The things first and all at once: with the rooms there, each step would look after them.
  const things = api.applyEdits(api.newDesign('spacecraft', 'City'), [
    ...all.flatMap(([x, y]) => [0, 1, 2, 3, 4].map((k) => api.addPartOfType('Mesh', { faces: api.box([x - 6 + 3 * k, y + 4, 0], [x - 5 + 3 * k, y + 5, 3]) }))),
    api.addPartOfType('Mesh', { faces: api.mesh(vs, polys) as api.Face[] }),
  ]).design;
  const doc = new api.DesignDocument(things as never);
  for (const [x, y] of all) doc.apply(api.commandOf(api.makeRoom({ starter: 'box', size: [WIDE, LONG, HIGH], frame: api.translation([x, y, 0]) })) as never);
  return { design: doc.design as unknown as api.Design, companion: doc.companion as unknown as api.Companion };
}

describe('the pointer over 200 rooms', () => {
  it('knows what is under it in 4 ms', () => {
    const { d, rooms } = drawnRooms(ship(), [75, -60, 120], [75, 100, 0]);
    const places: Px[] = [];
    for (let y = 150; y < 850; y += 53) for (let x = 200; x < 1400; x += 97) places.push([x, y]);
    const over = (): (string | null)[] => places.map((px) => under(d, px, null)?.grab?.held ?? null);
    expect(rooms).toHaveLength(ACROSS * ALONG);
    const held = over(); // warm up
    expect(new Set(held).size).toBeGreaterThan(2);
    const times = places.map((px) => {
      const t0 = performance.now();
      under(d, px, null);
      return performance.now() - t0;
    }).sort((a, b) => a - b);
    const middle = times[Math.floor(times.length / 2)]!;
    console.log(`median ${middle.toFixed(2)} ms, 95th percentile ${times[Math.floor(times.length * 0.95)]!.toFixed(2)} ms, of ${places.length}: ${held.filter((x) => x === 'floor').length} floors`);
    expect(times[Math.floor(times.length * 0.95)]!).toBeLessThan(4);
  });
});
