// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../../format/binary';
import type { Face } from '../../format/geometry';
import type { FaceAttributesPatch } from './slice';

export type BooleanMode = 'difference' | 'intersect' | 'union';

/**
 * A boolean's faces and what it did. `origin[i]` says which solid face i came from. `seams` are the closed loops of
 * the line where the two solids met, as they are in the result: welded ids valid in `toMesh(result.faces)` (which
 * welds the same way) and their positions. `firstCutFace` is the lowest index of a face of the target the meeting line
 * crossed (null when it crossed none), for notes. `repairedTJunctions` counts triangles split at a corner lying on
 * their edge, `movedToEdge` points of the meeting line moved onto an edge of either solid to clear a sliver, `flipped`
 * sliver edges flipped, `thinKept` the thin triangles kept (see below).
 */
export interface BooleanResult {
    faces: Face[];
    origin: ('a' | 'b')[];
    seams: {
        ids: number[];
        pos: Vec3[];
    }[];
    firstCutFace: number | null;
    repairedTJunctions: number;
    movedToEdge: number;
    flipped: number;
    /**
     * Thin triangles left in faces the cut made or rebuilt (slivers as faceFaults counts them) that the repair couldn't
     * clear and kept, since each is at least THIN_FLOOR_FT across at its narrowest, has area, and has every corner normal
     * within 89 degrees of its own. faceFaults(faces).slivers is exactly this plus the slivers of faces the cut never
     * touched, which come back as given.
     */
    thinKept: number;
}

/**
 * Options for booleanFaces. `newFaces`: the cutter's faces in the result keep their own attribute bytes (`'own'`, the
 * default), or take those of the target's first cut face with `fromCut` applied over them (when the meeting line
 * crossed no face of the target, the cutter's own with `fromCut` over them). `what` begins every refusal.
 */
export interface BooleanOptions {
    newFaces?: 'own' | {
        fromCut: FaceAttributesPatch;
    };
    what?: string;
}
