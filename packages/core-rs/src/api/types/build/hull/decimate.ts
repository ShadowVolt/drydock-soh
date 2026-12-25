// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../../format/binary';
import type { Face } from '../../format/geometry';

/**
 * Why decimateMesh stopped: the target met; no collapse left that is allowed, at least one of them held back only by
 * maxErrorFt ('error'); or no collapse left that is allowed, maxErrorFt or no ('no-collapse').
 */
export type DecimateStop = 'target' | 'error' | 'no-collapse';

/**
 * What to decimate to: a triangle count (for several parts, their total), a share of the triangles now (above 0 and
 * below 1), or as far as an error bound in feet allows.
 */
export type DecimateTarget = {
    triangles: number;
} | {
    ratio: number;
} | {
    maxErrorFt: number;
};

/** How decimateFaces and the decimateParts edit decimate. */
export interface DecimateOptions {
    target: DecimateTarget;
    /**
     * With a triangles or ratio target, the furthest in feet a point taken out may be left from the surface (and an open
     * rim or crease from its line): DEFAULT_MAX_ERROR_FT, 1 cm, when left out. A { maxErrorFt } target gives its own.
     */
    maxErrorFt?: number;
    /** Edges bending more than this many degrees are creases, kept (default SMOOTH_CREASE_DEG). */
    creaseDeg?: number;
    /** Points that must stay. */
    locked?: readonly Vec3[];
}

/** What decimateFaces made: the faces, the triangles before and after, how far the surface moved (surfaceDistance, feet), and why it stopped. */
export interface Decimated {
    faces: Face[];
    before: number;
    after: number;
    maxErrorFt: number;
    stoppedBy: DecimateStop;
}
