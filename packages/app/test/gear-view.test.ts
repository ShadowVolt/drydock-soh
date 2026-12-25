// SPDX-License-Identifier: MIT
// The view's sums for folding gear without the DOM (renderer/view/axis-drag.ts, gear-drag.ts, ship-scene.ts
// placedRuns): where a move takes a point, what a drag past 0 does to a hinge, which edges a click names, and runs of a
// part's faces placed by matrix. The motion's figures are build/GEAR.md's worked examples.
import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import { hingeAt, Outlines } from '../src/renderer/view/axis-drag';
import { pieceMatrix } from '../src/renderer/view/gear-drag';
import { placedRuns, type StateDrawing } from '../src/renderer/view/ship-scene';

const near = (got: readonly number[], want: readonly number[]): void => got.forEach((v, i) => expect(v).toBeCloseTo(want[i]!, 5));

describe("folding gear in the view", () => {
  it("places a foot on a strut as the worked example has it", () => {
    const go: [number, number] = [0.3, 0.7];
    const pieces: api.FoldingPiece[] = [
      { key: 1, faces: 1, moves: [{ kind: 'hinge', at: [0, 0, 4], axis: [1, 0, 0], angleDeg: 90, go }] },
      { key: 2, faces: 1, on: 1, moves: [{ kind: 'hinge', at: [0, 0, 0], axis: [-1, 0, 0], angleDeg: 90, go }] },
    ];
    near(new THREE.Vector3(0, 1, 0).applyMatrix4(pieceMatrix(pieces, 2, 0.5)).toArray(), [0, 3.828427, 1.171573]);
  });

  it("turns a hinge's axis round when the drag passes 0, and keeps the angle over 0", () => {
    const m = hingeAt({ kind: 'hinge', at: [0, 0, 0], axis: [1, 0, 0], angleDeg: 30 }, -45);
    expect([m.axis, m.angleDeg]).toEqual([[-1, 0, 0], 45]);
  });

  it("offers a square's four sides and never its diagonal", () => {
    const square = new Float32Array([0, 0, 0, 2, 0, 0, 2, 2, 0, 0, 0, 0, 2, 2, 0, 0, 2, 0]);
    const down = new THREE.Ray(new THREE.Vector3(1, 0.9, 5), new THREE.Vector3(0, 0, -1));
    const flat = (p: api.Vec3): [number, number] => [p[0] * 100, p[1] * 100];
    expect(new Outlines({ position: square }).at(down, flat, [100, 90])).toHaveLength(4);
    expect(new Outlines({ position: square }).at(down, flat, [100, 2])).toHaveLength(1);
  });

  it("moves each run of stored faces by its own matrix, its normals turned", () => {
    const tri = [0, 0, 0, 1, 0, 0, 0, 1, 0];
    const up = [0, 0, 1, 0, 0, 1, 0, 0, 1];
    const from = { position: new Float32Array([...tri, ...tri]), normal: new Float32Array([...up, ...up]), drawnToFace: new Int32Array([1, 0]) } as unknown as StateDrawing;
    const still = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
    const quarterAboutXAndUp = [1, 0, 0, 0, 0, 0, -1, 0, 0, 1, 0, 5, 0, 0, 0, 1];
    const out = placedRuns(from, [0, 1], [still, quarterAboutXAndUp]);
    near(Array.from(out.position.slice(6, 9)), [0, 0, 6]);
    near(Array.from(out.normal.slice(0, 3)), [0, -1, 0]);
    near(Array.from(out.position.slice(9, 18)), tri);
  });
});
