// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** A layer's face-set mask (a byte a texel) and gradient (RGBA), worked out over the whole picture, row by row. */
export interface LaidLayer {
    readonly mask?: Uint8Array;
    readonly fill?: Uint8Array;
}

/** A stack's tiles drawn one at a time (stackTileDrawer). */
export interface TileDrawer {
    readonly w: number;
    readonly h: number;
    /** How many tiles the picture has. */
    readonly count: number;
    /** Tile `i` (by place, row by row) as straight RGBA, TILE_PX texels to a row, its texels outside the picture clear; a new buffer each call. */
    draw(i: number): Uint8Array;
}
