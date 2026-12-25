// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Design } from '../format/design';
import type { Part } from '../format/parts';

/** What changed between two designs. Empty when they are the same object. Plain data: it survives structured clone. */
export interface DesignPatch {
    /** The design's fields other than `parts` whose value is another one than before, whole. */
    readonly head?: Partial<Omit<Design, 'parts'>>;
    /** The part list after the change, in order: a number is the index in the old list of a part kept as it was; a Part is a new or changed one. Left out when the list is the same array or holds the same objects in the same order. */
    readonly parts?: readonly (number | Part)[];
}
