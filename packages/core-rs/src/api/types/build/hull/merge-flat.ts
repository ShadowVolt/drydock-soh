// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Face } from '../../format/geometry';

/** Options for mergeFlatFaces: `maxDeg`, the most a face of a region may turn from the region's first face (0.3 by default). */
export interface MergeFlatOptions {
    maxDeg?: number;
}

/** What mergeFlatFaces gave: the faces, and how many points it dropped from inside the regions it merged. */
export interface MergedFlat {
    faces: Face[];
    removedPoints: number;
}
