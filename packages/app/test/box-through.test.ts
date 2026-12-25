// SPDX-License-Identifier: MIT
// Box select through faces (renderer/view/box-through.ts): in X-Ray and wireframe a box takes every shown, pickable part
// with a drawn triangle in it, found on the CPU; in solid shading the id pass takes only what is in sight.
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { DEFAULT_DISPLAY } from '../src/shared/display-state';
import { ShipScene, type TextureSource } from '../src/renderer/view/ship-scene';
import { idColour } from '../src/renderer/view/id-pass';
import { partsInRectThrough, partsInView } from '../src/renderer/view/box-through';

const noTextures: TextureSource = { texture: () => null, clear: () => {} };
const SIZE: readonly [number, number] = [200, 200];

/** Part 1, a 2 ft box from y 0 to 2, and part 2, the same from y 10 to 12: one behind the other, seen from the front. */
function twoBoxes(): ShipScene {
  const d = api.applyEdits(api.newDesign('spacecraft', 'T'), [
    api.addPartOfType('Mesh', { faces: api.box([-1, 0, -1], [1, 2, 1]) }),
    api.addPartOfType('Mesh', { faces: api.box([-1, 10, -1], [1, 12, 1]) }),
  ]).design;
  const s = new ShipScene(noTextures);
  s.load(d);
  s.root.updateMatrixWorld(true);
  return s;
}

/** A camera 30 ft in front of the ship (on -y), looking along +y, z up. */
function frontCamera(): THREE.PerspectiveCamera {
  const c = new THREE.PerspectiveCamera(40, 1, 0.5, 1000);
  c.up.set(0, 0, 1);
  c.position.set(0, -30, 0);
  c.lookAt(0, 0, 0);
  c.updateMatrixWorld(true);
  return c;
}

/**
 * A stand-in for the WebGL renderer in the id pass: every pixel shows the nearest part (to the camera) whose id material
 * is drawn, as the depth test would leave it for parts lying one behind the other.
 */
function idRenderer(s: ShipScene, camera: THREE.Camera): THREE.WebGLRenderer {
  let front: number | null = null;
  const eye = new THREE.Vector3().setFromMatrixPosition(camera.matrixWorld);
  return {
    getSize: (v: THREE.Vector2) => v.set(SIZE[0], SIZE[1]),
    getRenderTarget: () => null,
    setRenderTarget: () => {},
    getClearColor: (c: THREE.Color) => c,
    getClearAlpha: () => 1,
    setClearColor: () => {},
    clear: () => {},
    render: () => {
      const drawn = s.ids().filter((id) => {
        const m = (s.object(id) as THREE.Mesh).material;
        return (Array.isArray(m) ? m : [m]).some((x) => x.visible);
      });
      const dist = (id: number): number => new THREE.Box3().setFromObject(s.object(id)!).distanceToPoint(eye);
      front = drawn.sort((a, b) => dist(a) - dist(b))[0] ?? null;
    },
    readRenderTargetPixels: (_t: unknown, _x: number, _y: number, _w: number, _h: number, bytes: Uint8Array) => {
      const rgb = front === null ? [0, 0, 0] : idColour(front);
      for (let o = 0; o < bytes.length; o += 4) bytes.set([...rgb, 255], o);
    },
  } as unknown as THREE.WebGLRenderer;
}

const partsOf = (s: ShipScene) => s.ids().map((id) => ({ id, mesh: s.object(id) as THREE.Mesh }));

describe('box select through faces', () => {
  it('two parts one behind the other: the solid box takes the front one, the through box takes both', () => {
    const s = twoBoxes();
    const cam = frontCamera();
    const rect = [90, 90, 110, 110] as const;
    const r = idRenderer(s, cam);
    expect(partsInView(r, s, cam, SIZE, rect, new Set())).toEqual([1]);
    expect(partsInRectThrough(partsOf(s), cam, SIZE, rect).sort()).toEqual([1, 2]);
    // X-Ray or wireframe on: the view's box goes through.
    s.setDisplay({ ...DEFAULT_DISPLAY, xray: true });
    expect(partsInView(r, s, cam, SIZE, rect, new Set()).sort()).toEqual([1, 2]);
    s.setDisplay({ ...DEFAULT_DISPLAY, shading: 'wireframe' });
    expect(partsInView(null, s, cam, SIZE, rect, new Set()).sort()).toEqual([1, 2]);
    // Locked (skipped) and hidden parts are never taken.
    expect(partsInView(null, s, cam, SIZE, rect, new Set([1]))).toEqual([2]);
    s.setShown(new Set([2]));
    expect(partsInView(null, s, cam, SIZE, rect, new Set())).toEqual([1]);
  });

  it("a rect inside one big triangle takes its part; a rect beside a part's box takes nothing", () => {
    // One triangle far wider than the rect, its corners and edges all outside it.
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.Float32BufferAttribute([-20, 0, -20, 20, 0, -20, 0, 0, 20], 3));
    g.computeBoundingBox();
    const mesh = new THREE.Mesh(g, new THREE.MeshBasicMaterial());
    mesh.updateMatrixWorld(true);
    const cam = frontCamera();
    expect(partsInRectThrough([{ id: 7, mesh }], cam, SIZE, [98, 98, 102, 102])).toEqual([7]);
    // The rect's corners given either way round.
    expect(partsInRectThrough([{ id: 7, mesh }], cam, SIZE, [102, 102, 98, 98])).toEqual([7]);
    // The view's top left corner: inside the triangle's screen box, beside the triangle itself.
    expect(partsInRectThrough([{ id: 7, mesh }], cam, SIZE, [0, 0, 4, 4])).toEqual([]);
    // A rect beside a small part's screen box.
    expect(partsInRectThrough(partsOf(twoBoxes()), cam, SIZE, [0, 0, 20, 20])).toEqual([]);
    // A triangle edge crossing the rect (corners outside it on both sides) takes the part too.
    const thin = new THREE.BufferGeometry();
    thin.setAttribute('position', new THREE.Float32BufferAttribute([-20, 0, 0, 20, 0, 0, 20, 0, 0.01], 3));
    thin.computeBoundingBox();
    const line = new THREE.Mesh(thin, new THREE.MeshBasicMaterial());
    line.updateMatrixWorld(true);
    expect(partsInRectThrough([{ id: 8, mesh: line }], cam, SIZE, [95, 95, 105, 105])).toEqual([8]);
    // A part behind the camera is never taken.
    const behind = new THREE.Mesh(g, new THREE.MeshBasicMaterial());
    behind.position.set(0, -60, 0);
    behind.updateMatrixWorld(true);
    expect(partsInRectThrough([{ id: 9, mesh: behind }], cam, SIZE, [90, 90, 110, 110])).toEqual([]);
  });

  it('a moved part is boxed where it is drawn (its world matrix), not where its geometry sits', () => {
    const s = twoBoxes();
    const cam = frontCamera();
    // Part 2 drawn 20 ft to the right: no longer under the middle.
    s.setPreview([2], [1, 0, 0, 20, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4);
    s.root.updateMatrixWorld(true);
    expect(partsInRectThrough(partsOf(s), cam, SIZE, [90, 90, 110, 110])).toEqual([1]);
  });
});
