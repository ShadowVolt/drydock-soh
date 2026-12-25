// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { FaceRef } from '../model/commands';

export interface UvReport {
    /** Faces measured (the selection less those skipped). */
    faces: number;
    skipped: {
        ref: FaceRef;
        why: string;
    }[];
    /** Texture pixels per foot across the faces (the size of the image or library texture each slot shows, or `imagePx` square), or null with no faces. */
    pxPerFt: {
        min: number;
        median: number;
        max: number;
    } | null;
    /** The densest triangles' pixels per foot over the sparsest's (the 95th percentile over the 5th, by area): 1 is even. */
    densityDrift: number;
    /** Area-weighted mean of each triangle's stretch in texture pixels: the larger scale over the smaller, less 1 (0 is none). */
    stretch: number;
    /** The worst triangle's stretch (Infinity for one flattened to a line). */
    maxStretch: number;
    /** Triangles whose texture reads mirrored from the face's outside, or is flattened to a line. */
    mirrored: number;
    /**
     * Where the texture breaks: edges of exactly two measured faces whose UVs differ by over 1e-3 repeat (one
     * whole-repeat offset, the same at both ends, aside: that doesn't show), seams and mismatches both. `edges` counts
     * all such two-face edges, `lengthPct` is the broken share of their length; the gentle ones are on bends under
     * GENTLE_DEG, where a break shows as a mistake. An unrolled pipe's seam counts here like any other break. `shared`
     * counts the edges of three or more faces, which sharedBreaks judges. This is not every break: see allBreaks.
     */
    breaks: {
        edges: number;
        count: number;
        lengthPct: number;
        gentle: number;
        gentleLengthPct: number;
        lengthFt: number;
        gentleLengthFt: number;
        shared: number;
    };
    /**
     * The same for edges of three or more measured faces: `pairs` counts the pairs of those faces on opposite sides of
     * the edge (which of them the texture is meant to run on between isn't known, so each is judged); the rest are those
     * where it breaks.
     */
    sharedBreaks: {
        pairs: number;
        count: number;
        brokenFt: number;
        gentle: number;
        gentleFt: number;
    };
    /**
     * The same for T-junctions: stretches two faces meet along without sharing an edge (a long panel beside two shorter
     * ones, a wall beside a door's lintel), which `breaks` can't see. `stretches` counts them, `thirds` those of them
     * where one of the two edges is shared by other faces too (a face set against the joint of two), `lengthFt` is their
     * length; the rest are those where the texture breaks. Edges that run within T_OFF_LINE_FT (a thousandth of a foot)
     * of each other meet; those further apart don't, and aren't counted. `flush` counts, apart from
     * the rest and from allBreaks, the broken stretches of a face laid flush on another (on the same side of the line,
     * facing the same way): a plate's edge, where nothing is meant to run on.
     */
    tBreaks: {
        stretches: number;
        thirds: number;
        lengthFt: number;
        count: number;
        brokenFt: number;
        gentle: number;
        gentleFt: number;
        flush: {
            count: number;
            brokenFt: number;
        };
    };
    /** All three together: judge a layout by these. The faces in `skipped` have no part in any of them: see notes. */
    allBreaks: {
        count: number;
        lengthFt: number;
        gentle: number;
        gentleFt: number;
    };
    /**
     * Seams: edges shared by two measured faces of different UV islands, whose UVs differ there. An island is faces
     * joined across edges whose UVs match (within 1e-5, or a whole number of repeats apart: a ring's wrap, which doesn't
     * show).
     */
    seams: number;
    /**
     * Edges inside one UV island whose two sides' UVs still differ: the texture jumps there although the faces around
     * it join up. A good layout has none but a seam for each pipe or cone unrolled (and those are breaks too).
     */
    mismatchedEdges: number;
    /** Faces with a triangle stretched more than NOTED_STRETCH (3), worst first: how much, and that triangle's longest side in feet. */
    stretched: {
        ref: FaceRef;
        stretch: number;
        ft: number;
    }[];
    /** What the numbers leave out. */
    notes: string[];
    /** Faces with a UV that isn't a number or is further than UV_RANGE_LIMIT from 0. */
    outOfRange: number;
    /** Some face uses slot 1 and slot 1 holds a custom image: it replaces the hull material there. */
    slot1HullMaterialReplaced: boolean;
}
