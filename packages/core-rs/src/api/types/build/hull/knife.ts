// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../../format/binary';

/** One line over the surface, all of it drawn from one view: `eye`, the point it is seen from, or `along`, the way a flat view looks. A closed line ends with its first point. */
export type KnifeLine =
  | { points: readonly Vec3[]; eye: Vec3; along?: undefined; project?: boolean }
  | { points: readonly Vec3[]; along: Vec3; eye?: undefined; project?: boolean };

export interface KnifeCut {
    lines: readonly KnifeLine[];
    /** Target state mesh for State parts. */
    state?: number;
}
