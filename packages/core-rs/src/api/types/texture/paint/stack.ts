// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Blend, Gradient, LayerColor, LayerKind, LayerMask } from '../../companion/surface-paint';
import type { ScreenRecipe, TextRecipe } from '../../companion/surface-sheets';
import type { Command } from '../../model/document';

/**
 * What becomes of a picture that isn't the layers' size: 'resample' stretches it over all of them; 'middle' keeps its
 * pixels as they are, centered, cut at the layers' edges and clear round it.
 */
export type LayerFit = 'resample' | 'middle';

/** Some fields of a recipe: null takes one off, or puts it back to what a new layer has. */
type FieldsOf<T> = { readonly [K in keyof T]?: T[K] | null };
/**
 * A text layer's fields. A new one needs `text`; left out, the font is 'sans', the color white, the box the whole sheet, the text
 * centered and its edges soft.
 */
export type TextFields = FieldsOf<TextRecipe>;
/**
 * A display's fields. A new one needs `layout`; left out, the style is 'lcars', the box the whole sheet, the seed 1, the panel 0.75 ft
 * and read from 3.5 ft (a doorPanel from 5).
 */
export type ScreenFields = FieldsOf<ScreenRecipe>;

/**
 * addLayer(texture, { kind, name?, fill?, mask?, png?, fit?, text?, screen?, at? }): a new layer on texture `texture`'s stack, as one step: 'paint'
 * (empty), 'fill' (a color or a gradient, over the whole sheet until it has a mask) or 'image' (`png`, at the layers'
 * size, or of another with `fit`: LayerFit), 'text' (`text`) or 'screen' (`screen`, a display), which stay editable: they are drawn
 * from their fields whenever the sheet is. `mask` is a set of faces or a mask by the ship's shape, as setLayer takes it. It
 * goes on top, or at place `at` from the bottom.
 *
 * addLayer(texture, { like, name?, at? }): a copy of layer `like` (its id, like layer-2): its kind, pixels, fill, text or display and its
 * settings (shown or hidden, opacity, blend and a mask of faces), the pixels shared with the original until either is
 * changed, so a copy costs no time or memory. A layer with a painted mask can't be copied.
 */
export declare function addLayer(texture: string, layer: {
    kind: Exclude<LayerKind, 'strips'>;
    name?: string;
    fill?: LayerColor | Gradient;
    mask?: LayerMask;
    png?: Uint8Array;
    fit?: LayerFit;
    text?: TextFields & Pick<TextRecipe, 'text'>;
    screen?: ScreenFields & Pick<ScreenRecipe, 'layout'>;
    at?: number;
} | {
    like: string;
    name?: string;
    at?: number;
}): Command;

/** What setLayer changes: each field left out stays; a mask of null is taken off. `text` and `screen` change the fields given of a text or a display. */
export interface LayerPatch {
    name?: string;
    visible?: boolean;
    opacity?: number;
    blend?: Blend;
    mask?: LayerMask | null;
    fill?: LayerColor | Gradient;
    text?: TextFields;
    screen?: ScreenFields;
}
