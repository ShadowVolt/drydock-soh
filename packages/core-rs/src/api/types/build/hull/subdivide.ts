// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { EdgeRef } from './select';

/** One named crease edge, with an optional sharpness weight in 0..=1 (default 1). */
export type CreaseEdge = EdgeRef & {
    weight?: number;
};

/** How to subdivide. See subdivideMesh. */
export interface SubdivideOptions {
    levels?: number;
    mode?: 'smooth' | 'flat';
    creaseDeg?: number;
    creases?: readonly CreaseEdge[];
    maxTriangles?: number;
    /** Target state mesh for State parts. */
    state?: number;
}
