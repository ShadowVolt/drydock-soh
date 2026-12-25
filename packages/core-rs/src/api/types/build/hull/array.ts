// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../../format/binary';

/** Copies along a line, or round an axis (as radialArray takes it); the first copy is the original. */
export type ArraySpec = {
    line: {
        count: number;
        step: Vec3;
    };
} | {
    radial: {
        count: number;
        axis: 'x' | 'y' | 'z' | Vec3;
        through?: Vec3;
        sweepDeg?: number;
    };
};
