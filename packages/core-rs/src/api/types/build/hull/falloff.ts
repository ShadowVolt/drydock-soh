// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** With t = 1 - distance / reach, the share of a move: t²(3 - 2t), √(t(2 - t)), √t, t², t, 1. */
export type FalloffShape = 'smooth' | 'sphere' | 'root' | 'sharp' | 'linear' | 'constant';

export interface Falloff {
    /** How far from the points picked a point still moves, in feet. 0: only those picked. */
    reach: number;
    /** 'smooth' by default. */
    shape?: FalloffShape;
    /** The distance is measured over the surface, and what no surface leads to stays. Off by default: straight through space. */
    connected?: boolean;
}
