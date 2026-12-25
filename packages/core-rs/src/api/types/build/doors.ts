// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';

export interface DoorAt {
    /** A point on the shared wall: the door stands on the floor below it, centred on it along the wall. */
    center: Vec3;
    /**
     * The opening's width along the wall, in feet: at least CLEARANCES.doorMinWidthFt (38 in); by default the
     * play-tested interior door's 38 in, or a hatch's 40 in for a hull door (DOOR_PLAY_SIZES).
     */
    width?: number;
    /** The opening's height from the floor, in feet: at least CLEARANCES.doorMinHeightFt (2 m); by default 80 in. */
    height?: number;
}

export interface DoorBetweenOptions {
    /** A door to the hull: the second part is a Hull. */
    hull?: boolean;
    /**
     * The palette slot the whole door is drawn in, 0 to 14. Left out, each side is drawn as the wall it is in (its colour,
     * slot and the rest; the edges as room A's wall, a hull door's outside as the hull), so no slot is used that the walls
     * don't: a design's stock palette has a texture in every slot, and a set one would draw whatever that is.
     */
    texIndex?: number;
}
