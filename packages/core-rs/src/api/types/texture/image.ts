// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** A colour: red, green, blue and an optional alpha (255, opaque, when left out), each 0-255. */
export type RGBA = readonly [number, number, number] | readonly [number, number, number, number];

/** A point [x, y] in pixels, x right and y down. */
export type Vec2 = readonly [number, number];

/**
 * How toPng writes an image. `depth`: 32 (the default) RGBA; 8 a palette PNG, quantising to 256 colours if it has
 * more; 1 a 1-bit palette PNG, quantising to 2 colours if it has more; 'auto' 1-bit for at most two colours, 8-bit
 * for at most 256, and otherwise RGBA, or with `quantise` an 8-bit PNG of the image quantised to 256 colours.
 * `dither` diffuses the quantising error (Floyd-Steinberg) instead of mapping each colour to its box's colour.
 */
export interface PngOptions {
    depth?: 'auto' | 1 | 8 | 32;
    quantise?: boolean;
    dither?: boolean;
}

export declare class Image {
    readonly width: number;
    readonly height: number;
    /** RGBA bytes, rows top first. Starts transparent black. */
    readonly data: Uint8Array;
    /** Drawing past an edge continues on the opposite edge (for tiling textures); off, it is clipped. */
    wrap: boolean;
    /**
     * `w` x `h`, transparent black. Each side at most IMAGE_WRITE_LIMIT_PX, a palette image's most; resizeToLimit makes a
     * reference picture (never a palette image) at up to RESIZE_LIMIT_MAX_PX with `maxPx`.
     */
    constructor(w: number, h: number, maxPx?: number);
    /** An Image of a PNG's pixels (any colour type the decoder reads), at its size; refuses one over the write limit. */
    static fromPng(png: Uint8Array): Image;
    /** The pixel at (x, y) as [r, g, b, a]; wraps or clips like drawing (a clipped pixel is [0, 0, 0, 0]). */
    get(x: number, y: number): [number, number, number, number];
    /** Sets every pixel to `c` (replacing, not blending). */
    fill(c: RGBA): this;
    /** Paints the rectangle from (x, y), w by h pixels (rounded to whole pixels). */
    rect(x: number, y: number, w: number, h: number, c: RGBA): this;
    /** A line from (x0, y0) to (x1, y1), `width` pixels wide (default 1), with square-cut ends, antialiased. */
    line(x0: number, y0: number, x1: number, y1: number, c: RGBA, width?: number): this;
    /** Fills the polygon through `pts` (even-odd rule, sampled at pixel centres). */
    poly(pts: readonly Vec2[], c: RGBA): this;
    /**
     * A linear gradient over the whole image, from colour `c0` at point `from` to `c1` at `to` (held beyond them),
     * painted over what is there. `steps` (default 0: smooth) bands it into that many flat steps.
     */
    gradient(from: Vec2, to: Vec2, c0: RGBA, c1: RGBA, steps?: number): this;
    /**
     * Seeded grain: brightens or darkens each pixel by up to `amount` (0-1) of full scale, mixing fine speckle with
     * soft blotches on a lattice that divides the image, so the noise tiles. The offset is stepped in eighths of
     * `amount`, which keeps the colour count low enough for a palette PNG. Alpha is kept.
     */
    noise(seed: number, amount: number): this;
    /** Draws `s` (upper-cased; unknown characters as '?') in the 5×7 font, its top-left at (x, y), `scale` pixels a dot. */
    text(s: string, x: number, y: number, c: RGBA, scale?: number): this;
    /** The number of distinct [r, g, b, a] colours: a palette PNG holds up to 256. */
    colourCount(): number;
    /**
     * PNG bytes of the image (see PngOptions). In the game's memory limit a 1-bit PNG costs 1 bit a pixel, an 8-bit
     * palette PNG 1 byte and RGBA 4 (knowledge/images.ts, decodedImageBytes).
     */
    toPng(opts?: PngOptions): Uint8Array;
    /**
     * A copy reduced to at most `max` colours (1 to 256; at least 2 for an image with clear pixels) by median cut over red, green, blue and alpha, each colour
     * weighted by how many pixels have it. A box's colour is its most common one when that holds at least a quarter of
     * its pixels (so flat fills and lettering keep their exact colours), else its weighted mean. Fully transparent
     * pixels keep one entry of their own when there are any (their most common colour), so a marking sheet's
     * background stays clear. With `dither`, the error is diffused to neighbouring pixels (Floyd-Steinberg), never into
     * or out of fully transparent ones. An image with `max` colours or fewer comes back as an exact copy. Deterministic.
     */
    quantised(max: number, opts?: {
        dither?: boolean;
    }): Image;
}

/** How far an image is from another of its size: the largest difference of any channel of any pixel (0-255), and the mean. */
export interface ColourError {
    worst: number;
    /** The mean difference over every pixel's four channels. */
    mean: number;
}
