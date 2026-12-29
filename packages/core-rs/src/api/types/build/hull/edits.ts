// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { DecimateOptions } from './decimate';
import type { EdgeRef, FaceSelector } from './select';

/**
 * One end of a bridge, as the edit takes it: faces of a part that a FaceSelector picks (removed, the boundary of them
 * the end's loop), or the opening through an edge (EdgeRef); on part `part`, or on the part being edited when left out.
 */
export type BridgeEnd = {
    part?: number;
    region: FaceSelector;
} | {
    part?: number;
    opening: EdgeRef;
};

/** How decimateParts decimates: DecimateOptions, and whether points where a part meets another stay (the default). */
export interface DecimatePartsOptions extends DecimateOptions {
    keepJoins?: boolean;
    /** Target state mesh for State parts. */
    state?: number;
}
