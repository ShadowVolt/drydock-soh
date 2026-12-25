// SPDX-License-Identifier: MIT
// What the surface entry keeps of sheets (rust/src/companion/surface_sheets.rs), as the file has it.
import type { Vec3 } from '../format/binary';
import type { LayerColor } from './surface-paint';

export type Rgb8 = readonly [number, number, number];
/** A font Drydock carries, or a font file of the textures folder with the SHA-256 of its bytes. */
export type FontName = 'lcars' | 'sans' | { readonly file: string; readonly sha256: string };
/** A box on a sheet, px: x, y from the top left, width, height. */
export type PxRect = readonly [number, number, number, number];

/** One line of text: the largest capitals that fit its box, never stretched. */
export interface TextRecipe {
    readonly text: string;
    readonly font: FontName;
    readonly color: LayerColor;
    readonly rect: PxRect;
    readonly align: 'left' | 'center' | 'right';
    /** No soft edges, for a 1-bit sheet. */
    readonly hard: boolean;
}

/** The ship's outline: polygons filled even-odd, their points 0 to 1 of a square round it, its longest side 1, y down. */
export interface ShipOutline {
    readonly view: 'top' | 'side' | 'front';
    readonly outline: readonly (readonly (readonly [number, number])[])[];
}

export type ScreenLayoutKind = 'frame' | 'header' | 'sidebarMenu' | 'split' | 'schematic' | 'readoutGrid' | 'keypad' | 'alert' | 'doorPanel' | 'consoleStrip' | 'wallDisplay';

export interface ScreenRecipe {
    readonly rect: PxRect;
    readonly layout: ScreenLayoutKind;
    /** `own`: a style of SurfaceEntry.screenStyles, by name. */
    readonly style: 'lcars' | 'plain' | { readonly own: string };
    readonly palette?: string;
    readonly title?: string;
    readonly labels?: readonly string[];
    readonly values?: readonly string[];
    readonly seed: number;
    /** The panel's shorter side, and how far it is read from. */
    readonly panelFt: number;
    readonly distanceFt: number;
    /** The ship of a schematic; without it a plain stand-in is drawn. */
    readonly silhouette?: ShipOutline;
}

export interface OwnScreenStyle {
    readonly colors: { readonly background: Rgb8; readonly accents: readonly Rgb8[]; readonly text: Rgb8; readonly ink: Rgb8; readonly dim: Rgb8 };
    readonly corners: 'square' | 'round' | 'cut';
    readonly font: FontName;
    /** 0.5 to 2 times the built-in style's bars. */
    readonly bar: number;
}

/** `at`: 0 the strip's bottom, 1 its top. `tone`: -1 black to 1 white, mixed with what is under it. */
export interface TrimLine {
    readonly at: number;
    readonly widthFt: number;
    readonly kind: 'line' | 'highlight';
    readonly tone: number;
}
export interface TrimPattern {
    readonly kind: 'holes' | 'ribs' | 'rivets';
    readonly spacingFt: number;
    readonly sizeFt: number;
    readonly at: number;
    readonly tone: number;
}
/** A picture that repeats along a strip and up it, in its own proportions. `file` is a layer file. */
export interface StripPicture {
    readonly file: string;
    readonly sha256?: string;
    readonly widthFt: number;
}
export interface TrimStrip {
    /** By which a face's strip is known when the sheet changes. */
    readonly id: string;
    readonly name: string;
    /** A strip that repeats along U, or a row of displays and pictures laid once. */
    readonly kind: 'band' | 'pictures';
    readonly heightFt: number;
    readonly color: LayerColor;
    readonly picture?: StripPicture;
    readonly lines: readonly TrimLine[];
    readonly pattern?: TrimPattern;
}
/** A trim sheet's strips, top to bottom. */
export interface TrimRecipe {
    readonly strips: readonly TrimStrip[];
    readonly density: 'auto' | number;
    readonly widthFt: 'auto' | number;
    /** As it was laid last. */
    readonly pxPerFt: number;
}

/** Lettering or a picture on the hull, by its Decal part. */
export interface MarkEntry {
    readonly texture: string;
    /** The height of its capitals, or of a picture. */
    readonly capFt: number;
    readonly overBends?: true;
    /** The mark on the other side; each of the two names the other. */
    readonly twin?: number;
}

/** A network of panel lines, by its Decal part. */
export interface LineNetwork {
    readonly points: readonly Vec3[];
    /** Each a run of points, by place. */
    readonly lines: readonly (readonly number[])[];
    readonly inkFt: number;
    readonly opacity: number;
    readonly color: Rgb8;
    readonly bar: string;
    /** The lines are built on the other side of this plane too; the points are one side's. */
    readonly mirror?: { readonly axis: 'x' | 'y' | 'z'; readonly at: number };
    /** The part's stored faces when its strips were built. Another number: somebody cut it by hand. */
    readonly faces: number;
}

/** The library sheet a texture came as, and its layers' stamp then. */
export interface SheetFrom {
    readonly library: string;
    readonly texture: string;
    readonly stamp: string;
}
