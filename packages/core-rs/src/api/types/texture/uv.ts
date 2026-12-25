// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

export type Vec2 = readonly [number, number];

/**
 * Faces to lay out: part `part`'s, all of them or those listed (by index in the part's mesh, or in each state's for a
 * door, landing gear, lift or turret: `state` picks one, every state by default). A whole part skips flat-colour
 * (zero-UV) faces, overlays and effect faces unless `include` is 'all'; faces named by index are always laid out.
 */
export interface UvSelection {
    part: number;
    faces?: readonly number[] | 'all';
    state?: number | 'all';
    include?: 'default' | 'all';
}

/** The sides a wrap's seam may go: the ship's (front is +y, right +x, top +z). */
export type SeamSide = 'front' | 'back' | 'left' | 'right' | 'top' | 'bottom';
