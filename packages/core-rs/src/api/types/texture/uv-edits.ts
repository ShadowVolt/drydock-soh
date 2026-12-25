// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { UvLayer } from '../companion/surface-uv';
import type { Vec3 } from '../format/binary';
import type { UvCornerRef } from './islands';
import type { SurfaceSources } from './surface-state';
import type { Vec2 } from './uv';

/** transformUV's transform: the game's moves (scale, then turn, then move), on what, about where, on which layer. */
export interface UvTransform {
    readonly offset?: Vec2;
    readonly rotateDeg?: number;
    readonly scale?: Vec2;
    /** 'faces' (the default: every corner of the faces picked), islands by id (read from the faces picked), or corners. */
    readonly target?: 'faces' | {
        readonly islands: readonly string[];
    } | {
        readonly corners: readonly UvCornerRef[];
    };
    /** 'bounds' (the default: the middle of the target's UV bounds), 'each' (every island about its own bounds' middle), or a UV. */
    readonly pivot?: 'bounds' | 'each' | Vec2;
    readonly layer?: UvLayer;
    /**
     * The image's width over its height: the turn is made at that proportion, so a turned island keeps its shape on the
     * image. 1 when left out: the game's own turn, in plain UV.
     */
    readonly aspect?: number;
    readonly allStates?: boolean;
    /** Re-lay a picture's pixels so the faces keep their look: false by default (G, R and S slide UVs over a fixed image). */
    readonly keepLook?: boolean;
    readonly sources?: SurfaceSources;
}

/** A 3D edge of a part by its ends. */
export interface UvEdge {
    readonly part: number;
    readonly state?: number;
    readonly a: Vec3;
    readonly b: Vec3;
}
