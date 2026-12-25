// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Coverage, FontChoice, OutlineFont } from '../font';
import type { Image, RGBA } from '../image';

/** A font for a screen: 'lcars' or 'sans' (bundled), or a TrueType or CFF font's bytes. */
export type FontRef = Exclude<FontChoice, 'pixel'>;

/** A box in pixels: its top-left corner and size. */
export interface Box {
    x: number;
    y: number;
    w: number;
    h: number;
}

export type Corner = 'tl' | 'tr' | 'bl' | 'br';

/** A style's colours, each [r, g, b] or [r, g, b, a] from 0 to 255 (ScreenOpts.colours, which replaces `accents`, is [r, g, b]). */
export interface ScreenPalette {
    background: RGBA;
    /** The colours shapes cycle through (replaced by ScreenOpts.colours). */
    accents: readonly RGBA[];
    /** Lettering on the background. */
    text: RGBA;
    /** Lettering on a filled shape. */
    ink: RGBA;
    /** Faint detail: grid ticks, rules, fills behind outlines. */
    dim: RGBA;
}

/** Sizes in grid units (ScreenCtx.u), and lettering rules. */
export interface ScreenMetrics {
    /** The sidebar's width and the bars' height. */
    side: number;
    bar: number;
    /** The space between shapes. */
    gap: number;
    /** A button's preferred height. */
    button: number;
    /** The smallest cap height lettering may shrink to, in pixels: what a glyph needs to be drawn at all. */
    minCapPx: number;
    /** Ems of space between letters. */
    tracking: number;
    /** Lettering upper-cased. */
    upper: boolean;
}

/**
 * What a frame draws: its title, and which of its edges it has, each true unless set false. `top` is the edge the
 * title sits on, `bottom` the closing edge, `side` the left edge (LCARS: the sidebar; plain: the tick rule). A frame
 * without one of them keeps that edge's margin small.
 */
export interface FrameSpec {
    title?: string;
    /** Leave the title out rather than refuse the screen when it can't be drawn at a size to read (filler titles). */
    titleOptional?: boolean;
    top?: boolean;
    bottom?: boolean;
    side?: boolean;
    /** The edges another pane is against, above or below: rounded nothing there, the two sides run on as one. */
    joins?: {
        top?: boolean;
        bottom?: boolean;
    };
}

/**
 * How a bar's ends are drawn: `start` and `end` capped (rounded, in LCARS). `dir` says which way it runs, 'h' or 'v',
 * for a short bar whose shape doesn't (by default along its longer side). `outer` rounds a capped end at that side
 * alone, by the bar's whole thickness: for one that closes a corner of the screen.
 */
export interface BarEnds {
    start?: boolean;
    end?: boolean;
    dir?: 'h' | 'v';
    outer?: 'top' | 'bottom';
}

/** Where a piece of lettering went, and the shape it was fitted to (for the overflow test). */
export interface TextTrace {
    text: string;
    drawn: string;
    /** Its cap height in pixels. */
    cap: number;
    /** What it letters: a button, a readout's label (shown whole or not at all) or its value. */
    role?: 'button' | 'readout-label' | 'readout-value';
    ink: Coverage;
    inkX: number;
    inkY: number;
    shape: Coverage;
    shapeX: number;
    shapeY: number;
}

/** What the drawing functions draw with. */
export interface ScreenCtx {
    img: Image;
    pal: ScreenPalette;
    font: OutlineFont;
    style: ScreenStyle;
    /** The grid unit in pixels: a 32nd of the shorter side of a screen about as wide as tall, up to a 20th of a long one's. */
    u: number;
    /** The art's box: the image less its margin. */
    area?: Box;
    /** The least cap height, in the image's pixels, that can be read on the panel it is for (see capToRead): `readable` gives it. */
    least?: number;
    /** The radius of each of the art's corners, in pixels: roundsCorner records them for the screen's outline. */
    edge?: Record<Corner, number>;
    /** The seeded random numbers: draw every random choice from this (never Math.random), so a seed gives one screen. */
    rand: () => number;
    trace?: TextTrace[];
}

export interface LabelOpts {
    colour?: RGBA;
    align?: 'left' | 'right' | 'centre';
    maxCap?: number;
    optional?: boolean;
}

/** A readout's options. `maxCap` is the largest cap height of its value (a grid of readouts is given one, so they match). */
export interface ReadoutOpts {
    optional?: boolean;
    maxCap?: number;
    /** With `optional`: the least cap height the label may have, and the value. */
    minCap?: number;
    minValue?: number;
    /** The label on a line above its value, for a narrow column, as the game's Mission Status panes have them (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:15107-15131). */
    stacked?: boolean;
}

/** A button's options. `key`: one of a pad of keys, lettered in its middle and as large as its few characters can be. */
export interface ButtonOpts {
    key?: boolean;
}

/** Seeded text for a screen given no content, in the style's voice: original, generic technical words. */
export interface ScreenFiller {
    title(rand: () => number): string;
    /** A button or readout label. */
    label(rand: () => number): string;
    /** A readout's value. */
    value(rand: () => number): string;
}

/** A screen style: see styles/index.ts. */
export interface ScreenStyle {
    name: string;
    description: string;
    font: FontRef;
    /** The default palette's name. */
    palette: string;
    palettes: Readonly<Record<string, ScreenPalette>>;
    alerts: Readonly<{
        red: ScreenPalette;
        yellow: ScreenPalette;
    }>;
    metrics: ScreenMetrics;
    filler: ScreenFiller;
    /** Draws the border round a pane and returns the content box: inside `box`, at least a pixel each way. */
    frame(ctx: ScreenCtx, box: Box, spec: FrameSpec): Box;
    bar(ctx: ScreenCtx, box: Box, colour: RGBA, ends?: BarEnds): void;
    corner(ctx: ScreenCtx, box: Box, which: Corner, colour: RGBA): void;
    /** Where a button in `box` puts its lettering, and its largest cap height (layouts size a group of buttons alike). */
    buttonText(ctx: ScreenCtx, box: Box, opts?: ButtonOpts): {
        box: Box;
        maxCap: number;
    };
    /** A button lettered in its buttonText box, at no more than `maxCap` when given. */
    button(ctx: ScreenCtx, box: Box, text: string, colour: RGBA, maxCap?: number, opts?: ButtonOpts): void;
    label(ctx: ScreenCtx, box: Box, text: string, opts?: LabelOpts): void;
    /** A labelled value. With `optional`, the label is shown whole or the readout not at all: returns whether it drew. */
    readout(ctx: ScreenCtx, box: Box, label: string, value: string, colour: RGBA, opts?: ReadoutOpts): boolean;
}
