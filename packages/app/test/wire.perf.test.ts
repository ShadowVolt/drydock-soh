// SPDX-License-Identifier: MIT
// The wireframe's page-side time budget (plan E1 Task 12, fix round 2): the document worker welds a part and sends its
// edges (shared/wire-edges.ts); mapping a 50,000-triangle part's edges onto its drawn buffer (wireIndex) takes under
// 20 ms, so an answer never holds up a frame. In the perf group (pre-flight F14), one file at a time.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { questions } from '../src/shared/questions';
import { wireIndex, wireOfTopology } from '../src/shared/wire-edges';

describe('wireIndex time', () => {
  it("a 50,000-triangle part's wire mapped in under 20 ms", () => {
    // A 125 by 200 grid of quads (two triangles each) on z = 0: 50,000 triangles, 25,000 faces.
    const W = 125, H = 200;
    const vs: api.Vec3[] = [];
    for (let y = 0; y <= H; y++) for (let x = 0; x <= W; x++) vs.push([x, y, 0]);
    const polys: number[][] = [];
    for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) polys.push([y * (W + 1) + x, y * (W + 1) + x + 1, (y + 1) * (W + 1) + x + 1, (y + 1) * (W + 1) + x]);
    const faces = api.mesh(vs, polys) as api.Face[];
    const maps = questions.drawFaces(faces, faces.map(() => 0));
    expect(maps.drawnToFace.length).toBe(50_000);
    // The worker's side, not timed here.
    const wire = wireOfTopology(faces, api.meshTopology(faces));
    const hidden = new Set([1, 2, 3]);
    wireIndex(wire, maps.drawnToFace, maps.drawnToTri, maps.triCounts, hidden); // warm up
    const t0 = performance.now();
    const edges = wireIndex(wire, maps.drawnToFace, maps.drawnToTri, maps.triCounts, hidden);
    const ms = performance.now() - t0;
    expect(edges.length / 2).toBeGreaterThan(W * (H + 1) + H * (W + 1) - 10);
    expect(ms).toBeLessThan(20);
  });
});
