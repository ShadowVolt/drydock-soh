// SPDX-License-Identifier: MIT
// setStationPads (core-rs/rust/src/build/station_pads.rs): a number of pads finds its places on the free floor of the
// station's own room.
import * as api from '@drydock-soh/core/api';
import { expect, it } from 'vitest';

it('a number of pads puts them on the free floor of the room, and refuses more than fit', () => {
  let d = api.newDesign('spacecraft', 'Pads') as api.Design;
  const add = (...edits: api.Edit[]): void => void (d = api.applyEdits(d, edits).design);
  add(api.addRoom({ box: [[0, 0, 0], [20, 20, 9]] }, { name: 'Transporter room' }));
  // A pillar of barrier in the middle of the floor.
  add(api.addBarrierBox([8, 10, 0], [12, 14, 8]));
  add(api.addPartOfType('StationTransporter', { at: [10, 7, 4.6], facing: [0, 1, 0] }, {}, { group: 'Transporter room' }));
  const id = d.parts.at(-1)!.id;
  const pads = (): readonly api.Vec3[] => api.readPads(api.getPart(d, id)!);

  add(api.setStationPads(id, 4));
  const four = pads();
  expect(four).toHaveLength(4);
  for (const [i, p] of four.entries()) {
    expect(p[0] > 0 && p[0] < 20 && p[1] > 0 && p[1] < 20 && Math.abs(p[2]) < 0.5).toBe(true);
    expect(p[0] > 8 && p[0] < 12 && p[1] > 10 && p[1] < 14).toBe(false);
    for (const q of four.slice(i + 1)) expect(Math.hypot(p[0] - q[0], p[1] - q[1])).toBeGreaterThan(3.4);
  }
  // Fewer keeps the first ones; the user's own places are taken as they are.
  add(api.setStationPads(id, 2));
  expect(pads()).toEqual(four.slice(0, 2));
  add(api.setStationPads(id, [[3, 3, 0]]));
  expect(pads()).toEqual([[3, 3, 0]]);
  expect(() => api.applyEdit(d, api.setStationPads(id, 200))).toThrow(/has space for \d+ pads, not 200/);
});
