// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../../format/binary';
import type { SimilarBy } from './similar';

/** An edge: its two corners (each within FUZZ of the part's corner), or the edge nearest a point. */
export type EdgeRef = {
    a: Vec3;
    b: Vec3;
} | {
    near: Vec3;
};

/**
 * Faces of one part: by index in its faces; or the faces reached from face `seed` across edges bending less than
 * `maxAngleDeg` (20 by default); or the faces whose corners all lie in the box from `box[0]` to `box[1]`; or the faces
 * alike, by `by`, to any of the faces `like` names (similar.ts similarFaces; Blender's Select Similar takes every
 * selected face as a seed); or, of a body that keeps its lines, the areas with these ids.
 */
export type FaceSelector = {
    faces: readonly number[];
} | {
    seed: number;
    maxAngleDeg?: number;
} | {
    box: readonly [Vec3, Vec3];
} | {
    like: number | readonly number[];
    by: SimilarBy;
} | {
    areas: readonly number[];
};
