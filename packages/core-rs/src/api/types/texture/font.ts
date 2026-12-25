// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** An outline command in font units, y up. Contours start with M and close back to it. */
export type OutlineCmd = {
    op: 'M' | 'L';
    x: number;
    y: number;
} | {
    op: 'Q';
    cx: number;
    cy: number;
    x: number;
    y: number;
} | {
    op: 'C';
    c1x: number;
    c1y: number;
    c2x: number;
    c2y: number;
    x: number;
    y: number;
};

/** A parsed outline font. */
export interface OutlineFont {
    readonly unitsPerEm: number;
    readonly ascender: number;
    readonly descender: number;
    /** Height of the capital letters in font units (OS/2 sCapHeight, or the top of 'H'). */
    readonly capHeight: number;
    /** 'glyf' (TrueType, quadratic) or 'CFF ' (cubic). */
    readonly outlines: 'glyf' | 'CFF ';
    /** The glyph drawn for a code point (0, .notdef, when the font has none). */
    glyphIndex(codePoint: number): number;
    /** A glyph's advance width in font units. */
    advance(glyph: number): number;
    /** A glyph's outline, in font units, y up. */
    outline(glyph: number): readonly OutlineCmd[];
}

/** A coverage mask: w×h values 0-1, rows top first. */
export interface Coverage {
    w: number;
    h: number;
    a: Float32Array;
}

/**
 * The bundled fonts, both under the SIL Open Font License 1.1 (packages/core-rs/assets/fonts/*-OFL.txt and NOTICE):
 * 'lcars' is Antonio, a condensed sans in the LCARS style; 'sans' is Inter, for clear signage.
 */
export declare const BUNDLED_FONTS: Readonly<{
    readonly lcars: 'Antonio.ttf';
    readonly sans: 'Inter.ttf';
}>;

/**
 * A font: 'lcars' or 'sans' (bundled), 'pixel' (the 5×7 font), or a TrueType or CFF font's bytes. Never a path: the
 * core reads no file a caller names (a script in the run_script sandbox calls this with arguments a prompt may have
 * shaped). A host that takes a font file reads it with its own file access and passes the bytes.
 */
export type FontChoice = keyof typeof BUNDLED_FONTS | 'pixel' | Uint8Array;
