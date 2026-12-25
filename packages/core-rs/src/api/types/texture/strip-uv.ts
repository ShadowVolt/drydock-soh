// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** A strip of a texture: its rows as V in the texture's own 0 to 1, and the feet one repeat covers along U. */
export interface StripSpec {
    texture: string;
    v: readonly [number, number];
    repeatFt: number;
}
