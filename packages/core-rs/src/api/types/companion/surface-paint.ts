// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';
import type { ScreenRecipe, TextRecipe, TrimRecipe } from './surface-sheets';
import type { FaceOwn } from './surface-uv';

/** Straight RGBA tiles, row by row; null is clear; an edge tile is whole, its outside clear. Tiles are never changed in place. */
export interface Raster {
    readonly w: number;
    readonly h: number;
    readonly tiles: readonly (Uint8Array | null)[];
}

/** How a layer mixes with what lies under it (the W3C blend modes of those names). */
export type Blend = 'normal' | 'multiply' | 'screen' | 'overlay';

/** 'strips', 'text' and 'screen' are drawn from the recipe that the layer has under that name. */
export type LayerKind = 'paint' | 'fill' | 'image' | 'strips' | 'text' | 'screen';

/** A design color by its name (SurfaceEntry.colors), or the layer's own color, each channel 0 to 255. */
export type LayerColor = {
    readonly name: string;
} | {
    readonly rgba: readonly [number, number, number, number];
};

/** A gradient between two points in feet: along the line between them, or outward from the first, which the second sets the radius of. */
export interface Gradient {
    readonly kind: 'linear' | 'radial';
    readonly from: Vec3;
    readonly to: Vec3;
    readonly colors: readonly [LayerColor, LayerColor];
}

/** How a rule of a mask goes with the rules before it: where both are, where either is, or where they are and it isn't (as the first: everywhere it isn't). */
export type MaskHow = 'both' | 'either' | 'not';

/**
 * One rule of a mask by the ship's shape. Each `fade` lies inside: the rule ends where its other numbers say, and is whole
 * `fade` short of there. Lengths are feet, angles degrees.
 */
export type MaskRule = {
    /** Near an edge the surface turns outward at, or a corner it turns into, by more than `sharper` degrees. */
    readonly kind: 'outer-edge' | 'inner-corner';
    readonly how?: MaskHow;
    readonly within: number;
    /** `within` when left out: soft all the way. */
    readonly fade?: number;
    /** 30 when left out. */
    readonly sharper?: number;
} | {
    /** Between two heights, one of which may be left out. */
    readonly kind: 'height';
    readonly how?: MaskHow;
    readonly from?: number;
    readonly to?: number;
    /** The ship's zero (when left out), or the floor of the room a face is in. */
    readonly over?: 'ship' | 'floor';
    /** 0.5 when left out. */
    readonly fade?: number;
} | {
    readonly kind: 'facing';
    readonly how?: MaskHow;
    readonly toward: 'up' | 'down' | readonly [number, number, number];
    /** 60 when left out. */
    readonly within?: number;
    /** 20 when left out. */
    readonly fade?: number;
} | {
    /** On the mask's own `faces`. One such rule at most. */
    readonly kind: 'faces';
    readonly how?: MaskHow;
};

/** Noise that eats into a mask from its borders. */
export interface MaskNoise {
    /** Feet a blotch. */
    readonly size: number;
    /** 0 to 1 of each rule's reach; 0.5 when left out. */
    readonly amount?: number;
    /** 1 when left out. */
    readonly seed?: number;
}

/** A mask worked out from the ship's shape each time the sheet is drawn. It says where a layer shows, and holds no light or shadow. */
export interface ShapeMask {
    readonly rules: readonly MaskRule[];
    readonly noise?: MaskNoise;
    /** The faces of the rule by faces; there exactly when that rule is. */
    readonly faces?: readonly FaceOwn[];
}

/** Where a layer shows: a painted mask (its raster's alpha), the texels of a set of faces, or what the ship's shape says. */
export type LayerMask = {
    readonly file: string;
    readonly sha256?: string;
} | {
    readonly faces: readonly FaceOwn[];
    readonly rules?: undefined;
} | ShapeMask;

export interface PaintLayer {
    readonly id: string;
    readonly name: string;
    readonly kind: LayerKind;
    readonly visible: boolean;
    /** 0 to 1. */
    readonly opacity: number;
    readonly blend: Blend;
    readonly mask?: LayerMask;
    /** Paint and image: the layer's PNG in the textures folder, and that file's hash when it was last read or written. */
    readonly file?: string;
    readonly sha256?: string;
    readonly fill?: LayerColor | Gradient;
    readonly strips?: TrimRecipe;
    readonly text?: TextRecipe;
    readonly screen?: ScreenRecipe;
    /** Keys this version doesn't know, kept as read and written back. Never applied. */
    readonly extra?: Readonly<Record<string, unknown>>;
}

export interface PaintStack {
    readonly size: readonly [number, number];
    /** Bottom first. Of an `unknown` stack, the ones this version could read. */
    readonly layers: readonly PaintLayer[];
    /** What the layers were when the texture's sheet was last drawn from them (texture/paint/stamp.ts commitMark). */
    readonly committed?: string;
    /** The compressed bytes the sheet was given when the stack began. */
    readonly plannedBytes?: number;
    /** Set when something in it can't be used here: nothing edits or commits it, and `asRead` is what is written back. */
    readonly unknown?: true;
    /** The whole value of an `unknown` stack, as the file had it. */
    readonly asRead?: unknown;
    /** Keys this version doesn't know, kept as read and written back. Never applied. */
    readonly extra?: Readonly<Record<string, unknown>>;
}
