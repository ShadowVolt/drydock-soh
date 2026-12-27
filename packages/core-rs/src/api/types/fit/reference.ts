// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** The sides a reference is drawn from: front (from ahead), back, left (from port, nose left), right (nose right), top (nose up), bottom (from below, nose up, starboard on the left). */
export type FitView = 'front' | 'back' | 'left' | 'right' | 'top' | 'bottom';

/** How a reference view fitted, as plain data, with the overlay and a description of it in words. */
export interface ReferenceViewFit {
    view: FitView;
    /** The silhouette score: the pixels both outlines cover over the pixels either covers, 0 to 1. */
    iou: number;
    /** The share of the outlines' union only the reference covers (red in the overlay). */
    referenceOnly: number;
    /** The share only the design covers (blue). */
    designOnly: number;
    /** True when the drawing was mirrored because it faces the other way (side views only). */
    flipped: boolean;
    /** A side view's score with the other facing; null for the others. */
    otherFacingIou: number | null;
    /** The scaled reference's size [across, up] in feet. */
    referenceFt: [number, number];
    /** The design's outline's size in feet; null when it has nothing to draw from this side. */
    designFt: [number, number] | null;
    /** The drawing's pieces kept, largest first, in pixels of the image. */
    referencePieces: number[];
    /** How many pieces the design's outline is in. */
    designPieces: number;
    /** The stated size the drawing wasn't scaled by, against what the scaled drawing measures; null when not stated. */
    sizeCheck: {
        what: 'width' | 'height';
        scaledFt: number;
        givenFt: number;
        offPercent: number;
    } | null;
    warnings: string[];
    /**
     * Where the ship's outer edges are off, the worst first: along the ship's axis `along` from `from` to `to`, by at most `byFt` along `off`; above 0, the ship
     * reaches further that way than the reference. `upper`: the edge toward the greater end of `off`. The inside of an outline isn't compared.
     */
    off: {
        along: 'x' | 'y' | 'z';
        from: number;
        to: number;
        off: 'x' | 'y' | 'z';
        byFt: number;
        upper: boolean;
    }[];
    /** How the reference was laid for `off` and the overlay, in words, when that is not simply center on center, as the score has it; null when it is. */
    laid: string | null;
    /** The overlay as PNG bytes: grey where both are, red the reference only, blue the design only, white neither. */
    overlay: Uint8Array;
    /** The overlay and the score in words, for a reader who can't see the picture. */
    description: string;
}

export interface ReferenceFit {
    /** The feet a pixel the outlines were compared at. */
    ftPerPx: number;
    views: ReferenceViewFit[];
    /** The mean silhouette score over the views. */
    meanIou: number;
    /** The whole fit in words: one line a view and the mean. */
    description: string;
}
