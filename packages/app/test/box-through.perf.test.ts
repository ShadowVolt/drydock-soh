// SPDX-License-Identifier: MIT
// Box select through faces' time budget (plan E1 Task 12): 5,000 parts and 200,000 triangles in under 150 ms, the
// test's generous bound. In the perf group (pre-flight F14), one file at a time, on the main machine.
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import { partsInRectThrough } from '../src/renderer/view/box-through';

describe('partsInRectThrough time', () => {
  it('5,000 parts in under 150 ms', () => {
    // 5,000 parts of 40 triangles each on a 100 by 50 grid 2 ft apart, seen from 150 ft in front; the box takes the
    // middle third, so most parts pass their box test and are read triangle by triangle.
    const tris = 40;
    const parts: { id: number; mesh: THREE.Mesh }[] = [];
    for (let i = 0; i < 5000; i++) {
      const pos = new Float32Array(tris * 9);
      for (let t = 0; t < tris; t++) {
        const a = (t / tris) * Math.PI * 2;
        pos.set([0, 0, 0, Math.cos(a) * 0.8, 0, Math.sin(a) * 0.8, Math.cos(a + 0.15) * 0.8, 0.3, Math.sin(a + 0.15) * 0.8], t * 9);
      }
      const g = new THREE.BufferGeometry();
      g.setAttribute('position', new THREE.BufferAttribute(pos, 3));
      g.computeBoundingBox();
      const mesh = new THREE.Mesh(g, new THREE.MeshBasicMaterial());
      mesh.position.set((i % 100) * 2 - 100, 0, Math.floor(i / 100) * 2 - 50);
      mesh.updateMatrixWorld(true);
      parts.push({ id: i + 1, mesh });
    }
    const cam = new THREE.PerspectiveCamera(70, 2, 1, 2000);
    cam.up.set(0, 0, 1);
    cam.position.set(0, -150, 0);
    cam.lookAt(0, 0, 0);
    cam.updateMatrixWorld(true);
    const size = [1600, 800] as const;
    const rect = [533, 0, 1066, 800] as const;
    partsInRectThrough(parts, cam, size, rect); // warm up
    const t0 = performance.now();
    const got = partsInRectThrough(parts, cam, size, rect);
    const ms = performance.now() - t0;
    expect(got.length).toBeGreaterThan(1000);
    expect(got.length).toBeLessThan(5000);
    expect(ms).toBeLessThan(150);
  });
});
