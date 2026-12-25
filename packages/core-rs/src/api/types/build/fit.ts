// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';

export interface RoomFit {
    readonly roomId: number;
    /** The room's group name, or "Room <id>" when it has none. */
    readonly name: string;
    /** The room's vertices outside the hull, each once, in face order (the set must stay inside). */
    readonly outsideHull: readonly Vec3[];
    /**
     * The room's headroom: the tallest of its own room voids (each measured at its tallest floor-to-top column, the
     * height the low-headroom check measures), so a low nook beside the room's main void (a bunk alcove, a crawlway)
     * doesn't count; the low-headroom check covers low spots along walk paths. Doorway voids, tied to their doors, are not
     * the room's. A room with no room void of its own is measured by its own floor and ceiling, less the floor and
     * ceiling insets a generated void would stand in by. NaN when neither can be measured (a plate, a room with no
     * ceiling).
     */
    readonly headroomFt: number;
    /** How far headroomFt is under CLEARANCES.headroomFt; 0 when it isn't (or can't be measured). */
    readonly headroomShortFt: number;
    /** Clearances under the builders' minimums, e.g. "door 14 narrower than 3.17 ft (2.53 ft)". */
    readonly tight: readonly string[];
    /**
     * Only for a room walled by Mesh parts, with no Room part (geometry/walls.ts meshWalls): its wall parts, in part
     * order (roomId is its first Mesh wall), and its room voids. Its outsideHull are its voids' corners outside the skin
     * (its Mesh walls are skin, as every Mesh part is); its doors are those within 1 ft of its voids' box.
     */
    readonly walls?: readonly number[];
    readonly voids?: readonly number[];
}

export interface FitReport {
    readonly rooms: readonly RoomFit[];
    /** Every room vertex inside the hull, and no headroom shortfall or tight clearance. */
    readonly fits: boolean;
    /**
     * The smallest uniform scale (at least 1, rounded up to 4 decimals) that clears every headroom shortfall and tight
     * clearance; null when the design fits. Scaling grows the hull and the interior together, so it never fixes a room
     * outside the hull: a design whose only problem is that gets 1.
     */
    readonly scaleToFit: number | null;
}
