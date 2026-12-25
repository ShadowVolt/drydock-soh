// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';
import type { Mat4 } from '../model/mat4';

/** An axis-aligned box, in feet. */
export interface Bounds {
    min: Vec3;
    max: Vec3;
}

/** One piece of a kit library: the parts sharing the group `name`, in file order, and the box round their faces. */
export interface KitPiece {
    name: string;
    partIds: number[];
    bounds: Bounds;
}

/** One copy of a piece: the piece's name, the matrix that moves it, and the group its copied parts go in. */
export interface KitPlacement {
    piece: string;
    matrix: Mat4;
    group: string;
}
