// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** One texture palette slot, as slotReport gives it. */
export interface SlotRow {
    slot: number;
    /** 'custom': it holds an image; 'library': a library texture; 'empty': no image and an id outside the library. */
    kind: 'library' | 'custom' | 'empty';
    /** The library texture id the slot stores (custom slots store one too, usually 0). */
    libId?: number;
    /** A custom image's [width, height]. */
    size?: [number, number];
    /** A custom image's PNG size in bytes. */
    bytes?: number;
    /** A custom image's decoded size in the game (QImage::sizeInBytes): 4 bytes a pixel for RGBA, 1 for indexed, 1 bit for 1-bit; past 2048 px, as Finalize scales it. */
    memoryBytes?: number;
    /** memoryBytes as a share (0-1) of the 120,000,000-byte memory limit. */
    memoryShare?: number;
    /** bytes as a share (0-1) of the 14,000,000-byte compressed-size limit (PNG data barely compresses further). */
    compressedShare?: number;
    /** Faces whose texture index is this slot, counting each door, gear, lift and turret state's faces. */
    faces: number;
    /** The image is over 2048 px: the game scales it down to fit 2048 px when it opens or finalizes the design. */
    overDesignerLimit: boolean;
    /** The image is over IMAGE_WRITE_LIMIT_PX, the size Drydock writes up to. */
    overWriteLimit: boolean;
    /**
     * A custom image that matches library texture `duplicateOfLibrary` (pixel for pixel, or by perceptual hash when
     * the sizes differ and it is at least 9 x 8). Informational: the library slot would cost no memory, but the custom image is kept.
     */
    duplicateOfLibrary?: number;
    /** About the slot: a library match, or that the library wasn't there to check against. */
    note?: string;
}
