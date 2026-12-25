// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';

/** What the view and the panel need to know about one door (doorInfo). */
export interface DoorInfo {
    /** The stored states 0-14, in order, and whether each has no faces. */
    states: {
        state: number;
        empty: boolean;
    }[];
    current: number;
    access: number;
    /** Hull (4) or Hull Lift (3) access. */
    hull: boolean;
    /** As stored; null when unset (not stored, or stored at the origin, which the game reads as unset). */
    switches: [Vec3 | null, Vec3 | null];
    /** Where the game puts them: both unset, the Closed mesh's center; one unset, that one at the origin. */
    switchesDrawn: [Vec3, Vec3];
    /** The collision silhouette's box (the stored one, or one built from Closed with the 2 ft margin); null when none. */
    blocking: {
        min: Vec3;
        max: Vec3;
    } | null;
    /** The room and hull voids tied to its Open state, by id. */
    openVoids: number[];
    /** The walk paths tied to it, in any state, by id. */
    paths: number[];
    /** The walk paths tied to its Open state, by id: the doorway's own. */
    openPaths: number[];
}
