// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** A part's mirror plane, square to `axis` at `at` feet, and the half kept (the companion's live symmetry entry). */
export interface MirrorPlane {
    readonly axis: 'x' | 'y' | 'z';
    readonly at: number;
    readonly keep: 'positive' | 'negative';
}

/**
 * Values found by place: `near(p)` gives the value of the entry within `tolFt` of `p` on every axis, the nearest by
 * the largest of the three distances, ties to the first added; undefined when none is that close. With `first`, the
 * first added among those within `tolFt` wins, however near the others are (the weld's own rule: the lowest index).
 */
export declare class PointLookup<T> {
    constructor(entries: readonly {
        readonly at: readonly number[];
        readonly value: T;
    }[], tolFt: number, o?: {
        first?: boolean;
    });
    /** The value of the entry nearest `p` within the tolerance on every axis (see the class), or undefined. */
    near(p: readonly number[]): T | undefined;
}
