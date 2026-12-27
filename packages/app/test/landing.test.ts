// SPDX-License-Identifier: MIT
// Where a press in the view lands (renderer/view/landing.ts), shared by the measure tool and the 3D cursor: the surface
// under the pointer, passing through hidden parts, else the ground.
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { ShipScene, type TextureSource } from '../src/renderer/view/ship-scene';
import { floorAlong, landingAt, partHit, seenAlong, surfaceHit, type LandingView } from '../src/renderer/view/landing';
import { floorAt } from '../src/renderer/view/stand-here';
import { FEET_PER_METER as M } from '../src/shared/grid-snap';

const noTextures: TextureSource = { texture: () => null, clear: () => {} };

/** Part 1, a 2 ft box from y 0 to 2, and part 2, the same from y 10 to 12: one behind the other, seen from the front. */
function twoBoxes(): { design: api.Design; scene: ShipScene } {
  const design = api.applyEdits(api.newDesign('spacecraft', 'T'), [
    api.addPartOfType('Mesh', { faces: api.box([-1, 0, -1], [1, 2, 1]) }),
    api.addPartOfType('Mesh', { faces: api.box([-1, 10, -1], [1, 12, 1]) }),
  ]).design;
  const scene = new ShipScene(noTextures);
  scene.load(design);
  return { design, scene };
}

/** A view whose every press casts `ray`: the rest of the camera is never asked without Ctrl. */
function viewOf(design: api.Design, scene: ShipScene, ray: THREE.Ray, skip: number[] = []): LandingView {
  return {
    viewport: {
      ray: () => ray.clone(),
      project: () => [0, 0],
      inFront: () => true,
      orbit: { target: [0, 5, 0], distance: 30, yaw: 0, pitch: 0 } as never,
      basis: () => ({ right: [1, 0, 0], up: [0, 0, 1], toward: [0, -1, 0] }),
      gl: null,
      placedCamera: () => new THREE.PerspectiveCamera(),
      cssSize: [200, 200],
    },
    scene,
    refPlanes: { hit: () => null },
    skip: new Set(skip),
    references: [],
    design,
    gridFt: 1,
  };
}

const along = (o: [number, number, number], d: [number, number, number]) => new THREE.Ray(new THREE.Vector3(...o), new THREE.Vector3(...d).normalize());

describe('where a press lands', () => {
  it('glass is passed through on the way to something whole, and is met first where what one sees is asked', () => {
    const { scene } = twoBoxes();
    const front = along([0, -30, 0], [0, 1, 0]);
    const met = (skip: number[] = []): number[] => seenAlong(scene, front, new Set(skip)).map((h) => h.part);
    expect(met()).toEqual([1, 2]);
    scene.setGlass([{ part: 1, faces: 'all' }], new Set([1]), 'rooms');
    expect(partHit(scene, front, new Set())?.part).toBe(2);
    expect(met()).toEqual([1, 2]);
    expect(seenAlong(scene, front, new Set())[0]!.point[1]).toBeCloseTo(0, 9);
    expect(met([1])).toEqual([2]);
  });

  it('a press over empty space lands on the ground, and a hidden part is passed through to the part behind', () => {
    const { design, scene } = twoBoxes();
    const front = along([0, -30, 0], [0, 1, 0]);
    const near = landingAt(viewOf(design, scene, front), [100, 100], false)!;
    expect(near.map((x) => Math.abs(x) < 1e-9 ? 0 : x)).toEqual([0, 0, 0]);
    // The near box hidden (or outside local view): the press lands on the box behind it.
    const far = landingAt(viewOf(design, scene, front, [1]), [100, 100], false)!;
    expect(far[1]).toBeCloseTo(10, 9);
    expect(far[0]).toBeCloseTo(0, 9);
    // Both skipped, the ray runs along the ground: the plane through the orbit target (y 5) facing the camera takes it.
    const facing = landingAt(viewOf(design, scene, front, [1, 2]), [100, 100], false)!;
    expect(facing.map((x) => (Math.abs(x) < 1e-9 ? 0 : x))).toEqual([0, 5, 0]);
    // No part under the pointer: the ground (z 0), where the ray comes down.
    const down = landingAt(viewOf(design, scene, along([40, -30, 10], [0, 1, -1])), [100, 100], false)!;
    expect(down[0]).toBeCloseTo(40, 9);
    expect(down[1]).toBeCloseTo(-20, 9);
    expect(down[2]).toBe(0);
  });

  it("partHit gives the hit face's world normal, and passes through what the view's cut takes away (door builder Task 9)", () => {
    const { scene } = twoBoxes();
    const front = along([0, -30, 0], [0, 1, 0]);
    const near = partHit(scene, front, new Set())!;
    expect(near.part).toBe(1);
    expect(near.normal[1]).toBeCloseTo(-1, 9);
    // Looking down on the near box: its top faces up.
    const top = partHit(scene, along([0, 1, 30], [0, 0, -1]), new Set())!;
    expect(top.normal[2]).toBeCloseTo(1, 9);
    // A face seen from behind (drawn both sides, as X-Ray and Face Orientation draw them) gives its normal turned toward
    // the ray: from inside the near box looking down, its bottom (wound to face down) reads as facing up.
    scene.root.traverse((o) => {
      const m = (o as THREE.Mesh).material;
      for (const x of Array.isArray(m) ? m : m ? [m] : []) x.side = THREE.DoubleSide;
    });
    const under = partHit(scene, along([0, 1, 0], [0, 0, -1]), new Set())!;
    expect(under.part).toBe(1);
    expect(under.point[2]).toBeCloseTo(-1, 9);
    expect(under.normal[2]).toBeCloseTo(1, 9);
    // A cut keeping only y > 5 (n·p + c >= 0) takes the near box away: the ray goes on to the far one.
    scene.setClipPlanes([new THREE.Plane(new THREE.Vector3(0, 1, 0), -5)]);
    expect(partHit(scene, front, new Set())!.part).toBe(2);
  });
});

/** A hull of 12 x 26 x 8 m with a room of 8 x 10 x 3 m in its middle, its floor at z = 0, plain where `surfaces` says so. */
function roomInHull(surfaces: api.RoomRecord['surfaces'], more: readonly api.Edit[] = []): { scene: ShipScene; rooms: api.RoomsEntry } {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'First Ship') as never);
  doc.apply(api.commandOf(api.addPartOfType('Hull', { faces: api.box([-6 * M, -13 * M, -4 * M], [6 * M, 13 * M, 4 * M]) })));
  doc.apply(api.commandOf(api.makeRoom({ starter: 'box', size: [8 * M, 10 * M, 3 * M] }, { name: 'Cabin', surfaces })));
  for (const e of more) doc.apply(api.commandOf(e));
  const scene = new ShipScene(noTextures);
  scene.load(doc.design);
  // What only the game reads isn't drawn, as in the app: the space people walk in lies where the floor does.
  return { scene, rooms: doc.companion.rooms! };
}
const BARE = { floor: 'none', walls: 'none', ceiling: 'none' } as const;
/** The parts nobody sees, which the app's own list passes over (ShownParts.snapSkip): all but the hull and what is drawn. */
const unseen = (scene: ShipScene, d: readonly number[]): ReadonlySet<number> => new Set(scene.ids().filter((id) => !d.includes(id)));

describe('where nothing of a room is drawn', () => {
  it('a prop lands on the floor of a room without walls', () => {
    const { scene, rooms } = roomInHull(BARE);
    const skip = unseen(scene, [1]);
    // From the eye of somebody in the room, ahead and down: on its floor.
    const at = floorAlong(scene, along([0, 0, 5.5], [0, 1, -1]), skip, rooms)!;
    expect(at[0]).toBeCloseTo(0, 6);
    expect(at[1]).toBeCloseTo(5.5, 6);
    expect(at[2]).toBeCloseTo(0, 6);
    // At a wall: on the floor under that place, half a foot off the wall.
    const under = floorAlong(scene, along([0, 0, 5.5], [1, 0, 0]), skip, rooms)!;
    expect(under[0]).toBeCloseTo(4 * M - 0.5, 6);
    expect(under[2]).toBeCloseTo(0, 6);
    // Without the record there is nothing: the hull's skin faces away.
    expect(floorAlong(scene, along([0, 0, 5.5], [0, 1, -1]), skip, null)).toBeNull();
  });

  it('Stand Here works there, and a wall is no floor', () => {
    const { scene, rooms } = roomInHull(BARE);
    const skip = unseen(scene, [1]);
    expect(floorAt(surfaceHit(scene, along([0, 0, 5.5], [0, 1, -1]), skip, rooms)).floor).not.toBeNull();
    expect(floorAt(surfaceHit(scene, along([0, 0, 5.5], [1, 0, 0]), skip, rooms))).toEqual({ floor: null, why: 'notFloor' });
    expect(floorAt(surfaceHit(scene, along([0, 0, 5.5], [0, 0, 1]), skip, rooms))).toEqual({ floor: null, why: 'notFloor' });
  });

  it('Put on Wall gets the wall by its key, its front to the room', () => {
    const { scene, rooms } = roomInHull(BARE);
    const [key] = Object.keys(rooms.rooms);
    const wall = (way: [number, number, number]) => surfaceHit(scene, along([0, 0, 5], way), unseen(scene, [1]), rooms)!;
    expect(wall([1, 0, 0])).toMatchObject({ room: key, side: 'p1.1' });
    expect(wall([1, 0, 0]).normal[0]).toBeCloseTo(-1, 9);
    expect(wall([0, 1, 0])).toMatchObject({ room: key, side: 'p1.2' });
    expect(wall([-1, 0, 0])).toMatchObject({ room: key, side: 'p1.3' });
    expect(wall([0, -1, 0])).toMatchObject({ room: key, side: 'p1.0' });
    expect(wall([0, 0, 1])).toMatchObject({ room: key, side: 'ceiling' });
  });

  it('from outside the hull is met, and what the view is cut by takes the ceiling away', () => {
    const { scene, rooms } = roomInHull(BARE);
    const down = along([0, 0, 60], [0, 0, -1]);
    const skip = unseen(scene, [1]);
    expect(surfaceHit(scene, down, skip, rooms)).toMatchObject({ part: 1 });
    // Cut 5 ft over the floor: from above one sees into the room, and its floor is there.
    scene.setClipPlanes([new THREE.Plane(new THREE.Vector3(0, 0, -1), 5)]);
    expect(surfaceHit(scene, down, skip, rooms)).toMatchObject({ side: 'floor' });
  });

  it('a plain surface is met as it is drawn, and a thing in the room goes before the bare wall behind it', () => {
    const plain = roomInHull({ ...BARE, floor: 'plain' });
    const down = along([0, 0, 5.5], [0, 1, -1]);
    const hit = surfaceHit(plain.scene, down, new Set([...plain.scene.ids()].filter((id) => !plain.scene.drawsItself(id))), plain.rooms)!;
    expect('side' in hit).toBe(false);
    const chair = api.addPartOfType('Mesh', { faces: api.box([8, -1, 0], [10, 1, 4]) });
    const { scene, rooms } = roomInHull(BARE, [chair]);
    const it = scene.ids().at(-1)!;
    expect(surfaceHit(scene, along([0, 0, 3], [1, 0, 0]), unseen(scene, [1, it]), rooms)).toMatchObject({ part: it });
  });
});
