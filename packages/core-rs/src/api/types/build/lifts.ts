// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';

/**
 * A lift stop as these edits take it: its name, and either the offset of the car and room void there (a translation)
 * or its whole matrix, 16 numbers in the order liftBody gives them (column-major, the translation in elements 12 to 14).
 * A matrix keeps a turn, so a lift's stops read from liftBody can be passed back unchanged.
 */
export type LiftStopSpec = {
    name: string;
    offset: Vec3;
    matrix?: never;
} | {
    name: string;
    matrix: readonly number[];
    offset?: never;
};
