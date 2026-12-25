// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { OwnPicture } from './own-image';
import type { SlotSource } from './sampler';

export type Four = readonly [number, number, number, number];

/** What core's renderer gives one face before lighting, at its probe point (faceColours). */
export interface FaceColour {
    /** The face's index in designerFaces(d, part).faces. */
    readonly face: number;
    /** What it is drawn with: its slot's source (a custom image that doesn't decode or fit shows its library texture), or the part's own picture. */
    readonly source: SlotSource | {
        readonly kind: 'own';
        readonly key: string;
    };
    /** The probe UV: storedUv moved to the centre of the level-0 texel it falls in (a coordinate the texture clamps, outside 0 to 1, kept as is). */
    readonly uv: readonly [number, number];
    /** The centroid of the stored UVs of the face's first drawable triangle. */
    readonly storedUv: readonly [number, number];
    /** The level-0 texture's width and height. */
    readonly size: readonly [number, number];
    /** GL_LINEAR at level 0 at `uv`, with the texture's wrap; 0-255. */
    readonly texel: Four;
    /**
     * False where the designer discards the fragment: the texel's alpha at or below 0.01 (SetGlowDiscard(0, 0, 0, .01f),
     * OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:3189; OpenShoresMain@ae5f268
     * src/lib/graphics/resources/shaders/Sc.f.glsl:75-76), so a texel of alpha 2 or less, Old Spacecraft's cut ones among
     * them. The face shows nothing there and `colour` is not shown.
     */
    readonly drawn: boolean;
    /** The face's paint, [r, g, b, amount] 0-1, as facePaint gives it with DEFAULT_THEME (own faces too). */
    readonly paint: Four;
    /** round(texel.rgb + (paint.rgb·255 − texel.rgb)·paint.amount), 0-255: the mix in stored values. */
    readonly colour: readonly [number, number, number];
    /** The face's own opacity. */
    readonly opacity: number;
    /** Its self-illumination, 0-1; 1 on every face of a part drawn whole at full self-illumination. */
    readonly glow: number;
    /** The mean of the probe triangle's corners' glow colors (cornerGlow), [r, g, b] 0-1: what the game adds to the light there. */
    readonly vertexGlow: readonly [number, number, number];
    /** The part's own picture, on the slot-0 faces it covers; their texel is the picture's. */
    readonly own?: OwnPicture;
    /** 'uv': the probe UV isn't finite. */
    readonly skip?: 'uv';
    /**
     * The surface effect frame drawn over the face (effectImage, at the options' state, clock and time) and the probe
     * triangle's mean corner effect intensity; null where the face shows no effect.
     */
    readonly effect: {
        readonly file: string;
        readonly intensity: number;
    } | null;
}
