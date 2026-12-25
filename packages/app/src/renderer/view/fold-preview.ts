// SPDX-License-Identifier: MIT
// The faces a drag folds, as they stand at one moment of it: core says once, when the drag starts, how each face of five
// corners or more would be cut and where it would crease (questions.folds, by the points alone); here the ones that have
// left their plane are picked out, so a corner slid along its face shows no crease. Core makes the same cut when the
// drag is confirmed.
import type { FoldsShown } from '@drydock-soh/core-rs';
import type { Topology } from '../../shared/packed-topology';
import { storedOfFace } from '../model/edit-selection';

/** How far a point may stand off its face's plane and the face still be flat (core's FACE_FLAT_FT). */
const FLAT_FT = 0.001;

/** One folded face: its stored faces and the triangles it is cut into, by welded points in stored order. */
export interface FoldCut {
  readonly stored: readonly number[];
  readonly triangles: readonly (readonly [number, number, number])[];
}

/** What a drag shows of its folds: the faces cut anew, and the creases, two welded points each. */
export interface Folded {
  readonly cuts: readonly FoldCut[];
  readonly creases: readonly (readonly [number, number])[];
}

/** The faces of `folds` that have left their plane with the points at `at` (x, y, z of each welded point of `t`). */
export function foldedNow(folds: FoldsShown, t: Topology, at: Float32Array): Folded {
  const cuts: FoldCut[] = [];
  const creases: [number, number][] = [];
  folds.faces.forEach((face, k) => {
    const triangles: [number, number, number][] = [];
    for (let i = folds.starts[k]!; i < folds.starts[k + 1]!; i++) {
      triangles.push([folds.triangles[3 * i]!, folds.triangles[3 * i + 1]!, folds.triangles[3 * i + 2]!]);
    }
    const points = new Set(triangles.flat());
    if (!offPlane(triangles, points, at)) return;
    cuts.push({ stored: storedOfFace(t, face), triangles });
    for (let i = 0; i + 1 < folds.creases.length; i += 2) {
      const [a, b] = [folds.creases[i]!, folds.creases[i + 1]!];
      if (points.has(a) && points.has(b)) creases.push([a, b]);
    }
  });
  return { cuts, creases };
}

/** Whether a point of the face stands off the plane its triangles' areas give through the points' mean. */
function offPlane(triangles: readonly (readonly [number, number, number])[], points: ReadonlySet<number>, at: Float32Array): boolean {
  const n = [0, 0, 0];
  for (const [a, b, c] of triangles) {
    const u = [0, 1, 2].map((k) => at[3 * b + k]! - at[3 * a + k]!);
    const v = [0, 1, 2].map((k) => at[3 * c + k]! - at[3 * a + k]!);
    n[0]! += u[1]! * v[2]! - u[2]! * v[1]!;
    n[1]! += u[2]! * v[0]! - u[0]! * v[2]!;
    n[2]! += u[0]! * v[1]! - u[1]! * v[0]!;
  }
  const length = Math.hypot(n[0]!, n[1]!, n[2]!);
  if (length === 0) return false;
  const mid = [0, 1, 2].map((k) => [...points].reduce((s, p) => s + at[3 * p + k]!, 0) / points.size);
  return [...points].some((p) => Math.abs([0, 1, 2].reduce((s, k) => s + (n[k]! / length) * (at[3 * p + k]! - mid[k]!), 0)) > FLAT_FT);
}
