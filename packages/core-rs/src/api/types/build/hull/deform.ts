// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../../format/binary';
import type { Face } from '../../format/geometry';
import type { Vec2 } from '../shapes';

/** What a deformer does. A Vec2 taper scale is for a world axis only: the two scales across it, x→(y, z), y→(z, x), z→(x, y). */
export type DeformSpec = {
    taper: {
        scale: number | Vec2;
    };
} | {
    twist: {
        angleDeg: number;
    };
} | {
    bend: {
        angleDeg: number;
        toward: Vec3;
    };
};

/**
 * Where a deformer acts: places `from` to `to` along the unit `axis` measured from `through` (default the origin).
 * `ease` (taper and twist only): how the deformation grows over the range, 'linear' (the default) or 'smooth'
 * (3w² - 2w³).
 */
export interface DeformRange {
    axis: 'x' | 'y' | 'z' | Vec3;
    through?: Vec3;
    from: number;
    to: number;
    ease?: 'linear' | 'smooth';
    /** Target state mesh for State parts. */
    state?: number;
}

/** What a deformer made: the faces; how many moved quads became two triangles; how many corner normals more than 89 degrees from their triangle took its own normal; the edges too coarse for the turn. */
export interface Deformed {
    faces: Face[];
    bentQuads: number;
    normalsPulled: number;
    coarse: {
        at: Vec3;
        turnDeg: number;
    }[];
}
