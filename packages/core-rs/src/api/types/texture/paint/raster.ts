// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/**
 * What changed in one layer file's pixels: its size, and the tiles that differ, by place. A file that is new, or of
 * another size, lists every tile that isn't clear; one that is gone has a size of 0 x 0.
 */
export interface PixelDelta {
    file: string;
    w: number;
    h: number;
    tiles: readonly (readonly [number, Uint8Array | null])[];
}
