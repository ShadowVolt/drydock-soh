// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec2 } from '../shapes';

/** One point of a profile as profileBends reports it. */
export interface ProfileBend {
    /** The point's number. */
    corner: number;
    /** How far the outline turns at this point, 0 for a straight run to 180 for a spike, in degrees. */
    bendDeg: number;
    /** Whether smoothing shows it as a hard edge: the turn is past the crease angle. */
    hard: boolean;
}

/**
 * A section as JSON: a list of points, or one of the named forms (the arguments of roundedRectProfile,
 * ellipseProfile, splineProfile, mirrorProfile and chamferedProfile).
 */
export type ProfileSpec = readonly Vec2[] | {
    readonly roundedRect: {
        readonly width: number;
        readonly height: number;
        readonly radius: number | readonly [number, number, number, number];
        readonly segments?: number;
    };
} | {
    readonly ellipse: {
        readonly width: number;
        readonly height: number;
        readonly segments?: number;
    };
} | {
    readonly spline: {
        readonly control: readonly Vec2[];
        readonly points: number;
        readonly kind?: 'catmull-rom' | 'bezier';
    };
} | {
    readonly mirror: {
        readonly half: readonly Vec2[];
        readonly axis?: 'u' | 'v';
    };
} | {
    readonly chamfered: {
        readonly points: readonly Vec2[];
        readonly chamfer: number | readonly number[];
    };
};
