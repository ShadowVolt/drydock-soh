// SPDX-License-Identifier: MIT
// The depth pass's material (renderer/view/depth-pass.ts): it carries the scene's clip planes, so a cut view's hidden
// half hides nothing. And visibleTest on a stand-in renderer: what it draws, and what it counts as in sight.
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { depthMaterial, visibleTest } from '../src/renderer/view/depth-pass';
import type { ShipScene } from '../src/renderer/view/ship-scene';

describe('depthMaterial', () => {
  it("the depth material carries the scene's clip planes", () => {
    const p = new THREE.Plane(new THREE.Vector3(1, 0, 0), 0);
    expect(depthMaterial([p]).clippingPlanes).toEqual([p]);
    expect(depthMaterial([]).clippingPlanes ?? []).toEqual([]);
  });

  it('packs depth into RGBA and draws front faces only', () => {
    const m = depthMaterial([]);
    expect(m.depthPacking).toBe(THREE.RGBADepthPacking);
    expect(m.side).toBe(THREE.FrontSide);
  });
});

/**
 * A stand-in for the renderer and scene: one part with two looks, drawn over the whole 4 by 4 image half a foot in front
 * of the camera wherever one of its groups still carries a visible depth material. The camera looks down -z from z = 10.
 */
function rig(clear: readonly boolean[]) {
  const mesh = new THREE.Mesh(new THREE.BufferGeometry(), clear.map(() => new THREE.MeshBasicMaterial()));
  const scene = { ids: () => [0], object: () => mesh, gameSide: () => null, seesThrough: (_id: number, i: number | undefined) => clear[i ?? 0] === true } as unknown as ShipScene;
  const camera = new THREE.OrthographicCamera(-1, 1, 1, -1, 0.1, 100);
  camera.position.set(0, 0, 10);
  camera.updateMatrixWorld();
  let drawn = false;
  const renderer = {
    getRenderTarget: () => null,
    setRenderTarget: () => {},
    getClearColor: (c: THREE.Color) => c,
    getClearAlpha: () => 1,
    setClearColor: () => {},
    clear: () => {},
    render: () => {
      const m = mesh.material;
      drawn = (Array.isArray(m) ? m : [m]).some((x) => x instanceof THREE.MeshDepthMaterial && x.visible);
    },
    readRenderTargetPixels: (_t: unknown, _x: number, _y: number, _w: number, _h: number, bytes: Uint8Array) => {
      for (let o = 0; o < bytes.length; o += 4) bytes.set(drawn ? [1, 0, 0, 0] : [255, 255, 255, 255], o);
    },
  } as unknown as THREE.WebGLRenderer;
  const see = (points: api.Vec3[], clip?: THREE.Plane[]) => visibleTest(renderer, scene, camera, [4, 4], points, undefined, clip ? { clip } : undefined);
  return { see, mesh };
}

describe('visibleTest', () => {
  const behind: api.Vec3[] = [[0, 0, 0]]; // 10 ft from the camera, the drawn face half a foot

  it('a point behind a normal face is hidden, and one behind a fully clear face is in sight', () => {
    expect(rig([false, false]).see(behind)(0)).toBe(false);
    expect(rig([true, true]).see(behind)(0)).toBe(true);
  });

  it('puts the original materials back after the render', () => {
    const { see, mesh } = rig([true, false]);
    const was = [...(mesh.material as THREE.Material[])];
    see(behind)(0);
    expect(mesh.material).toEqual(was);
  });

  it("a point on a cut view's removed side is not in sight, with nothing drawn over it", () => {
    const keep = new THREE.Plane(new THREE.Vector3(1, 0, 0), 0); // x >= 0 stays
    const { see } = rig([true, true]);
    const t = see([[0.5, 0, 0], [-0.5, 0, 0]], [keep]);
    expect(t(0)).toBe(true);
    expect(t(1)).toBe(false);
  });
});
