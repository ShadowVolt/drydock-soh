// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../../format/binary';
import type { EdgeRef, FaceSelector } from './select';

/** Elements of one Hull or Mesh part, for the edit-mode edits: points (each within FUZZ of a corner of the part), edges, or faces. */
export type MeshElements = {
    points: readonly Vec3[];
} | {
    edges: readonly EdgeRef[];
} | FaceSelector;

/**
 * The part's welded view, as the hull tools see it: points (welded at FUZZ, in toMesh's order), edges (no quad diagonal,
 * and no diagonal between two tri faces that pair as one quad), each stored face's welded corners in drawn order (4 for a
 * quad face, 3 for a tri face), `corners`: each stored face's triangles as welded ids, one triple a stored triangle (for
 * the app's drawn-vertex map), and `pairs`: for each stored face, the other tri face it pairs with as one quad
 * (quadPairs), or null.
 */
export interface MeshTopology {
    readonly points: readonly Vec3[];
    readonly edges: readonly (readonly [number, number])[];
    readonly faces: readonly (readonly number[])[];
    readonly corners: readonly (readonly (readonly [number, number, number])[])[];
    readonly pairs: readonly (number | null)[];
}
