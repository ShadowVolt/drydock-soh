// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import { idColour, idMaterial, idsInPixels, partsInRect } from '../src/renderer/view/id-pass';
import type { ShipScene } from '../src/renderer/view/ship-scene';

describe('idsInPixels', () => {
  it('idsInPixels reads ids packed as id + 1 and skips empty pixels', () => {
    expect(idsInPixels(Uint8Array.from([0, 0, 0, 255, 4, 0, 0, 255, 0, 1, 0, 255, 4, 0, 0, 255]))).toEqual([3, 255]);
  });

  it('a part id packed by idColour reads back as itself, up to 2^24 - 2', () => {
    for (const id of [0, 1, 254, 255, 256, 65_535, 70_000, 2 ** 24 - 2]) {
      const [r, g, b] = idColour(id);
      expect(idsInPixels(Uint8Array.from([r, g, b, 255]))).toEqual([id]);
    }
  });

  it("a part's id material carries the scene's clip planes, and the id colour", () => {
    const p = new THREE.Plane(new THREE.Vector3(1, 0, 0), 0);
    const m = idMaterial(5, [p]);
    expect(m.clippingPlanes).toEqual([p]);
    expect(m.side).toBe(THREE.FrontSide);
    const [r, g, b] = idColour(5);
    expect([m.color.r, m.color.g, m.color.b]).toEqual([r / 255, g / 255, b / 255]);
    expect(idMaterial(5, []).clippingPlanes ?? []).toEqual([]);
  });
});

/**
 * A stand-in for the renderer and scene: parts 1 and 2 cover the whole 4 by 4 image, part 1 in front. A pixel shows the
 * nearest part whose id material is drawn (visible), as the depth test would leave it.
 */
function rig() {
  const meshes = new Map([1, 2].map((id) => [id, new THREE.Mesh(new THREE.BufferGeometry(), new THREE.MeshBasicMaterial())]));
  const scene = { ids: () => [1, 2], object: (id: number) => meshes.get(id) ?? null, seesThrough: () => false, clipPlanes: () => [] } as unknown as ShipScene;
  let front: number | null = null;
  const renderer = {
    getSize: (v: THREE.Vector2) => v.set(4, 4),
    getRenderTarget: () => null,
    setRenderTarget: () => {},
    getClearColor: (c: THREE.Color) => c,
    getClearAlpha: () => 1,
    setClearColor: () => {},
    clear: () => {},
    render: () => {
      front = [1, 2].find((id) => (meshes.get(id)!.material as THREE.Material).visible) ?? null;
    },
    readRenderTargetPixels: (_t: unknown, _x: number, _y: number, _w: number, _h: number, bytes: Uint8Array) => {
      const rgb = front === null ? [0, 0, 0] : idColour(front);
      for (let o = 0; o < bytes.length; o += 4) bytes.set([...rgb, 255], o);
    },
  } as unknown as THREE.WebGLRenderer;
  return { box: (skip?: ReadonlySet<number>) => partsInRect(renderer, scene, new THREE.PerspectiveCamera(), [0, 0, 4, 4], skip), meshes };
}

describe('partsInRect', () => {
  it('a skipped part draws nothing in the id render, so the box takes the part behind it; the materials go back', () => {
    const { box, meshes } = rig();
    const was = meshes.get(1)!.material;
    expect(box()).toEqual([1]);
    expect(box(new Set([1]))).toEqual([2]);
    expect(box(new Set([1, 2]))).toEqual([]);
    expect(meshes.get(1)!.material).toBe(was);
  });
});
