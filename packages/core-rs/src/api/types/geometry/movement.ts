// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';
import type { Part } from '../format/parts';

/** Where a move is first blocked (see pathBlocker): the step point and the solid part that blocks it. */
export interface PathBlock {
    /** The step point the game stopped at (`b` for a move of no length). */
    at: Vec3;
    /** The barrier, hull, window, door or landing gear that blocked it. */
    part: Part;
}
