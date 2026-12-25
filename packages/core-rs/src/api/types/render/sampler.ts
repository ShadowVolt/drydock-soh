// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** A library texture's pixels as the game loads it, at the mip level that fits (libraryTextureImage). */
export interface LibraryTextureImage {
    readonly id: number;
    readonly shownId: number;
    readonly w: number;
    readonly h: number;
    /** RGBA, top row first, the rule's cut applied. */
    readonly px: Uint8Array;
    /** 0, or the mip level used to fit maxSize. */
    readonly level: number;
    readonly wrapV: 'repeat' | 'clamp';
}

/** What a palette slot shows, by the palette's bytes alone (slotSources). */
export type SlotSource = 
/**
 * The slot's custom image. `fallback` is what the slot shows if it doesn't decode: its library texture, slot 1 the hull
 * material's plate (OpenShoresMain@ae5f268 src/lib/data/designs/auscdesign.cpp:1765-1777).
 */
{
    readonly kind: 'image';
    readonly slot: number;
    readonly fallback: {
        readonly kind: 'library';
        readonly id: number;
        readonly plate: boolean;
    };
}
/** Library texture `id`, the id shown (libraryTextureRule); `plate`: slot 1's hull-material plate. */
 | {
    readonly kind: 'library';
    readonly id: number;
    readonly plate: boolean;
}
/** The design has no palette entry for the slot. */
 | {
    readonly kind: 'none';
};
