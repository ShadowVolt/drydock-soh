// SPDX-License-Identifier: MIT
// Which side of a triangle the game draws, and a part's faces as flat triangle lists drawn that way. The page's scene
// (ship-scene) and the document worker's tool preview both use it, so the winding rule is written once. No DOM and no
// three.js: the worker imports it.
import type * as api from '@drydock-soh/core/api';

/**
 * The unit normal of the side of triangle (a, b, c) the game draws: the corners run clockwise seen from that side, so
 * it is (c - a) × (b - a). The one place the winding rule is written; partGeometry, the item panel's heading and
 * drawnTriangles use it. A triangle with no area gives the zero vector.
 */
export function drawnNormal(a: api.Vec3, b: api.Vec3, c: api.Vec3): api.Vec3 {
  const e1 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
  const e2 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
  let fx = e1[1]! * e2[2]! - e1[2]! * e2[1]!, fy = e1[2]! * e2[0]! - e1[0]! * e2[2]!, fz = e1[0]! * e2[1]! - e1[1]! * e2[0]!;
  const fl = Math.hypot(fx, fy, fz);
  if (fl > 0) { fx /= fl; fy /= fl; fz /= fl; }
  return [fx, fy, fz];
}

const drawable = (t: readonly api.Face['tris'][number][number][]): boolean => t.length === 3 && t.every((c) => c.pos.every(Number.isFinite));

/**
 * `faces` as ship-scene's partGeometry draws them, untextured: each triangle (a, b, c) as (a, c, b), the game's winding
 * turned for three.js, three numbers a corner, with each corner's stored normal, or the drawn side's flat normal where
 * that is zero. Triangles that aren't three finite corners are left out, as there. Fresh arrays, each with a buffer of
 * its own (a structured clone copies a view's whole buffer); empty for no faces.
 */
export function drawnTriangles(faces: readonly api.Face[] | null | undefined): { positions: Float32Array; normals: Float32Array } {
  let n = 0;
  for (const f of faces ?? []) for (const t of f.tris) if (drawable(t)) n++;
  const positions = new Float32Array(9 * n);
  const normals = new Float32Array(9 * n);
  let k = 0;
  for (const f of faces ?? []) {
    for (const t of f.tris) {
      if (!drawable(t)) continue;
      const [a, b, c] = [t[0]!, t[1]!, t[2]!];
      const flat = drawnNormal(a.pos as api.Vec3, b.pos as api.Vec3, c.pos as api.Vec3);
      for (const corner of [a, c, b]) {
        positions[k] = corner.pos[0]; positions[k + 1] = corner.pos[1]; positions[k + 2] = corner.pos[2];
        const q = corner.normal, l = Math.hypot(q[0], q[1], q[2]);
        if (l > 1e-9 && Number.isFinite(l)) { normals[k] = q[0] / l; normals[k + 1] = q[1] / l; normals[k + 2] = q[2] / l; }
        else { normals[k] = flat[0]; normals[k + 1] = flat[1]; normals[k + 2] = flat[2]; }
        k += 3;
      }
    }
  }
  return { positions, normals };
}
