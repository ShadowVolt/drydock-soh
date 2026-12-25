// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { EdgeRef } from './select';

/** How to subdivide. See subdivideMesh. */
export interface SubdivideOptions {
    levels?: number;
    mode?: 'smooth' | 'flat';
    creaseDeg?: number;
    creases?: readonly EdgeRef[];
    maxTriangles?: number;
}
