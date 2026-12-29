// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** How many loops a loop cut makes, or where one goes. See loopCutFaces. */
export interface LoopCutOptions {
    count?: number;
    at?: number;
    /** Target state mesh for State parts. */
    state?: number;
}
