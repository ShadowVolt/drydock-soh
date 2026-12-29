// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Falloff } from './falloff';
import type { SymmetrySpec } from './symmetry';

export interface MoveElementsOptions {
    /** Symmetry planes whose points stay on them: a point within SNAP_FT of one keeps its coordinate across it (Blender's mirror Clipping). */
    clip?: readonly SymmetrySpec[];
    /** 'keep' (the default): each corner keeps its UV, so the texture stretches with the move. 'correct': the moved corners take the UV the old surface had where they land, so the texture stays put and the points slide over it (Blender's Correct Face Attributes). */
    uv?: 'keep' | 'correct';
    /** Proportional editing: the points around those named take a share of the move. */
    falloff?: Falloff;
    /** Target state mesh for State parts. */
    state?: number;
}
