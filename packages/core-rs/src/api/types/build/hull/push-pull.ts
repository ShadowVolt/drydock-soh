// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../../format/binary';

/** How a region moves. See pushPullFaces. */
export interface PushPullOptions {
    /** Feet; positive outward (along the normals, or along `direction`). */
    distance: number;
    /** 'normals' (the default): each face square to itself; or one world direction [x, y, z]. */
    direction?: 'normals' | Vec3;
    /** 'flat' (the default): each wall lit as one flat face; 'smooth': lit smooth round the loop. */
    walls?: 'flat' | 'smooth';
    /** true: a new segment also where the faces beside run straight on behind the move, which else stretch; one ahead of it slides all the same. */
    segment?: boolean;
    /** Target state mesh for State parts. */
    state?: number;
}
