// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { UvLayer } from '../companion/surface-uv';
import type { SurfaceSources } from './surface-state';

/** What Pack islands did to a texture: its density spread, waste before and after, its sheet, its bytes, islands moved and pinned. */
export interface IslandPackReport {
    pxPerFt: {
        min: number;
        median: number;
        max: number;
    } | null;
    waste: {
        before: number;
        after: number;
    };
    sheetPx: [number, number];
    decodedBytes: number;
    moved: number;
    pinned: number;
}

export interface PackIslandsOptions {
    /** 'uniform' (the default: every island at one px per foot, the most that fits), 'keep' (only moved) or a px per foot; each island's Detail weight scales the one density. */
    density?: 'uniform' | 'keep' | number;
    /** Turn islands a quarter where that fits better: true by default. */
    rotate?: boolean;
    /**
     * A new size for a texture with a slot of its own (1 to 2048 px): one number is its longer side, the other following
     * its shape, or [width, height] as given; its picture is scaled to it first.
     */
    sheetPx?: number | readonly [number, number];
    /** Keep the look on authored pixels (true by default there); false moves the UVs over the fixed image. */
    keepLook?: boolean;
    /**
     * Islands that share texels: 'keep' (the default) lays each such group as one block, so they stay stacked and show
     * what they showed; 'separate' lays every island on its own (final review I1).
     */
    overlaps?: 'keep' | 'separate';
    layer?: UvLayer;
    sources?: SurfaceSources;
}
