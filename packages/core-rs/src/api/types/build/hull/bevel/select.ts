// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../../../format/binary';
import type { EdgeRef } from '../select';

/**
 * The edges a bevel takes: named ({ edges }, each an EdgeRef), or every edge whose two faces bend more than
 * `sharperThanDeg` degrees ({ sharperThanDeg }), only those with both ends inside the box `within` (low corner, then
 * high) where it is given. A box takes every such edge with both ends inside it, short uprights included.
 */
export type EdgeSelector = {
    edges: readonly EdgeRef[];
} | {
    sharperThanDeg: number;
    within?: readonly [Vec3, Vec3];
};
