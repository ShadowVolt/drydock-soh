// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { BagOf } from './option-bags';

/** The defaults and limits of atlasUV and bakeAtlas: sheet size and its most, island margin and padding, a marking's reach, a plate's side. Frozen. */
export declare const ATLAS_DEFAULTS: {
    readonly imagePx: 512;
    readonly maxImagePx: 2048;
    readonly marginPx: 8;
    readonly paddingPx: 2;
    readonly markDepthFt: 0.5;
    readonly platingPanelFt: 4;
};

/** planPalette's shared-sheet side: its default and its most. Frozen. */
export declare const PLANNER_DEFAULTS: {
    readonly maxSheetPx: 2048;
    readonly maxSheetPxLimit: 2048;
};

/** A bake material as fields: { colour }, { pattern, panelFt?, seed?, tone? } or { image, tileFt, tint? }. */
export declare const ATLAS_MATERIAL_FIELDS: {
    readonly colour: {
        readonly kind: 'colour';
        readonly description: 'one flat color [r, g, b] or [r, g, b, a], 0-255';
    };
    readonly pattern: {
        readonly kind: readonly ["hullPlating"];
        readonly description: "'hullPlating': plates drawn at the sheet's own resolution, so they stay crisp";
    };
    readonly panelFt: {
        readonly kind: 'number';
        readonly description: "hullPlating: a plate side in feet (4 by default)";
    };
    readonly seed: {
        readonly kind: 'whole';
        readonly description: 'hullPlating: the seed';
    };
    readonly tone: {
        readonly kind: 'colour';
        readonly description: 'hullPlating: the base color [r, g, b] or [r, g, b, a], 0-255';
    };
    readonly image: {
        readonly kind: 'bytes';
        readonly description: "a tiling image's PNG bytes";
    };
    readonly tileFt: {
        readonly kind: 'number';
        readonly description: 'the feet one repeat of the image covers';
    };
    readonly tint: {
        readonly kind: 'colour';
        readonly description: 'a tint over the image [r, g, b] or [r, g, b, a], 0-255';
    };
};

/** A bake material as fields (see atlasMaterial). */
export type AtlasMaterialSpec = BagOf<typeof ATLAS_MATERIAL_FIELDS>;

/** A bake marking as fields: AtlasMark's. */
export declare const ATLAS_MARK_FIELDS: {
    readonly image: {
        readonly kind: 'bytes';
        readonly required: true;
        readonly description: "the marking's PNG bytes";
    };
    readonly at: {
        readonly kind: 'point';
        readonly required: true;
        readonly description: 'its center on the ship [x, y, z], feet';
    };
    readonly up: {
        readonly kind: 'point';
        readonly required: true;
        readonly description: 'the way its top points [x, y, z]';
    };
    readonly normal: {
        readonly kind: 'point';
        readonly required: true;
        readonly description: 'the way it faces out [x, y, z]';
    };
    readonly sizeFt: {
        readonly kind: 'pair';
        readonly required: true;
        readonly description: '[width, height] in feet';
    };
    readonly depthFt: {
        readonly kind: 'number';
        readonly description: "how far along the normal it reaches surfaces, in feet (0.5 by default)";
    };
};

/** A bake marking as fields (see atlasMark). */
export type AtlasMarkSpec = BagOf<typeof ATLAS_MARK_FIELDS>;
