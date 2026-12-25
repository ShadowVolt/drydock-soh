// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { SurfaceSources } from './surface-state';

/** A texture's source as addTexture takes it: a PNG with its path in the design's folder, or a library texture. */
export type AddTextureSource = {
    readonly png: Uint8Array;
    readonly file?: string;
    readonly original?: string;
    readonly name?: string;
} | {
    readonly library: number;
    readonly name?: string;
};

export interface AddTextureOptions {
    readonly depth?: 'auto' | 1 | 8 | 32;
    readonly dither?: boolean;
    /** A Surface (true) or a Picture; the kind guess (guessKind) when left out, and true for a library texture. */
    readonly repeats?: boolean;
}

/** The texture applyTexture puts on faces: one of the list's (its id), a library texture, or a new picture's PNG. */
export type ApplySource = string | {
    readonly library: number;
} | {
    readonly png: Uint8Array;
    readonly name?: string;
    readonly file?: string;
    readonly repeats?: boolean;
    readonly depth?: 'auto' | 1 | 8 | 32;
    readonly dither?: boolean;
    readonly original?: string;
};

export interface ApplyTextureOptions {
    /**
     * How the UVs are laid: 'keep' (as they are), or a projection; left out, they are kept when usable (a Surface's v
     * scaled to keep its proportions on an image of another shape), else 'repeat' for a Surface and 'fit' for a Picture.
     * 'repeat', 'box', 'cylinder' and 'plane' keep the image's shape: a repeat is `size` wide and as high as the image's
     * shape makes it. 'facing' is the game's By Facing, whose repeat is `size` both ways.
     */
    readonly projection?: 'keep' | 'repeat' | 'facing' | 'box' | 'cylinder' | 'plane' | 'fit';
    /** Feet across one repeat, for a Surface: the list's repeatSize, else 2. Refused for a Picture. */
    readonly size?: number;
    /** 'auto' (its slot, a free one, else the automatic repack) or a slot number. */
    readonly slot?: 'auto' | number;
    readonly sources?: SurfaceSources;
}
