// SPDX-License-Identifier: MIT
// Time budgets of the open texture on made parts of 45,000 triangles and 15 textures: showing it alone, lighting a strip, and
// finding what the pointer is over. Run with npm run test:perf.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { facesAt } from '../src/renderer/surface/use-faces';
import { partHit } from '../src/renderer/view/landing';
import type { ShipScene } from '../src/renderer/view/ship-scene';
// Test-only deep import: a real PNG for the sheet.
import { encodePng } from '../../../tools/test/png';
import { installFakeDom } from './helpers/fake-dom';
import { listed, plainScene, settle, shipRig } from './helpers/ship-rig';

const PARTS = 150;
const [NX, NY] = [15, 10];
const TEXTURES = 15;
const NONE: ReadonlySet<number> = new Set();

/** One wall of NX by NY quads, 0.5 ft each, in the plane x = `x`: the first is the nearest to an eye far out on +x. */
function wall(x: number): api.Edit {
  const points: [number, number, number][] = [];
  for (let j = 0; j <= NY; j++) for (let i = 0; i <= NX; i++) points.push([x, i / 2, j / 2]);
  const at = (i: number, j: number): number => j * (NX + 1) + i;
  const quads: number[][] = [];
  for (let j = 0; j < NY; j++) for (let i = 0; i < NX; i++) quads.push([at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
  return api.addPartOfType('Mesh', { faces: api.mesh(points, quads) });
}

/** 150 walls one behind the other, each with two textures: 45,000 triangles. Tex-1's faces lie on four strips, one a row of a wall by turns. */
const ship = (() => {
  const strips = [0, 0.25, 0.5, 0.75];
  const edits: api.Edit[] = [
    api.setPaletteSlot(0, { texLibId: 0, image: encodePng(64, 256, new Uint8Array(64 * 256 * 3).fill(120)), imageName: 'sheet' }),
    ...Array.from({ length: PARTS }, (_, i) => wall(-i)),
  ];
  const half = Array.from({ length: (NX * NY) / 2 }, (_, f) => f);
  for (let i = 0; i < PARTS; i++) {
    edits.push(api.setFaceAttributes(i + 1, 'all', { texIndex: i % TEXTURES }), api.setFaceAttributes(i + 1, half, { texIndex: 0 }));
    // Each row of quads runs along its strip, a repeat every 4 ft.
    edits.push(...half.map((face) => {
      const v = strips[Math.floor(face / NX) % 4]! + 0.02;
      const u = (face % NX) / 8;
      return api.setUVs({ part: i + 1, face }, [[u, v], [u + 0.125, v], [u + 0.125, v + 0.2], [u, v], [u + 0.125, v + 0.2], [u, v + 0.2]]);
    }));
  }
  const d = api.applyEdits(api.newDesign('spacecraft', 'Walls'), edits).design;
  const c = listed(Array.from({ length: TEXTURES }, (_, i) => [`T${i + 1}`, i] as const));
  return { d, c, use: api.trimUse(d, c, 'tex-1') };
})();

function scene(): ShipScene {
  const s = plainScene();
  s.load(ship.d);
  return s;
}

/** The middle of ten runs of `f`, in ms, after three that aren't counted. */
function middle(f: (i: number) => void): number {
  const took: number[] = [];
  for (let i = 0; i < 13; i++) {
    const from = performance.now();
    f(i);
    if (i >= 3) took.push(performance.now() - from);
  }
  return took.sort((a, b) => a - b)[5]!;
}

describe('the open texture keeps up on 45,000 triangles', () => {
  it('the ship is as large as that, and its sheet has strips', () => {
    const s = scene();
    expect(s.ids().reduce((n, id) => n + s.drawnMaps(id)!.drawnToFace.length, 0)).toBe(45_000);
    expect(ship.use.places.length).toBeGreaterThanOrEqual(3);
  });

  it('setOnly takes under 60 ms', () => {
    const s = scene();
    const faces = [0, 1].map((i) => api.facesWhere(ship.d, ship.c, { texture: `tex-${i + 1}` }));
    expect(middle((i) => s.setOnly(faces[i % 2]!, 'texture'))).toBeLessThan(60);
  });

  it('a change of the lit strip takes under 8 ms, from the strip to the bytes and lines', async () => {
    const dom = installFakeDom();
    try {
      const r = shipRig(ship.d, ship.c, ship.use);
      r.texture.set('tex-1');
      await settle();
      const ids = ship.use.places.map((p) => p.id);
      expect(middle((i) => r.open.point({ place: ids[i % 3]! }))).toBeLessThan(8);
      expect(r.scene.litEdges).toBeGreaterThan(0);
    } finally {
      dom.restore();
    }
  });

  it('finding the face under the pointer takes under 8 ms, the glass round it or not', () => {
    const s = scene();
    // Through every wall of the ship: the most a ray can meet.
    const ray = new THREE.Ray(new THREE.Vector3(50, 1.1, 0.8), new THREE.Vector3(-1, 0, 0));
    expect(partHit(s, ray, NONE)?.part).toBe(1);
    expect(middle(() => void partHit(s, ray, NONE))).toBeLessThan(8);
    s.setOnly(api.facesWhere(ship.d, ship.c, { texture: 'tex-2' }), 'texture');
    expect(middle(() => void partHit(s, ray, NONE))).toBeLessThan(8);
  });

  it('the faces that show a spot of the picture are found in under 2 ms', () => {
    expect(middle((i) => void facesAt(ship.use, [0.05 + (i % 10) / 20, 0.1]))).toBeLessThan(2);
  });
});
