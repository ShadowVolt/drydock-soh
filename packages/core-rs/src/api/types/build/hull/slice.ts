// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { QColor, Vec3 } from '../../format/binary';
import type { Face, FaceAttr } from '../../format/geometry';

/** A plane: a point on it and its normal, which need not be unit length. A trim removes the side the normal points to. */
export interface Plane {
    point: Vec3;
    normal: Vec3;
}

/** A face attribute change, as setFaceAttributes takes one: each named attribute set, or cleared with null. */
export type FaceAttributesPatch = Partial<Record<keyof FaceAttr, number | QColor | null>>;

/** How sliceFaces slices. */
export interface SliceOptions {
    /** 'trim' (the default) keeps the side the normal points away from and caps the cut; 'split' only adds the cut's edges. */
    mode?: 'trim' | 'split';
    /**
     * Split only: the cut is kept to a rectangle on the plane centred on its point, `halfU` either way along `u` (taken
     * square to the normal) and `halfV` either way along normal x u.
     */
    within?: {
        u: Vec3;
        halfU: number;
        halfV: number;
    };
    /** Attributes set on the cap over those it takes (of the first face it replaces, else of the first face cut). */
    capAttributes?: FaceAttributesPatch;
    /** Target state mesh for State parts. */
    state?: number;
}

/** What sliceFaces made: the faces (caps last), corners snapped onto the plane, faces cut, and cap faces made. */
export interface Sliced {
    faces: Face[];
    snapped: number;
    cutFaces: number;
    capFaces: number;
}
