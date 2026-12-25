// SPDX-License-Identifier: MIT
// The welded view the document worker sends with a step on the part edit mode is open on (Task 10 review I-5): packed
// into typed arrays for the trip, and back to what core's meshTopology gives.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { unpackTopology, type PackedTopology } from '../src/shared/packed-topology';

/** `t`, part `part`'s welded view, packed. Each array has a buffer of its own. */
function packTopology(part: number, t: api.MeshTopology): PackedTopology {
  const points = new Float64Array(t.points.length * 3);
  t.points.forEach((p, i) => points.set(p, 3 * i));
  const edges = new Uint32Array(t.edges.length * 2);
  t.edges.forEach((e, i) => edges.set(e, 2 * i));
  const faceStarts = new Uint32Array(t.faces.length + 1);
  let n = 0;
  t.faces.forEach((c, f) => {
    faceStarts[f] = n;
    n += c.length;
  });
  faceStarts[t.faces.length] = n;
  const faceIds = new Uint32Array(n);
  t.faces.forEach((c, f) => faceIds.set(c, faceStarts[f]!));
  const cornerStarts = new Uint32Array(t.corners.length + 1);
  let k = 0;
  t.corners.forEach((tris, f) => {
    cornerStarts[f] = k;
    k += tris.length;
  });
  cornerStarts[t.corners.length] = k;
  const triangles = new Uint32Array(k * 3);
  t.corners.forEach((tris, f) => tris.forEach((tri, j) => triangles.set(tri, 3 * (cornerStarts[f]! + j))));
  const face = Uint32Array.from(t.faces, (_, f) => Math.min(f, t.pairs[f] ?? f));
  const none = new Uint32Array(0);
  return { part, points, edges, faceStarts, faceIds, cornerStarts, triangles, face, loopFaces: none, loopStarts: new Uint32Array(1), loopPoints: none, inner: none };
}

describe('a packed welded view', () => {
  it('unpacks to what meshTopology gives, quads, tri pairs and polygons alike', () => {
    const quads = api.mesh([[0, 0, 0], [1, 0, 0], [2, 0, 0], [0, 1, 0], [1, 1, 0], [2, 1.2, 0.3]], [[0, 1, 4, 3], [1, 2, 5, 4]]) as api.Face[];
    const box = api.box([0, 0, 0], [2, 3, 4]) as api.Face[];
    const fan = api.mesh([[0, 0, 0], [2, 0, 0], [3, 1, 0], [2, 2, 0], [0, 2, 0]], [[0, 1, 2, 3, 4]]) as api.Face[];
    for (const faces of [quads, box, fan, [...box, ...fan]]) {
      const t = api.meshTopology(faces);
      const p = packTopology(7, t);
      expect(p.part).toBe(7);
      const { pairs, ...welded } = t;
      expect(unpackTopology(p)).toEqual({ ...welded, face: pairs.map((q, f) => Math.min(f, q ?? f)), inner: [] });
    }
  });

  it('travels as typed arrays of their own, which a structured clone copies without the rest of a buffer', () => {
    const p = packTopology(1, api.meshTopology(api.box([0, 0, 0], [1, 1, 1]) as api.Face[]));
    for (const v of Object.values(p)) {
      if (typeof v === 'number') continue;
      expect(ArrayBuffer.isView(v)).toBe(true);
      expect((v as ArrayBufferView).byteOffset).toBe(0);
      expect((v as ArrayBufferView).byteLength).toBe((v as ArrayBufferView).buffer.byteLength);
    }
    expect(unpackTopology(structuredClone(p))).toEqual(unpackTopology(p));
  });
});
