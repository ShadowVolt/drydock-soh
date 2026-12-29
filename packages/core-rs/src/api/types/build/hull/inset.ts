// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** How faces are inset. See insetFaces. */
export interface InsetOptions {
    /** Feet; how far the border reaches in from the edge, measured on the surface's tangent plane. */
    width: number;
    /** 'region' (the default): one border round the region's edge; 'each': every face inset on its own. */
    mode?: 'region' | 'each';
    /** Target state mesh for State parts. */
    state?: number;
}
