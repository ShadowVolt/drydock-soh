// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { RGBA } from '../texture/image';

/** The kinds of value an option takes; a list of literals is a choice of those. */
export type Kind = 'number' | 'whole' | 'text' | 'boolean' | 'colour' | 'colourOrNull' | 'colours' | 'rgbs' | 'numbers' | 'texts' | 'font' | 'screenFont' | 'bytes' | 'shadow' | 'point' | 'pair' | readonly (string | number)[];

export interface Field {
    readonly kind: Kind;
    readonly required?: true;
    readonly description: string;
}

export type Fields = Readonly<Record<string, Field>>;

/**
 * A font: 'sans' or 'lcars' (bundled), 'pixel' (the 5x7 font; not for screens), or a TrueType or CFF font's bytes.
 * Never a path: the api reads no file a caller names. A host with a font file reads it and passes the bytes.
 */
export type FontOption = 'sans' | 'lcars' | 'pixel' | Uint8Array;

export type ValueOf<K> = K extends 'number' | 'whole' ? number : K extends 'text' ? string : K extends 'boolean' ? boolean : K extends 'colour' ? RGBA : K extends 'colourOrNull' ? RGBA | null : K extends 'colours' ? readonly RGBA[] : K extends 'rgbs' ? readonly (readonly [number, number, number])[] : K extends 'numbers' ? readonly number[] : K extends 'texts' ? readonly string[] : K extends 'font' ? FontOption : K extends 'screenFont' ? Exclude<FontOption, 'pixel'> : K extends 'bytes' ? Uint8Array : K extends 'shadow' ? {
    readonly colour: RGBA;
    readonly dx: number;
    readonly dy: number;
} | null : K extends 'point' ? readonly [number, number, number] : K extends 'pair' ? readonly [number, number] : K extends readonly (infer E)[] ? E : never;

export type Required<F extends Fields> = {
    [N in keyof F]: F[N] extends {
        required: true;
    } ? N : never;
}[keyof F];

/** The bag a table describes: its required names, and the rest optional. */
export type BagOf<F extends Fields> = {
    readonly [N in Required<F>]: ValueOf<F[N]['kind']>;
} & {
    readonly [N in Exclude<keyof F, Required<F>>]?: ValueOf<F[N]['kind']>;
};

/** Each generateTexture kind's options. */
export declare const TEXTURE_OPTION_FIELDS: {
    readonly hullPlating: {
        readonly panelFt: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly seed: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly tone: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly panels: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly sizePx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly heightPx: {
            readonly kind: 'whole';
            readonly description: string;
        };
    };
    readonly grating: {
        readonly seed: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly tone: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly cells: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly cellFt: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly sizePx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly heightPx: {
            readonly kind: 'whole';
            readonly description: string;
        };
    };
    readonly windowStrip: {
        readonly seed: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly hull: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly glow: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly dark: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly windows: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly lit: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly windowFt: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly sizePx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly heightPx: {
            readonly kind: 'whole';
            readonly description: string;
        };
    };
    readonly stripes: {
        readonly colours: {
            readonly kind: 'colours';
            readonly required: true;
            readonly description: 'the colors in turn, at least two';
        };
        readonly widths: {
            readonly kind: 'numbers';
            readonly description: 'each color\'s relative width (equal by default)';
        };
        readonly direction: {
            readonly kind: readonly ["diagonal", "horizontal", "vertical"];
            readonly description: 'which way the stripes run (diagonal by default)';
        };
        readonly sizePx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly heightPx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly tileFt: {
            readonly kind: 'number';
            readonly description: string;
        };
    };
    readonly lettering: {
        readonly text: {
            readonly kind: 'text';
            readonly required: true;
            readonly description: 'the text';
        };
        readonly font: {
            readonly kind: 'font';
            readonly description: "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)";
        };
        readonly colour: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly background: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly outline: {
            readonly kind: 'colourOrNull';
            readonly description: 'an outline color, or null for none';
        };
        readonly outlinePx: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly shadow: {
            readonly kind: 'shadow';
            readonly description: 'a shadow { colour, dx, dy } in pixels, or null for none';
        };
        readonly sizePx: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly sizeFt: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly tracking: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly weight: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly antialias: {
            readonly kind: 'boolean';
            readonly description: 'false gives two flat colors';
        };
        readonly upper: {
            readonly kind: 'boolean';
            readonly description: 'upper-case the text';
        };
        readonly paddingPx: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly heightFt: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly scale: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly smooth: {
            readonly kind: 'boolean';
            readonly description: 'pixel font: rounded, antialiased dots';
        };
    };
    readonly aztecPlating: {
        readonly seed: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly tone: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly cells: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly cellFt: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly scale: {
            readonly kind: readonly ["fine", "standard", "broad"];
            readonly description: '1, 1.5 or 3 ft cells';
        };
        readonly contrast: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly run: {
            readonly kind: readonly ["across", "up"];
            readonly description: 'which way the strakes run';
        };
        readonly sizePx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly heightPx: {
            readonly kind: 'whole';
            readonly description: string;
        };
    };
    readonly smoothHullPlating: {
        readonly seed: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly tone: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly panels: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly panelFt: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly sizePx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly heightPx: {
            readonly kind: 'whole';
            readonly description: string;
        };
    };
    readonly lcarsPanel: {
        readonly rows: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly labels: {
            readonly kind: 'texts';
            readonly description: 'the button labels';
        };
        readonly title: {
            readonly kind: 'text';
            readonly description: 'the title';
        };
        readonly font: {
            readonly kind: 'font';
            readonly description: "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)";
        };
        readonly seed: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly widthPx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly heightPx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly widthFt: {
            readonly kind: 'number';
            readonly description: string;
        };
    };
    readonly lcarsLabel: {
        readonly text: {
            readonly kind: 'text';
            readonly required: true;
            readonly description: 'the text';
        };
        readonly colour: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly font: {
            readonly kind: 'font';
            readonly description: "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)";
        };
        readonly heightPx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly heightFt: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly widthPx: {
            readonly kind: 'whole';
            readonly description: string;
        };
    };
    readonly windowRow: {
        readonly seed: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly windows: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly lit: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly windowFt: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly sizePx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly heightPx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly hull: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly glow: {
            readonly kind: 'colour';
            readonly description: string;
        };
    };
    readonly nacelleGrille: {
        readonly slats: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly slatFt: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly sizePx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly heightPx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly glow: {
            readonly kind: 'colour';
            readonly description: string;
        };
    };
    readonly bussardGlow: {
        readonly colour: {
            readonly kind: readonly ["red", "orange"];
            readonly description: 'the glow';
        };
        readonly sizePx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly heightPx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly diameterFt: {
            readonly kind: 'number';
            readonly description: string;
        };
    };
    readonly deflectorGlow: {
        readonly colour: {
            readonly kind: readonly ["blue", "amber"];
            readonly description: 'the glow';
        };
        readonly sizePx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly heightPx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly diameterFt: {
            readonly kind: 'number';
            readonly description: string;
        };
    };
    readonly escapePodHatch: {
        readonly number: {
            readonly kind: 'text';
            readonly description: 'the hatch number';
        };
        readonly tone: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly sizePx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly heightPx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly widthFt: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly font: {
            readonly kind: 'font';
            readonly description: "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)";
        };
    };
    readonly deckPlating: {
        readonly seed: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly tone: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly tiles: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly tileFt: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly sizePx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly heightPx: {
            readonly kind: 'whole';
            readonly description: string;
        };
    };
    readonly wallPanels: {
        readonly seed: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly wall: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly accent: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly panels: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly panelFt: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly wallFt: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly sizePx: {
            readonly kind: 'whole';
            readonly description: string;
        };
    };
    readonly registry: {
        readonly text: {
            readonly kind: 'text';
            readonly required: true;
            readonly description: 'the text';
        };
        readonly font: {
            readonly kind: 'font';
            readonly description: "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)";
        };
        readonly colour: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly shadow: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly sizePx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly sizeFt: {
            readonly kind: 'number';
            readonly description: string;
        };
    };
    readonly deckLabel: {
        readonly text: {
            readonly kind: 'text';
            readonly required: true;
            readonly description: 'the text';
        };
        readonly font: {
            readonly kind: 'font';
            readonly description: "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)";
        };
        readonly colour: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly plate: {
            readonly kind: 'colour';
            readonly description: string;
        };
        readonly sizePx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly sizeFt: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly depth: {
            readonly kind: readonly [1, 8];
            readonly description: 'the image depth: 1 (two colors) or 8 (indexed)';
        };
    };
    readonly warningSign: {
        readonly text: {
            readonly kind: 'text';
            readonly required: true;
            readonly description: 'the text';
        };
        readonly font: {
            readonly kind: 'font';
            readonly description: "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)";
        };
        readonly sizePx: {
            readonly kind: 'whole';
            readonly description: string;
        };
        readonly widthFt: {
            readonly kind: 'number';
            readonly description: string;
        };
        readonly depth: {
            readonly kind: readonly [1, 8];
            readonly description: 'the image depth: 1 (two colors) or 8 (indexed)';
        };
    };
};

/** renderScreen's options. */
export declare const SCREEN_OPTION_FIELDS: {
    readonly width: {
        readonly kind: 'whole';
        readonly required: true;
        readonly description: 'width in pixels';
    };
    readonly height: {
        readonly kind: 'whole';
        readonly required: true;
        readonly description: 'height in pixels';
    };
    readonly title: {
        readonly kind: 'text';
        readonly description: 'the title';
    };
    readonly labels: {
        readonly kind: 'texts';
        readonly description: 'labels to show';
    };
    readonly values: {
        readonly kind: 'texts';
        readonly description: 'values to show';
    };
    readonly palette: {
        readonly kind: 'text';
        readonly description: "one of the style's palettes (LCARS: 'classic', 'blue', 'red')";
    };
    readonly colours: {
        readonly kind: 'rgbs';
        readonly description: "accent colors [r, g, b] in place of the palette's";
    };
    readonly font: {
        readonly kind: 'screenFont';
        readonly description: "'sans' or 'lcars' (bundled), or a font's bytes (a font file read by the host; never its path)";
    };
    readonly seed: {
        readonly kind: 'whole';
        readonly description: string;
    };
    readonly silhouette: {
        readonly kind: 'bytes';
        readonly description: "the schematic layout's ship: PNG bytes";
    };
    readonly margin: {
        readonly kind: 'number';
        readonly description: string;
    };
    readonly corners: {
        readonly kind: readonly ["filled", "transparent"];
        readonly description: "'transparent' clears what is outside the outline";
    };
    readonly missing: {
        readonly kind: 'text';
        readonly description: "what to put in place of a character the font lacks ('' leaves it out)";
    };
    readonly panelFt: {
        readonly kind: 'number';
        readonly description: string;
    };
    readonly distanceFt: {
        readonly kind: 'number';
        readonly description: string;
    };
    readonly strict: {
        readonly kind: 'boolean';
        readonly description: 'refuse the screen where text given is not shown, shortened or too small';
    };
};

/** The texture kinds generateTexture draws. */
export type TextureKindName = keyof typeof TEXTURE_OPTION_FIELDS;

/** Each texture kind's options, by kind. */
export type TextureOptionsByKind = {
    readonly [K in TextureKindName]: BagOf<(typeof TEXTURE_OPTION_FIELDS)[K]>;
};

/** renderScreen's options. */
export type ScreenOptionBag = BagOf<typeof SCREEN_OPTION_FIELDS>;
