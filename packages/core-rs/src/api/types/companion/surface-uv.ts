// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';

/** Which UVs: the faces' own (Base) or their effect UVs (Effects). */
export type UvLayer = 'base' | 'effect';

/** An edge by its two end positions; `on` false clears a break there at the next unwrap. */
export interface PendingSeam {
    readonly part: number;
    readonly state?: number;
    readonly a: Vec3;
    readonly b: Vec3;
    readonly on: boolean;
}

/** Every corner at `at` (within PIN_FT) showing `uv` (within PIN_UV) on `layer`: what an unwrap never moves. */
export interface UvPin {
    readonly part: number;
    readonly state?: number;
    readonly at: Vec3;
    readonly uv: readonly [number, number];
    readonly layer: UvLayer;
}

/** A face by its corners' positions (each place once), with a Detail weight other than Normal: its px per foot scaled (paint-unwrap.ts DETAIL_WEIGHT). */
export interface FaceDetail {
    readonly part: number;
    readonly state?: number;
    readonly at: readonly Vec3[];
    readonly weight: 'high' | 'low';
}

/** A face by its corners' positions that keeps texels of its own: unwrap for painting never shares them with its mirror image. */
export interface FaceOwn {
    readonly part: number;
    readonly state?: number;
    readonly at: readonly Vec3[];
}
