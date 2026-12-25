// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';

/** A projection placed by hand: its kind, where its gizmo sits (center), which way it faces or runs (axis), its up, its size. */
export interface HandProjection {
    kind: 'plane' | 'cylinder' | 'sphere' | 'box';
    center: Vec3;
    /** Plane and box: the way the plane faces (toward the viewer); cylinder: along its length; sphere: pole to pole. */
    axis: Vec3;
    /** Plane and box: v's way up the plane; cylinder: where its seam lies; sphere: where u starts (its seam opposite). The design's up (z) by default, or forward (y) for an axis near it. */
    up?: Vec3;
    /**
     * Plane and box: feet across one repeat, its height following the shape of the image each face shows, or [across, up]
     * as given; cylinder: feet one repeat covers along it (one repeat
     * round), or [repeats round, feet along]; sphere: repeats round the turn and pole to pole (a whole number).
     */
    size: number | readonly [number, number];
}
