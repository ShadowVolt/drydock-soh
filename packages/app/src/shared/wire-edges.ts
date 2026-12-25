// SPDX-License-Identifier: MIT
// The wireframe's lines for a part: exactly the edges of core's welded view (api.meshTopology's edges, so no diagonal
// across a stored quad or across two tri faces core pairs as one quad, and a polygon face's inner edges kept, as edit
// mode's overlay draws them). The document worker, which already welds parts for edit mode, works them out
// (wireOfTopology) and sends them; the page only maps them onto its drawn buffer (wireIndex) and never welds. The worker
// and the page both import this file: no DOM, Node or worker APIs.
import type * as api from '@drydock-soh/core/api';
import type { Welded } from './packed-topology';

/**
 * A part's wire as the worker sends it. `ends`: two corner references for each edge, each `3 * g + c`, corner c of the
 * part's stored triangle g (the faces' triangles counted in order, face by face, every stored one); each end is the
 * first drawable corner at that welded point. `faces`: for each edge the two stored faces that use it, -1 for none,
 * and -2 in the second place when more than two do.
 */
export interface WireEdges {
  readonly ends: Uint32Array;
  readonly faces: Int32Array;
}

/** What the worker answers a wire request with: the wire, stale (a step is on its way), or why it can't. */
export type WireAnswer = { ok: true; wire: WireEdges } | { ok: false; stale: true } | { ok: false; refused: string };

/** Whether stored triangle `t` is drawn by the page (ship-scene.ts partGeometry): three corners, all finite. */
const drawable = (t: readonly { readonly pos: readonly number[] }[]): boolean => t.length === 3 && t.every((c) => c.pos.every(Number.isFinite));

/**
 * The wire of a part whose shown faces are `faces` and welded view `t` (core's meshTopology of those faces):
 * t.edges, each end given as a drawable corner there, with the faces using the edge. An edge with an end no drawable
 * triangle holds is left out.
 */
export function wireOfTopology(faces: readonly api.Face[], t: Welded): WireEdges {
  const n = t.points.length;
  const firstRef = new Int32Array(n).fill(-1);
  let g = 0;
  for (let f = 0; f < faces.length; f++) {
    const tris = faces[f]!.tris;
    const corners = t.corners[f] ?? [];
    for (let k = 0; k < tris.length; k++, g++) {
      const c = corners[k];
      if (!c || !drawable(tris[k]!)) continue;
      for (let j = 0; j < 3; j++) if (firstRef[c[j]!] === -1) firstRef[c[j]!] = 3 * g + j;
    }
  }
  // Each edge by its lower end (CSR), to find the edge a triangle side lies on.
  const E = t.edges.length;
  const count = new Uint32Array(n + 1);
  for (const [a, b] of t.edges) count[Math.min(a, b) + 1]!++;
  for (let p = 0; p < n; p++) count[p + 1]! += count[p]!;
  const at = count.slice(0, n);
  const other = new Uint32Array(E), index = new Uint32Array(E);
  t.edges.forEach(([a, b], e) => {
    const lo = Math.min(a, b), slot = at[lo]!++;
    other[slot] = Math.max(a, b);
    index[slot] = e;
  });
  const edgeOf = (p: number, q: number): number => {
    const lo = Math.min(p, q), hi = Math.max(p, q);
    for (let s = count[lo]!; s < count[lo + 1]!; s++) if (other[s] === hi) return index[s]!;
    return -1;
  };
  const users = new Int32Array(2 * E).fill(-1);
  t.corners.forEach((tris, f) => {
    for (const c of tris) {
      for (let j = 0; j < 3; j++) {
        const e = edgeOf(c[j]!, c[(j + 1) % 3]!);
        if (e < 0) continue;
        const u0 = users[2 * e]!, u1 = users[2 * e + 1]!;
        if (u0 === -1) users[2 * e] = f;
        else if (u0 !== f && u1 === -1) users[2 * e + 1] = f;
        else if (u0 !== f && u1 !== f) users[2 * e + 1] = -2;
      }
    }
  });
  const ends: number[] = [];
  const used: number[] = [];
  t.edges.forEach(([a, b], e) => {
    const ra = firstRef[a]!, rb = firstRef[b]!;
    if (ra < 0 || rb < 0) return;
    ends.push(ra, rb);
    used.push(users[2 * e]!, users[2 * e + 1]!);
  });
  return { ends: Uint32Array.from(ends), faces: Int32Array.from(used) };
}

/** The drawn corner order: stored corner c of a triangle is drawn vertex DRAWN_CORNER[c] of it (drawn as a, c, b). */
const DRAWN_CORNER = [0, 2, 1] as const;

/**
 * The wire as pairs of drawn vertex indices into a part's drawn buffer, whose triangle k is stored triangle
 * `drawnToTri[k]` of stored face `drawnToFace[k]` (ship-scene.ts DrawnMaps), the faces holding `triCounts[f]` stored
 * triangles each. Edges only faces in `hidden` use are left out (edit mode's hidden faces). O(triangles + edges).
 */
export function wireIndex(
  w: WireEdges,
  drawnToFace: Int32Array,
  drawnToTri: Int32Array,
  triCounts: ArrayLike<number>,
  hidden: ReadonlySet<number> | null = null,
): Uint32Array {
  const starts = new Uint32Array(triCounts.length + 1);
  for (let f = 0; f < triCounts.length; f++) starts[f + 1] = starts[f]! + triCounts[f]!;
  const drawnOf = new Int32Array(starts[triCounts.length]!).fill(-1);
  for (let k = 0; k < drawnToFace.length; k++) {
    const g = starts[drawnToFace[k]!]! + drawnToTri[k]!;
    if (g < drawnOf.length) drawnOf[g] = k;
  }
  const vertex = (ref: number): number => {
    const k = drawnOf[Math.floor(ref / 3)] ?? -1;
    return k < 0 ? -1 : 3 * k + DRAWN_CORNER[ref % 3]!;
  };
  const out = new Uint32Array(w.ends.length);
  let o = 0;
  for (let e = 0; 2 * e + 1 < w.ends.length; e++) {
    if (hidden?.size) {
      const f0 = w.faces[2 * e]!, f1 = w.faces[2 * e + 1]!;
      const shown = f1 === -2 || (f0 >= 0 && !hidden.has(f0)) || (f1 >= 0 && !hidden.has(f1));
      if (!shown) continue;
    }
    const a = vertex(w.ends[2 * e]!), b = vertex(w.ends[2 * e + 1]!);
    if (a < 0 || b < 0) continue;
    out[o++] = a;
    out[o++] = b;
  }
  return out.slice(0, o);
}
