// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

export type Vec3 = [number, number, number];

/** QColor as stored in a stream: spec byte plus five u16 components. */
export interface QColor {
    spec: number;
    a: number;
    r: number;
    g: number;
    b: number;
    pad: number;
}
