// SPDX-License-Identifier: MIT
// What Preview lays over a ship's Life Support displays (renderer/preview/air-readings.ts), and that its order of corners is the core's.
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { AirReadings, tileOf } from '../src/renderer/preview/air-readings';
import { questions } from '../src/shared/questions';

describe('the readings of the Life Support displays', () => {
  it('goes through the four working tiles in a second and stays on the others', () => {
    const column = (c: number, now: number): number => Math.round(tileOf(c, 2, now)[0] * 6);
    expect([0, 250, 500, 750, 999, 1_000].map((t) => column(1, t))).toEqual([1, 2, 3, 4, 4, 1]);
    expect([column(0, 600), column(5, 600)]).toEqual([0, 5]);
    expect(tileOf(0, 4, 0).slice(2)).toEqual([0.805, 0.995]);
  });

  it('lays the tile upright over the whole display, as the core draws one', () => {
    // On a wall at y = 5, seen from -y: its left is at -x and its top at +z.
    const d = api.applyEdits(api.newDesign('spacecraft', 'Air'), [api.addPartOfType('StatusLifeSupport', { at: [0, 5, 5], facing: [0, -1, 0], size: [4, 2], up: [0, 0, 1] })]).design;
    const id = d.parts[0]!.id;
    const drawn = questions.drawPart({ design: d, companion: api.EMPTY_COMPANION }, id)!;
    const r = new AirReadings(Uint32Array.from([id, 0, 0]), () => drawn.position);
    r.follow(0, new THREE.Texture());
    const at = r.mesh.geometry.getAttribute('position');
    const uv = r.mesh.geometry.getAttribute('uv');
    const [left, right, bottom, top] = tileOf(0, 0, 0);
    for (let k = 0; k < 6; k++) {
      expect(uv.getX(k)).toBeCloseTo(at.getX(k) < 0 ? left : right, 6);
      expect(uv.getY(k)).toBeCloseTo(at.getZ(k) < 5 ? bottom : top, 6);
    }
    expect(r.mesh.visible).toBe(true);
    r.dispose();
  });
});
