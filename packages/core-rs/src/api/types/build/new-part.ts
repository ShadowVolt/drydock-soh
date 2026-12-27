// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';
import type { Face } from '../format/geometry';

/**
 * Where a new part goes, by its reference's placement:
 * - `{ faces }` for 'faces' and 'state-faces': the part's faces, or a state part's first state.
 * - `{ at, facing, size?, up? }` for 'floor-quad', 'wall-quad' and 'point': the quad's centre, the way it faces, its
 *   [width, height] in feet (QUAD_SIZE_BY_TYPE_FT for its type, else DEFAULT_QUAD_SIZE_FT, when left out) and, optionally, its up (ul − ll). See newPart for
 *   how each lies.
 * - `{ from, to, facing? }` for 'segment': a walk or ladder path's ends, or a fence's, stored exactly as given. A
 *   ladder's `from` is its bottom and `to` its top (the climber goes from end 1 to end 2; a ladder given top first
 *   climbs down), and its `facing` is the way its climber faces.
 */
export type PartGeometry = {
    faces: Face[];
} | {
    at: Vec3;
    facing: Vec3;
    size?: [number, number];
    up?: Vec3;
} | {
    from: Vec3;
    to: Vec3;
    facing?: Vec3;
};

/** Where a station's operator is, when not where newPart puts them. */
export interface OperatorOptions {
    /** How far in front of the screen's centre, along the floor, in feet. */
    distance?: number;
    /** How far above the floor there, in feet: a seat's height, or 0 to stand, by default. */
    height?: number;
    /** The place itself, the hips of a seated operator or the feet of a standing one; instead of distance and height. */
    at?: Vec3;
    /** A point they face instead of the screen (m_OperatorFacing). */
    facing?: Vec3;
}

export interface NewPartOptions {
    group?: string;
    /** Stations only. */
    operator?: OperatorOptions;
    /** addPartOfType with a Hull or Mesh part: every face shows one flat color and no texture, on no slot of its own. A Hull's bare faces do when left out; false puts them on the hull material. */
    flatColor?: boolean;
}
