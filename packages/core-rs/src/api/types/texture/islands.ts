// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { UvLayer } from '../companion/surface-uv';

/** One corner of a face: its part, state, face, and corner in tris order (3 a triangle, as setUVs counts them). */
export interface UvCornerRef {
    part: number;
    state?: number;
    face: number;
    corner: number;
}

/** One island: faces of one mesh joined across edges whose two sides' UVs agree. */
export interface Island {
    /** `<part>/<state or ->/<lowest face>/<b|e>`: stable while the faces don't change. */
    id: string;
    part: number;
    state?: number;
    layer: UvLayer;
    /** Face indices in the mesh, ascending. */
    faces: number[];
    /** [u0, v0, u1, v1]: the island's UV bounds. */
    bounds: readonly [number, number, number, number];
    /** Its area in UV (each repeat or picture 1 by 1). */
    areaUv: number;
    /** Its area in square feet. */
    areaFt2: number;
    /** Texture pixels per foot (its slot's image or library texture, at its own size), or null on the Effects layer or with no area. */
    pxPerFt: number | null;
    /** Area-weighted mean of each triangle's stretch in texture pixels (larger scale over smaller, less 1). */
    stretch: number;
    /** The worst triangle's stretch. */
    maxStretch: number;
    /** A corner of it is pinned on its layer (companion surface.uvPins). */
    pinned: boolean;
}
