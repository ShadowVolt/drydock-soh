// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** How the game loads library id `id` (AuTextureLibItem::LibraryTexture, OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:672-692). */
export interface LibraryTextureRule {
    /** The id whose image shows: an id past the end (or not an integer) reads item 0, ConstructionZone (LibraryTextureItem, OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:815-824). */
    readonly shownId: number;
    /** 'clamp' for ids 122 to 128 (clampEdges 3: GL_REPEAT across, GL_CLAMP_TO_EDGE up and down, OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:1196-1200); u always repeats. */
    readonly wrapV: 'repeat' | 'clamp';
    /** Every library texture is mipmapped, GL_LINEAR. */
    readonly mipmaps: true;
    /** 51 for 122 (OldSpacecraftTexture, OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:655-667): a texel with alpha at or below it gets alpha 0, its RGB kept; else null. */
    readonly clearAtOrBelow: number | null;
}
