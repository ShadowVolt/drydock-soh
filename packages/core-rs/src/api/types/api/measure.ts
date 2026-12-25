// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Box } from '../checks/report';
import type { Vec3 } from '../format/binary';

/** What a measurement found; each field only when it was asked for. */
export interface MeasureFacts {
    /** The part's box round its faces (as stored, its state's for a door or gear), null when it has none. */
    readonly part?: {
        readonly id: number;
        readonly type: string;
        readonly box: Box | null;
    };
    readonly distance?: {
        readonly from: Vec3;
        readonly to: Vec3;
        readonly ft: number;
        readonly dx: number;
        readonly dy: number;
        readonly dz: number;
    };
    /** At `corner`, between corner to from and corner to to, 0 to 180 degrees. */
    readonly angle?: {
        readonly corner: Vec3;
        readonly deg: number;
    };
    /** The void holding the point (null for none), and the height above its floor and of its ceiling (null with no void). */
    readonly at?: {
        readonly point: Vec3;
        readonly void: number | null;
        readonly aboveFloorFt: number | null;
        readonly ceilingFt: number | null;
    };
    /** The design's hull and model bounds: only when nothing else was asked. */
    readonly bounds?: {
        readonly hull: Box | null;
        readonly model: Box | null;
    };
}
