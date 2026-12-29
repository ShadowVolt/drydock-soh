// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** The paints a fillet's strip can take (FilletOptions.paint). */
export declare const FILLET_PAINTS: readonly ['a', 'b', 'split'];

/**
 * A fillet's radius (feet) and, for the blend strip (Task 23), how many steps each cross-section takes and whose paint
 * it takes: 'a' (the default) the first shell's, 'b' the second's, 'split' the first's on the half of each section next
 * to it and the second's on the rest (an odd middle step goes with the first). Paint is taken station by station.
 */
export interface FilletOptions {
    radius: number | 'max';
    segments?: number;
    paint?: (typeof FILLET_PAINTS)[number];
    /** Target state mesh for State parts. */
    state?: number;
}
