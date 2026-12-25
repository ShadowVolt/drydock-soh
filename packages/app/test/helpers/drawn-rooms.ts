// SPDX-License-Identifier: MIT
// Rooms as they are drawn, looked at by a real camera, for what asks what is under the pointer (interior/hands/under.ts): the scene, the core and the rays are the real ones.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import type { InteriorDeps, Px } from '../../src/renderer/interior/deps';
import { ShipScene } from '../../src/renderer/view/ship-scene';

const SIZE = [1600, 900] as const;

export function drawnRooms(ship: { readonly design: api.Design; readonly companion: api.Companion }, from: api.Vec3, to: api.Vec3) {
  const scene = new ShipScene({ texture: () => null, clear: () => {} });
  scene.load(ship.design);
  const cam = new THREE.PerspectiveCamera(60, SIZE[0] / SIZE[1], 0.5, 4000);
  cam.up.set(0, 0, 1);
  cam.position.set(...from);
  cam.lookAt(...to);
  cam.updateMatrixWorld(true);
  const viewport = {
    ray: (px: Px) => {
      const c = new THREE.Raycaster();
      c.setFromCamera(new THREE.Vector2((px[0] / SIZE[0]) * 2 - 1, 1 - (px[1] / SIZE[1]) * 2), cam);
      return c.ray.clone();
    },
    project: (p: api.Vec3): Px => {
      const v = new THREE.Vector3(...p).project(cam);
      return [((v.x + 1) / 2) * SIZE[0], ((1 - v.y) / 2) * SIZE[1]];
    },
    inFront: () => true,
    feetPerPixelAt: (p: api.Vec3) => (2 * Math.tan(Math.PI / 6) * cam.position.distanceTo(new THREE.Vector3(...p))) / SIZE[1],
  };
  const rooms = Object.entries(ship.companion.rooms!.rooms).map(([id, r]) => ({ id, own: r.parts.flatMap((p) => (p.part === null ? [] : [p.part])) }));
  const d = {
    host: () => ship, state: { view: { rooms }, activeRoom: null, space: 'both' },
    ctx: { selection: { ids: [] }, view: { scene, viewport, shown: { unpickable: () => new Set<number>() } } },
  } as unknown as InteriorDeps;
  return { d, rooms, project: viewport.project };
}
