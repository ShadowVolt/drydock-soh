// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../../format/binary';

/**
 * Where a section sits: its profile's point (a, b) is origin + a u + b v. u and v are unit and square to each other;
 * the loft runs along u × v, so a profile counter-clockwise in (u, v) faces out.
 */
export interface Frame {
    origin: Vec3;
    u: Vec3;
    v: Vec3;
}
