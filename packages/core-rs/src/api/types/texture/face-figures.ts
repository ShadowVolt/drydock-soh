// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** One picked face's figures. */
export interface FaceFigures {
    part: number;
    state?: number;
    face: number;
    /** Texture pixels per foot (its slot's image or library texture, at its own size), or null on the Effects layer or with no area. */
    pxPerFt: number | null;
    /** Area-weighted mean of its triangles' stretch (larger scale over smaller, less 1). */
    stretch: number;
    /** Its worst triangle's stretch. */
    maxStretch: number;
    /**
     * The px per foot the face is measured against. A face on a picture (not repeating): what Auto aims at for its part,
     * one texel a screen pixel at boarding distance (hull) or standing distance (kit), before Auto's floor and caps. A
     * face on a repeating texture or a library texture: the texture at its repeat size (its px across over the list's
     * repeat size, else 2 ft: a repeat's height follows the image's shape), so a surface laid as meant reads near, not over.
     */
    target: number;
    /** Which target: 'auto' (a picture's) or 'repeat' (a repeating or library texture's own scale). */
    against: 'auto' | 'repeat';
}

/** A texture the picked faces show. */
export interface FaceTexture {
    id: string;
    name: string;
    /** A picture (not a repeating Surface). */
    picture: boolean;
    /** Its size in px as the faces show it: its slot's image, or its rect on a sheet. */
    size: readonly [number, number];
    /**
     * A picture whose UVs stay inside it (R29, pack-islands.ts heldInside): one on a shared sheet. A picture alone on its
     * slot may run past its edge, as the game repeats a whole slot image (the owner's R29 ruling).
     */
    held: boolean;
    /** Moving its UVs would change how it looks (hasAuthoredPixels): Keep look has something to keep. */
    authored: boolean;
    /** How many of the faces asked about show it, and their area in ft², a door's once. */
    faces: number;
    area: number;
}
