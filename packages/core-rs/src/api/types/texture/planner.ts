// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { PaletteSlot } from '../format/design';
import type { FaceRef } from '../model/commands';
import type { Image } from './image';
import type { UvSelection, Vec2 } from './uv';

/** One texture to place: its image, whether it tiles, and the faces that use it. */
export interface TextureRequest {
    name: string;
    image: Image | Uint8Array;
    tiles: boolean;
    /** The faces using it, as UV selections or single faces; their UVs are retargeted onto its place in a sheet. */
    faces: readonly (UvSelection | FaceRef)[];
    /**
     * The part of the image [u0, v0, u1, v1] (v up from the bottom row) the faces use now; the whole image by default.
     * Used for sheet pieces only: a tiling texture takes its whole image into a slot of its own, so it's ignored there.
     */
    uvRegion?: readonly [number, number, number, number];
    /** 'auto' (the default) keeps every colour: 1-bit for two, indexed for 256, else RGBA. 1 or 8 quantise when asked. */
    depth?: 'auto' | 1 | 8 | 32;
    /**
     * A name shared by images that may be quantised together so they fit one indexed sheet (several screens, signs or
     * decals of a kind, whose antialiased edges give each its own couple of hundred colours). Off unless given. The
     * group's pieces (only the part of each image the faces use) are packed first, by size: those that fit a sheet together
     * are put on one, reduced together to at most 256 colours only if they hold more than that between them, and one that
     * fits no sheet with another is left as if it weren't in the group. A note gives the images, the colours before and
     * after, the error and the memory, and colourErrorLimit can refuse it. Sharing frees slots; it can take more memory
     * than sheets of fewer pieces, or less. Not for a tiling texture (it has a slot of its own), a library one, or depth 1
     * or 32.
     */
    shareColours?: string;
    /** Use this library texture (0-128) instead of the image: a slot that stores no image. Opt-in only. */
    library?: number;
}

/** An edit as data, for the API to turn into an Edit. */
export type PlannedEdit = {
    op: 'setPaletteSlot';
    args: [number, PaletteSlot];
} | {
    op: 'setFaceAttributes';
    args: [number, number[], {
        texIndex: number;
    }, {
        state: number;
    }?];
} | {
    op: 'setUVs';
    args: [FaceRef, Vec2[]];
};

export interface PlannedSlot {
    slot: number;
    kind: 'tiling' | 'sheet' | 'library' | 'kept';
    /** Request names (a sheet's in packing order), or what a kept slot holds. */
    contents: string[];
    /** The stored image's colour depth; null for a library texture (the slot stores no image). */
    depth: 1 | 8 | 32 | null;
    /** The image's size, or a library texture's own. */
    size: [number, number];
    /** The stored image's decoded bytes: 0 for a library texture, which the game loads from its own library. */
    memoryBytes: number;
    /** The library texture id, for a slot that holds one. */
    libId?: number;
}
