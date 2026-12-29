// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Face } from '../../format/geometry';

/** How a surface is given its thickness. See shellFaces. */
export interface ShellOptions {
    /** Feet, above 0: each face gets this thickness square to itself. */
    thickness: number;
    /** 'in' (the default): the copy goes behind the faces; 'out': in front of them; 'both': half each way. */
    side?: 'in' | 'out' | 'both';
    /** 'flat' (the default): each rim face lit as one flat face; 'smooth': lit smooth round the loop. */
    rim?: 'flat' | 'smooth';
    /** Target state mesh for State parts. */
    state?: number;
}

/** What shellFaces made: the faces, and how many rims (one ring of faces round each open loop). */
export interface Shelled {
    faces: Face[];
    rims: number;
}
