// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';
import type { Mat4 } from './mat4';

export type HullMotion = 
/** The whole part moved by one matrix (a Parts-level move, turn or scale). */
{
    part: number;
    rigid: Mat4;
}
/** Some of its points moved: each from where it was to where it is now. Points not named stayed. */
 | {
    part: number;
    moved: readonly {
        from: Vec3;
        to: Vec3;
    }[];
}
/**
 * Its faces were made again (a cut, a bevel, a merge, the part deleted): read the surface where a point was. A merge
 * also names where its points went (`points`), for the UV pins on them; overlays still read the surface.
 */
 | {
    part: number;
    reseat: true;
    points?: readonly {
        from: Vec3;
        to: Vec3;
    }[];
};
