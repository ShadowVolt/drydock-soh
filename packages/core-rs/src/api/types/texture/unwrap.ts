// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { UvLayer } from '../companion/surface-uv';
import type { Vec3 } from '../format/binary';
import type { Mat4 } from '../model/mat4';
import type { DensityRole } from './auto-density';
import type { UvCornerRef } from './islands';
import type { SurfaceSources } from './surface-state';
import type { Vec2 } from './uv';

export type UnwrapMethod = 'conformal' | 'facing' | 'face' | 'edges' | 'horizontal' | 'vertical' | 'view' | 'painting' | 'neighbors';

export interface UnwrapOptions {
    method?: UnwrapMethod;
    /** Even out stretch after the conformal map (the as-rigid-as-possible relax): on by default. */
    relax?: boolean;
    layer?: UvLayer;
    /** Keep the look on authored pixels: on by default there (look.ts hasAuthoredPixels); ignored on the Effects layer. */
    keepLook?: boolean;
    /** Feet a repeat for the game's methods and a view's projection: the list's repeat size, else 2. */
    sizeFt?: number;
    /** By Facing's and Edges' angle, in degrees: the game dialog's 2 by default. */
    angleTolDeg?: number;
    /**
     * The game dialog's "Align texture up direction to grid axis" and its axis, for By Facing, By Face, Edges, Horizontal
     * and Vertical: 0 (X), 1 (Y, the dialog's default) or 2 (Z); null turns the alignment off
     * (OpenShoresMain@1c4a45c src/lib/designer/spacecraft/appearance/ausctextureunwrapdlg.cpp:56-61, :83-96).
     */
    alignAxis?: 0 | 1 | 2 | null;
    /**
     * The designer's grid plane for By Facing, By Face, Edges, Horizontal and Vertical: a 4 x 4 matrix, row by row, taking
     * grid coordinates to the design's. Left out, the design's own axes. In the game it is the view's design plane
     * (OpenShoresMain@1c4a45c src/lib/designer/core/audesignertexturewrap.cpp:2065-2066).
     */
    grid?: Mat4;
    /** For 'view': where the view looks from and its right and up, as the camera has them. UVs are p·right and p·up over sizeFt. */
    view?: {
        eye: Vec3;
        right: Vec3;
        up: Vec3;
    };
    /** Copy the result to every other state's same face (sameStateFace), naming the states that can't take it. */
    allStates?: boolean;
    sources?: SurfaceSources;
    /** 'painting': px per foot on the new sheet, or 'auto' (the default: auto-density.ts). */
    density?: number | 'auto';
    /** 'painting': mirror images share texels ('share', the default) or keep their own ('own'). */
    mirror?: 'share' | 'own';
    /** 'painting': whose sheet, for Auto: 'hull' unless every picked part is a kit piece or prop. */
    role?: DensityRole;
    /**
     * Live unwrap (Surface B Task 4, Blender's Live Unwrap): these corners are moved first, by `offset`, or turned by
     * `rotateDeg` or scaled by `scale` about `pivot` (the middle of their bounds when left out), as transformUV moves them
     * (a picture's edge stops it; `aspect` as there), their pins going with them, and the faces are then unwrapped round
     * them, so the pinned corners dragged lead and the rest follows. An island keeps its handedness (each half its own
     * when it is folded on a line) and its proportion (on a square image, when it is skewed as a whole): as it was before
     * the drag, carried along by the drag's turn and scale when that takes the whole island, or two pins or more and every
     * one the island has, or the island's one pin and all corners but a few. With other pins holding it, it isn't carried
     * along.
     */
    drag?: {
        corners: readonly UvCornerRef[];
        offset?: Vec2;
        rotateDeg?: number;
        scale?: Vec2;
        pivot?: Vec2;
        aspect?: number;
    };
}
