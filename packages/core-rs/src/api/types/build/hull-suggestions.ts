// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Part } from '../format/parts';

/**
 * A box to add: its id, kind, measured gain in m³, the hull part it sits in, where it sits, and the part. The id names
 * the place: `core@-3,2,1..4,6,3` is the core box over the grid corners from (-3, 2, 1) to (4, 6, 3) m, and
 * `stacked-14@0,-2,1..5,2,3` the box stacked inside Hull part 14 over those corners. After an edit an id means the same
 * box or none, never another one.
 */
export interface HullSuggestion {
    readonly id: string;
    readonly kind: 'core' | 'stacked';
    readonly gain: number;
    /** The Hull part it sits in: whose paint and texture slot it takes. */
    readonly near: number;
    /** The grid corners the box spans, low and high, in whole metres of the design it was made for. */
    readonly from: readonly [number, number, number];
    readonly to: readonly [number, number, number];
    /**
     * Which of HullVolume's estimates sets the hull volume with the box added (hullVolumeParts): the summed outlines of
     * the hulls, the grid corners, or the box round the hulls. A stacked box gains through it by counting the same space
     * twice.
     */
    readonly by: 'outlines' | 'grid' | 'box';
    /** The Hull part to add, under the lowest free id of the design it was made for. */
    readonly part: Part;
    /** The grid corners the box should add, from the cells: what its gain is when the grid sets the volume. */
    readonly points: number;
}
