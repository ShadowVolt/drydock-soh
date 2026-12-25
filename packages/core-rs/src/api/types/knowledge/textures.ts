// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** One library texture: its id, its TEX_LIBRARY name, the name the designer shows, its image file and what it suits. */
export interface LibraryTexture {
    id: number;
    /** The TEX_LIBRARY name, without TEXLIB_ (what autoUV's material: 'library:<name>' takes). */
    name: string;
    /** The name the game's palette list shows (AuTextureLibItem, OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:48-437). */
    label: string;
    /**
     * The image file. It ships in packages/core-rs/assets/textures, copied unchanged from the official repo's data folders at
     * OpenShoresMain@ae5f268 (the folder of each is in that README).
     */
    file: string;
    /** The image's own [width, height] in pixels, as the bundled file has it. */
    size: readonly [number, number];
    /** Ids 122 to 128, which the v.7b2 archive (from about 2022) lacks. */
    clientOnly?: true;
    /** What it typically suits, read off its picture; informational, not a recommendation. */
    role: string;
    /** Whether it is made to repeat (false: a picture, a sign sheet or an atlas). */
    tiles: boolean;
    /** Whether it still looks right turned a quarter turn, so staggering may turn it (autoUV's rotatable default). */
    rotatable: boolean;
}

/** A texturing technique: where the samples use it, and how to make it. */
export interface TextureTechnique {
    name: string;
    /** Samples (resources/*.SoH) and their part ids where known. */
    seenIn: string[];
    how: string;
}

/** A named face look. */
export type LookName = 'light strip' | 'animated sign' | 'flat colour' | 'glass' | 'lamp';

/** What a look sets: face attributes, and how it lays the effect UVs and the surface UVs. */
export interface Look {
    opacity?: number;
    selfIllumination?: number;
    surfaceEffect?: number;
    /** 'frame': each face spans the whole effect frame; 'flat': all (0, 0), one texel. */
    effectUV?: 'frame' | 'flat';
    /** 'zero': every surface UV (0, 0), so the face shows one texel: a flat colour for paint. */
    surfaceUV?: 'zero';
    /** The paint's alpha, 0 to 1 (1 is the game's 255): the face's own paint color kept, white where it has none. */
    paintAlpha?: number;
}
