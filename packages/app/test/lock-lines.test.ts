// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import { LOCK_LINE_FT, LOCK_LINE_PX, LockLines } from '../src/renderer/view/lock-lines';
import { Line2 } from 'three/examples/jsm/lines/Line2.js';
import type { LineMaterial } from 'three/examples/jsm/lines/LineMaterial.js';
import { AXIS_COLOURS, LOCK_COLOURS } from '../src/renderer/theme';

describe('LockLines', () => {
  it('set puts one line per entry in the group, centered on the pivot, depthTest off, in AXIS_COLOURS; [] empties it', () => {
    const l = new LockLines();
    l.set([1, 2, 3], [{ axis: 1, dir: [0, 0, 1] }, { axis: 0, dir: [1, 0, 0] }]);
    expect(l.group.children).toHaveLength(2);
    const [a, b] = l.group.children as Line2[];
    const mat = a!.material as LineMaterial;
    expect(mat.depthTest).toBe(false);
    expect(mat.color.getHex()).toBe(LOCK_COLOURS[1]);
    expect((b!.material as LineMaterial).color.getHex()).toBe(LOCK_COLOURS[0]);
    // Wider than the ground's one-pixel axis lines, and a different (brighter) color from theirs.
    expect(mat.linewidth).toBe(LOCK_LINE_PX);
    expect(LOCK_LINE_PX).toBeGreaterThan(1);
    expect(mat.color.getHex()).not.toBe(AXIS_COLOURS[1]);
    expect((b!.material as LineMaterial).color.getHex()).not.toBe(AXIS_COLOURS[0]);
    expect(a).toBeInstanceOf(Line2);
    expect(a!.position.toArray()).toEqual([1, 2, 3]);
    // The line's ends, in world space: the pivot, each way along its direction.
    a!.updateMatrixWorld(true);
    const start = a!.geometry.getAttribute('instanceStart');
    const end = a!.geometry.getAttribute('instanceEnd');
    const ends = [start, end].map((at) => new THREE.Vector3().fromBufferAttribute(at, 0).applyMatrix4(a!.matrixWorld));
    expect(ends[0]!.distanceTo(new THREE.Vector3(1, 2, 3 - LOCK_LINE_FT))).toBeLessThan(1e-6);
    expect(ends[1]!.distanceTo(new THREE.Vector3(1, 2, 3 + LOCK_LINE_FT))).toBeLessThan(1e-6);
    // Never picked.
    const hits: THREE.Intersection[] = [];
    a!.raycast(new THREE.Raycaster(new THREE.Vector3(1, -5, 3), new THREE.Vector3(0, 1, 0)), hits);
    expect(hits).toHaveLength(0);
    l.set([0, 0, 0], []);
    expect(l.group.children).toHaveLength(0);
    l.dispose();
  });
});
