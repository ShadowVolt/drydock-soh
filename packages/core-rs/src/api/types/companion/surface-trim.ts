// SPDX-License-Identifier: MIT
// The strips and pieces marked on a finished picture (rust/src/companion/surface_trim.rs), as the file has them.
import type { PxRect } from './surface-sheets';

/** A strip: rows `top` to `bottom` (not in it) from the picture's top, its whole width, repeating along U. */
export interface TrimBand {
    /** 'band-1' and on. */
    readonly id: string;
    readonly name: string;
    readonly top: number;
    readonly bottom: number;
}
/** A piece, laid once. It may lie on a strip. */
export interface TrimBox {
    /** 'box-1' and on. */
    readonly id: string;
    readonly name: string;
    readonly rect: PxRect;
}
export interface TrimBands {
    /** The size of the picture that the px are counted in. */
    readonly size: readonly [number, number];
    /** Where known. */
    readonly pxPerFt?: number;
    /** Top to bottom; none overlaps another. */
    readonly bands: readonly TrimBand[];
    readonly boxes?: readonly TrimBox[];
}
