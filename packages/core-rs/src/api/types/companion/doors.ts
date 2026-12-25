// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { DoorMotion } from '../build/door-motion';
import type { DoorSide } from '../build/doorway';

/** The helper parts a door's maker added, by part id. */
export interface DoorMade {
    /** The doorway room voids. */
    voids: number[];
    /** The walk paths. */
    paths: number[];
    /** The doorway lining parts; empty when none. The prop library reads it. */
    lining: number[];
}

export interface DoorRecord {
    /**
     * The motion its states 1-10 were built from; null for a door made elsewhere whose own states were kept (a Size or
     * Access change on it): a rebuild keeps them until a motion is given.
     */
    motion: DoorMotion | null;
    preset: 'hatch' | 'interior';
    /** The two sides as given to the maker (a part id or 'outside'), or null when it found them itself. */
    sides: [DoorSide, DoorSide] | null;
    made: DoorMade;
    /**
     * The leaf frame's normal toward the door's front when it was made (build/door-motion.ts leafFrame `n`), so a rebuild
     * faces the leaf the same way whatever was built round it since. Left out by records an older version wrote.
     */
    normal?: [number, number, number];
    /**
     * The leaf frame's along-direction `t` when it was made, moved with the door since: a level leaf's comes from its
     * longer side, not its normal, so a rebuild reads it from here. Left out by records an older version wrote.
     */
    along?: [number, number, number];
}
