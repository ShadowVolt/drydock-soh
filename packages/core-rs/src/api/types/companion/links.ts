// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Mat4 } from '../model/mat4';

/** A member of a linked group: a part and its placement against the group's first shape. */
export interface LinkMember {
    readonly id: number;
    readonly matrix: Mat4;
}

/** Parts sharing one surface, in the order they joined. Two or more. */
export interface LinkGroup {
    readonly parts: readonly LinkMember[];
}
