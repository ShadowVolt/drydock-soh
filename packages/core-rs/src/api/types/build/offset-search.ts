// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';

/** The offset used: feet on each axis, and the hull volume it gains, in m³, measured on the moved design. */
export interface OffsetFound {
    readonly offsetFt: Vec3;
    readonly gain: number;
}

/** An offset the search counted: where, the grid corners there, and the narrowest of its three intervals. */
export interface OffsetCount {
    readonly offsetFt: Vec3;
    readonly count: number;
    readonly width: number;
}

export interface OffsetSearch {
    /** The offset to use, or null: none gains, the search didn't run (`why`), or every gaining one adds a problem. */
    readonly found: OffsetFound | null;
    /** How many grid counts the search made (gridCountAt), at most MAX_OFFSET_COUNTS. */
    readonly counts: number;
    /** The most grid corners any offset counted gave (the count with no move when none gives more). */
    readonly best: number;
    /** The best offsets by the fast count, at most OFFSETS_MEASURED, each with what the moved design measured. */
    readonly measured: readonly (OffsetCount & {
        readonly gain: number;
        readonly passed: boolean;
    })[];
    /** Why no offset is used, in a sentence; null when one is. */
    readonly why: string | null;
}
