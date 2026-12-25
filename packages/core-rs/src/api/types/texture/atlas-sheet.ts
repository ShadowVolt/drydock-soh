// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { SurfaceSources } from './surface-state';

/** What an atlas would do: its textures, faces, sheet, density, waste and costs, the slots it frees, tiling baked flat, faces refused, notes. */
export interface AtlasPlan {
    textures: string[];
    faces: number;
    sheetPx: [number, number];
    pxPerFt: number;
    waste: number;
    decodedBytes: number;
    compressedBytes: number;
    freedSlots: number[];
    tilingLost: {
        texture: string;
        pxPerFt: number;
    }[];
    refused: {
        part: number;
        why: string;
    }[];
    notes: string[];
}

export interface AtlasOptions {
    /** Px per foot on the sheet, or 'auto' (the default: autoDensity). */
    density?: number | 'auto';
    /** The sheet's depth: 'auto' (the default: the richest the textures it takes are stored at), 1, 8 or 32. */
    depth?: 'auto' | 1 | 8 | 32;
    /** The sheet's name on the texture list: 'Atlas' by default. */
    name?: string;
    sources?: SurfaceSources;
}
