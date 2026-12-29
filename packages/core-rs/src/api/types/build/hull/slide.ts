// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../../format/binary';
import type { SymmetrySpec } from './symmetry';

export interface SlideOptions {
    /** How far along its rail each point goes: 0 stays, 1 is the rail's end. Edges take their other rail below 0. */
    factor: number;
    /** Which way is ahead: a point takes the edge that runs most this way; of the first edge's two sides, the one this way is above 0. */
    side?: Vec3;
    /** All points keep the first one's distance in feet, not its share of the rail. */
    even?: boolean;
    /** With even: the distance is kept from the other end. */
    flip?: boolean;
    /** No point leaves its rail; on by default. */
    clamp?: boolean;
    /** Symmetry planes whose points stay on them, as in moveElements. */
    clip?: readonly SymmetrySpec[];
    /** Target state mesh for State parts. */
    state?: number;
}
