// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Image } from './image';

/**
 * A compressor as the game's v2 size check calls zstd for its estimate: the compressed frame of `bytes` at `level`
 * (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.cpp:291-309). previewImage takes one through `compress`.
 */
export type ImageCompressor = (bytes: Uint8Array, level: number) => Uint8Array;

/** What an image becomes at a depth, whether that shows, and what it costs. */
export interface ImagePreview {
    /** The image as it would be stored (downscaled, then reduced to the depth). */
    image: Image;
    /** Its PNG at the depth: what a slot would store. */
    png: Uint8Array;
    size: {
        from: [number, number];
        to: [number, number];
    };
    colours: {
        before: number;
        after: number;
    };
    /** Over shown pixels only (alpha above 0.01): the mean channel error and the largest, 0-255. */
    error: {
        mean: number;
        worst: number;
    };
    /** The visible-error rule's verdict on the change (visibleError). */
    visible: boolean;
    /** The image has smooth gradients, where banding shows first. */
    smoothGradients: boolean;
    /** What the stored PNG costs in the game's memory limit (paletteImageBytes). */
    decodedBytes: number;
    pngBytes: number;
    /** The stored PNG compressed as the game's estimate does (zstd level 3). */
    compressedBytes: number;
    /** Its colors lie between two (antialiased edges count), so 1-bit keeps it. */
    twoTone: boolean;
    kind: 'surface' | 'picture';
    defaultDepth: 1 | 8;
    /** Set when indexed color would visibly change it: full color keeps every color. */
    suggestFull: {
        colours: number;
        worst: number;
        note: string;
    } | null;
    notes: string[];
}
