// SPDX-License-Identifier: MIT
// Landing gear that folds, as the companion keeps it (rust/src/companion/folding.rs).
import type { Vec3 } from '../api';

/** A hinge or a slide of a piece. Places and directions are in the ship with the gear landed; times are 0 landed to 1 flying, each a start and a later end. */
export type GearMove = GearHow & {
    readonly go: readonly [number, number];
    /** There and back: when it goes back, not before `go` ends. */
    readonly back?: readonly [number, number];
    /** Of a cover that stays open when landed: when it would open if it didn't. Such a move only shuts, in `go`. Never played. */
    readonly opens?: readonly [number, number];
};
export type GearHow =
    /** A turn about the line through `at` along `axis`, counterclockwise seen from the end `axis` points to; over 0 to 360 degrees. */
    | { readonly kind: 'hinge'; readonly at: Vec3; readonly axis: Vec3; readonly angleDeg: number }
    | { readonly kind: 'slide'; readonly by: Vec3 };

export interface FoldingPiece {
    readonly key: number;
    readonly name?: string;
    /** How many stored faces of the landed mesh are its own: the next ones after those of the piece before. */
    readonly faces: number;
    /** The key of the piece it rides on. */
    readonly on?: number;
    /** 'flying': its flying pose stays as it is when the moves change, and the landed one follows. Left out: the other way round. */
    readonly modeled?: 'flying';
    /** Each carries the ones after it. */
    readonly moves: readonly GearMove[];
    /** Keys this version doesn't know are kept. */
    readonly [other: string]: unknown;
}

/** A part that stands for a piece (by its key) or a state (1 to 10, 10 being flying) of gear while that is taken out. */
export type GearOut = { readonly part: number; readonly piece: number } | { readonly part: number; readonly step: number };

/** How one landing gear folds. */
export interface Folding {
    readonly pieces: readonly FoldingPiece[];
    readonly nextKey: number;
    /** The steps it stores between landed and flying, of 1 to 9. */
    readonly between: readonly number[];
    /** The states the user modeled or left empty, 10 included. Drydock never changes them. */
    readonly yours: readonly number[];
    /** Left out when nothing is out. While something is, the view hides the gear and Finalize refuses. */
    readonly out?: readonly GearOut[];
    /** The gear on the other side of the plane square to `axis` at `at` feet, kept by mirrorGear. */
    readonly twin?: { readonly part: number; readonly axis: 'x' | 'y' | 'z'; readonly at: number };
    readonly [other: string]: unknown;
}
