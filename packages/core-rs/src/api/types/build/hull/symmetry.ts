// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Face } from '../../format/geometry';

/** Where a symmetry's plane is and what it does. See symmetrizeFaces and the symmetrizePart edit. */
export interface SymmetrySpec {
    /** The axis square to the plane: 'x' (the default), 'y' or 'z'. */
    axis?: 'x' | 'y' | 'z';
    /** Where the plane crosses the axis, feet; 0 by default. */
    at?: number;
    /** The side kept and mirrored: 'positive' (the default) or 'negative'. */
    keep?: 'positive' | 'negative';
    /** symmetrizePart only: a part to make the mirror image of the part, or 'new' for a new part. */
    twin?: number | 'new';
    /** Target state mesh for State parts. */
    state?: number;
}

/** What symmetrizeFaces made: the faces, the faces dropped, the seam's points, the corners snapped, and its notes. */
export interface Symmetrized {
    faces: Face[];
    /** Faces dropped: those on the far side (after the split) and those lying in the plane. */
    dropped: number;
    /** Points on the plane the two halves share. */
    seamPoints: number;
    /** Corners moved onto the plane, by the split's snap and the exact pass after it. */
    snapped: number;
    /** What a person should hear: faces in the plane that weren't a cap. */
    notes: string[];
}

/** A part to keep symmetric while edits run, with the plane and side (and any numbered twin) as for symmetrizePart. */
export type SymmetryLink = SymmetrySpec & {
    part: number;
};
