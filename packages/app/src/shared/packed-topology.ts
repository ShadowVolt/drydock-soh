// SPDX-License-Identifier: MIT
// A part's welded view (core's MeshTopology) packed into typed arrays, for the document worker to send with a step on
// the part edit mode is open on, so the page never welds a big part after each step itself (Task 10 review I-5).
// Nested arrays of numbers clone slowly and arrive as tens of thousands of small objects; flat typed arrays copy in one
// go. The page and the worker both import this file: no DOM, Node or worker APIs.
import type * as api from '@drydock-soh/core/api';

export interface PackedTopology {
  /** The part's id. */
  part: number;
  /** x, y, z of each point in turn. */
  points: Float64Array;
  /** The two ends of each edge in turn. */
  edges: Uint32Array;
  /** Where each face's corner ids start in faceIds, and one more for the end: faces.length + 1 entries. */
  faceStarts: Uint32Array;
  faceIds: Uint32Array;
  /** Where each face's triangles start in triangles, counted in triangles, and one more for the end. */
  cornerStarts: Uint32Array;
  /** Three point ids for each triangle of each face in turn. */
  triangles: Uint32Array;
  /** For each stored face, the number of the face it is of: the lowest stored face of it. */
  face: Uint32Array;
  /** The faces' loops end to end, by point: loop k is of the face numbered loopFaces[k], from loopStarts[k] on. */
  loopFaces: Uint32Array;
  loopStarts: Uint32Array;
  loopPoints: Uint32Array;
  /** The two ends of each edge inside a face, hidden until Show Triangles. */
  inner: Uint32Array;
}

/** A welded view without core's quad pairs, which the page doesn't go by: what most of the page needs of one. */
export type Welded = Omit<api.MeshTopology, 'pairs'>;

/** The welded view as the page holds it: which stored faces are one face, and the edges hidden inside faces. */
export interface Topology extends Welded {
  /** For each stored face, the number of the face it is of: the lowest stored face of it. */
  readonly face: readonly number[];
  /** The edges inside faces, by their two points. */
  readonly inner: readonly (readonly [number, number])[];
  /**
   * The rest is of a body that keeps its lines (renderer/model/body/body-topology.ts), and left out for all others. A face is an area there, an edge a line. The places
   * each edge is drawn through, from its first point to its second.
   */
  readonly curves?: readonly (readonly api.Vec3[])[];
  /** 1 for an edge that is hard. */
  readonly hard?: Uint8Array;
  /** Each face's area, by its id: what an edit names it by ({ areas }). */
  readonly areas?: readonly number[];
  /** The ids of the points and of the edges' lines, by which a pick goes through a step. */
  readonly ids?: { readonly points: ArrayLike<number>; readonly lines: ArrayLike<number> };
  /** The body it is of: the part's own, or the one that its step `cut` was made with. Ids are of one body. */
  readonly of?: { readonly part: number; readonly cut: number | null };
  /** What its areas look like: three corners a triangle, three numbers a corner, wound as stored faces are, and the face of each triangle. */
  readonly skin?: { readonly positions: ArrayLike<number>; readonly face: ArrayLike<number> };
  /** Each face's stored faces in the part: what of the part lies on the area. */
  readonly stored?: readonly (readonly number[])[];
  /** Where the part shows a cut in place of the body: the cut's rim and the edges of its walls, each with the step that made it. */
  readonly cuts?: readonly { readonly a: api.Vec3; readonly b: api.Vec3; readonly step: number }[];
}

/** The welded view `p` holds, as core's meshTopology gives it (not frozen: nothing on the page changes it). */
export function unpackTopology(p: PackedTopology): Topology {
  const points: api.Vec3[] = new Array(p.points.length / 3);
  for (let i = 0; i < points.length; i++) points[i] = [p.points[3 * i]!, p.points[3 * i + 1]!, p.points[3 * i + 2]!];
  const edges: [number, number][] = new Array(p.edges.length / 2);
  for (let i = 0; i < edges.length; i++) edges[i] = [p.edges[2 * i]!, p.edges[2 * i + 1]!];
  const count = p.faceStarts.length - 1;
  const faces: number[][] = new Array(count);
  const corners: [number, number, number][][] = new Array(count);
  for (let f = 0; f < count; f++) {
    faces[f] = Array.from(p.faceIds.subarray(p.faceStarts[f]!, p.faceStarts[f + 1]!));
    const tris: [number, number, number][] = [];
    for (let j = p.cornerStarts[f]!; j < p.cornerStarts[f + 1]!; j++) tris.push([p.triangles[3 * j]!, p.triangles[3 * j + 1]!, p.triangles[3 * j + 2]!]);
    corners[f] = tris;
  }
  const inner: [number, number][] = new Array(p.inner.length / 2);
  for (let i = 0; i < inner.length; i++) inner[i] = [p.inner[2 * i]!, p.inner[2 * i + 1]!];
  return { points, edges, faces, corners, face: Array.from(p.face), inner };
}
