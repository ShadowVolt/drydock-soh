// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** How a bevel is made. See bevelMesh. */
export interface BevelOptions {
    /** Feet: how far each adjoining face is cut back from the edge, measured in that face. */
    width: number;
    /** Segments across a round strip (default: enough that each turns at most 20 degrees); a chamfer is one. */
    segments?: number;
    /** 'round' (the default) or 'chamfer' (one flat band). */
    profile?: 'round' | 'chamfer';
    /** Target state mesh for State parts. */
    state?: number;
}
