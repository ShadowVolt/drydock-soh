// SPDX-License-Identifier: MIT
// A ray through the view (renderer/view/ship-ray.ts) meets just what three's own Raycaster meets, in the same order.
import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import { castThrough } from '../src/renderer/view/ship-ray';

/** A sheet of n by n quads with waves in it, tilted; not `indexed`: twice, in two looks that lie one on the other. */
function sheet(n: number, indexed: boolean, side: THREE.Side): THREE.Mesh {
  const plane = new THREE.PlaneGeometry(n, n, n, n);
  const p = plane.attributes.position as THREE.BufferAttribute;
  for (let i = 0; i < p.count; i++) p.setZ(i, Math.sin(p.getX(i) / 3) * Math.cos(p.getY(i) / 4) * 3);
  let g: THREE.BufferGeometry = plane;
  if (!indexed) {
    // Every triangle twice, so that two are met at one distance.
    const once = plane.toNonIndexed().attributes.position!.array as Float32Array;
    g = new THREE.BufferGeometry().setAttribute('position', new THREE.BufferAttribute(new Float32Array([...once, ...once]), 3));
    g.addGroup(once.length / 3, once.length / 3, 0);
    g.addGroup(0, once.length / 3, 1);
  }
  const look = (): THREE.Material => new THREE.MeshBasicMaterial({ side });
  const mesh = new THREE.Mesh(g, indexed ? look() : [look(), look()]);
  mesh.rotation.set(0.3, 0.2, 0.1);
  return mesh;
}
const seen = (l: readonly THREE.Intersection[]): unknown[] => l.map((h) => [h.object.id, h.faceIndex, h.face?.materialIndex, h.distance, h.point.toArray(), h.face?.normal.toArray()]);

describe('a ray through the view', () => {
  it('meets what three meets, and still after the corners moved', () => {
    const root = new THREE.Group();
    const large = [sheet(40, true, THREE.DoubleSide), sheet(40, false, THREE.FrontSide)];
    large[1]!.position.z = -10;
    const small = new THREE.Mesh(new THREE.BoxGeometry(6, 6, 6));
    const never = sheet(40, true, THREE.DoubleSide);
    never.raycast = () => undefined;
    root.add(...large, small, never);
    let met = 0;
    const same = (): void => {
      for (let i = 0; i < 200; i++) {
        const ray = new THREE.Ray(new THREE.Vector3(Math.sin(i) * 15, Math.cos(i * 1.7) * 15, 30), new THREE.Vector3(Math.sin(i * 2.3) * 0.3, Math.cos(i * 3.1) * 0.3, -1).normalize());
        const caster = new THREE.Raycaster();
        caster.ray.copy(ray);
        root.updateMatrixWorld(true);
        const theirs = caster.intersectObject(root, true);
        met += theirs.length;
        expect(seen(castThrough(root, ray))).toEqual(seen(theirs));
      }
    };
    same();
    const p = large[0]!.geometry.attributes.position as THREE.BufferAttribute;
    for (let i = 0; i < p.count; i++) p.setZ(i, p.getZ(i) + 5);
    p.needsUpdate = true;
    large[0]!.geometry.boundingSphere = null;
    same();
    expect(met).toBeGreaterThan(400);
    expect(large[0]!.geometry.drawRange).toEqual({ start: 0, count: Infinity });
  });
});
