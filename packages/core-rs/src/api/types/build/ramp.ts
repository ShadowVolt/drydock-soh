// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';
import type { Vec2 } from './shapes';

/** The axis and way a ramp runs out of the ship. */
export type RampOut = '+x' | '-x' | '+y' | '-y';

/**
 * A boarding ramp, in its own terms. "Along" values are world coordinates on the axis the ramp runs along (y for
 * `'-y'`); every profile is [along, z].
 */
export interface BoardingRampSpec {
    /** The axis the ramp runs along and which way is out of the ship: '-y' for a stern ramp. */
    out: RampOut;
    /**
     * The walking surface (the treads' line or the slope) from the sill outward: the first point is where the ramp's
     * floor starts inside the doorway, and the last segment's slope carries on until it meets the ground and runs past
     * it by RAMP.belowGroundFt. At least two points, each further out than the one before.
     */
    surface: readonly Vec2[];
    /** Where the ramp's room void starts inside the doorway (it should overlap the doorway's own void). */
    roomInner: number;
    /** The room void's top: [along, z] points from roomInner outward (the headroom down the ramp, a design choice); extended along its end segments. */
    roomTop: readonly Vec2[];
    /** Where the shut-state hull void starts, outside the shut door: it must stop short of the door so the door still blocks (refused otherwise). */
    shutInner: number;
    /** That void's top: [along, z] points from shutInner outward (the space behind the shut hatch the ramp swings into); extended along its end segments. */
    shutTop: readonly Vec2[];
    /**
     * No longer used: the crew path now ends RAMP.crewEndPastJoinFt past the join plane, whatever this says. Kept so
     * existing specs still load; it must still be a finite number, 0 or more.
     */
    pathPastFootFt: number;
    /** The door's switches: [x, y, ignored z]. The inside one is put at hand height over the door's sill, the outside one at hand height over the ground. Left out, each stays where the door has it. */
    switches?: {
        inside?: Vec3;
        outside?: Vec3;
    };
    /** The ground's z; by default where the landed ship stands (geometry/ground.ts landedGround). */
    ground?: number;
    /** The ramp's extent across (the other level axis); by default the door's. */
    across?: readonly [number, number];
    /** The group the barrier and room void go in; by default the doorway void's. */
    group?: string;
    /** The scale the design is given afterwards (scaleShip); 1 by default. */
    laterScale?: number;
}
