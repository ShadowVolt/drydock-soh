// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { LeafFrame } from '../geometry/leaf-frame';
import type { DoorMotion } from './door-motion';
import type { DoorSide } from './doorway';

/** A helper a rebuild can add to a door that lacks it. */
export type DoorAddedPart = 'doorwayVoid' | 'hullVoid' | 'walkPath' | 'switches';

export interface MakeDoorOptions {
    /** Left out: the record's (a rebuild) or defaultMotion. */
    motion?: DoorMotion;
    /** Left out: the record's, or hatch with an Outside side, else interior. */
    preset?: 'hatch' | 'interior';
    /** Automatic 0, Standard 1, Decor 5, Decor Automatic 6; left out: the door's own, or Automatic. A hull door stores 4. */
    access?: 0 | 1 | 5 | 6;
    /** Front, back; null or left out: the record's, else doorSides. */
    sides?: readonly [DoorSide | null, DoorSide | null];
    /** Default true. */
    helpers?: boolean;
    /**
     * On a rebuild: false leaves states 0-14 as they are; true builds states 1-10 from the motion; left out, they are
     * built unless the record holds no motion (a door made elsewhere whose own states were kept) and none is given.
     * Make always builds the states. Refused with a motion and false together (DOOR_MOTION_WITH_KEPT_STATES).
     */
    states?: boolean;
}

/** A side as the panel shows it: a room void (and the Room part it belongs to), Outside, or unknown. */
export type FoundSideSummary = {
    void: number;
    room: number | null;
} | 'outside' | null;

export interface DoorDefaults {
    motion: DoorMotion;
    preset: 'hatch' | 'interior';
    access: number;
    sides: [FoundSideSummary, FoundSideSummary];
    frame: LeafFrame;
    notes: string[];
}
