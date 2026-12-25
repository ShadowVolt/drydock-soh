// SPDX-License-Identifier: MIT
// A boarding ramp has a hull void under its floor. The floor is a barrier tied to the open door, which stops nobody
// (rust/src/geometry/obstruction.rs barrier_gate_open), so a person beside the ramp walks into its body, and has to be
// out of the ship there, on the ground.
import { expect, it } from 'vitest';
import * as api from '../../src/api/index';

const SILL = -19.95, SLOPE = Math.tan((40 * Math.PI) / 180), OPEN = 10;
/** The floor's height at y: level for half a foot from the sill, then 40 degrees down for 10 ft. */
const floorAt = (y: number): number => 1 - Math.min(10, Math.max(0, SILL - 0.5 - y)) * SLOPE;

/** A 20 x 40 x 12 ft hull on four gear legs 3 ft long with a boom out over the ramp, one room inside, and a hull door out of its -y wall. */
function ship(): { d: api.Design; hatch: number } {
  let d = api.newDesign('spacecraft', 'Ramp test');
  const step = (e: api.Edit): void => { d = api.applyEdit(d, e).design; };
  step(api.addPartOfType('Hull', { faces: api.box([-10, -20, 0], [10, 20, 12]) }));
  step(api.addRoom({ box: [[-9, -19, 1], [9, 19, 11]] }, { name: 'Hold' }));
  // The game blocks no step outside the hull's extents grown by 2 ft, not even at a barrier (AuScParts::IsPathBlocked,
  // OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:4987-4991, 5043-5050), so a ramp must lie within them.
  step(api.addPartOfType('Hull', { faces: api.box([-1, -38, 9], [1, -20, 11]) }));
  for (const [x, y] of [[-7, -15], [7, -15], [-7, 15], [7, 15]] as const) step(api.addLandingGear(api.box([x - 0.5, y - 0.5, -3], [x + 0.5, y + 0.5, 0])));
  const room = d.parts.find((p) => p.type === api.PART_TYPES.Room)!.id, hull = d.parts.find((p) => p.type === api.PART_TYPES.Hull)!.id;
  step(api.addDoorBetween(room, hull, { center: [0, -19, 4], width: 4, height: 7 }, { hull: true }));
  step(api.generateWalkPaths());
  return { d, hatch: Math.max(...d.parts.filter((p) => p.type === api.PART_TYPES.Door).map((p) => p.id)) };
}
const SPEC: api.BoardingRampSpec = {
  out: '-y', surface: [[SILL, 1], [SILL - 0.5, 1], [SILL - 10.5, floorAt(SILL - 10.5)]],
  roomInner: SILL + 0.5, roomTop: [[SILL + 0.5, 10.5], [SILL - 6, 7]], shutInner: SILL - 1.5, shutTop: [[SILL - 1.5, 11], [SILL - 9, 6]],
  pathPastFootFt: 4, switches: { inside: [3, -19.5, 0], outside: [5.5, -23, 0] },
};

it('addBoardingRamp lays a hull void under the floor, tied to the open door, from the shut door to the mouth', () => {
  const { d: before, hatch } = ship();
  const d = api.applyEdit(before, api.addBoardingRamp(hatch, SPEC)).design;
  const open = { ...api.LANDED_STATE, doors: 'open' } as api.DesignState;
  const tied = d.parts.filter((p) => p.type === api.PART_TYPES.HullVoid && api.readSettings(p).assoc_part === hatch && api.readSettings(p).assoc_state === OPEN);
  const holding = (p: api.Vec3): api.Part[] => tied.filter((v) => api.isInsideVoid(d, v.id, p, open));
  // One void holds the middle of the ramp all along, half a foot under the floor, to where the floor comes to the ground (z -3).
  const from = -20.5, to = -25;
  const along = Array.from({ length: 20 }, (_, i) => from + ((to - from) * i) / 19);
  const under = (y: number): api.Vec3 => [0, y, floorAt(y) - 0.5];
  const one = tied.filter((v) => along.every((y) => api.isInsideVoid(d, v.id, under(y), open)));
  expect(one).toHaveLength(1);
  // It stays below the floor, or it would open the ramp people stand on.
  const corners = one[0]!.faces.flatMap((f) => f.tris.flat().map((v) => v.pos));
  for (const [, y, z] of corners) expect(z).toBeLessThan(floorAt(y));
  // And a step in from either side lands in a void still, not in the ship.
  for (const x of [-1.9, 1.9]) for (const y of along) expect(holding([x, y, under(y)[2]]).length, `${x} ${y}`).toBeGreaterThan(0);
});
