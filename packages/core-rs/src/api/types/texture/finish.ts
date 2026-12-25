// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';
import type { LookName } from '../knowledge/textures';
import type { EffectUvMode } from './looks';

/** A color, each channel 0 to 255. */
export type Rgb = readonly [number, number, number];

/**
 * A value that fades across the corners: linearly from point `from` (values[0]) to point `to` (values[1]), held
 * beyond each end; or radially from `center` (values[0]) to `radius` feet away (values[1]), held beyond it.
 */
export type Fade<T> = {
    from: Vec3;
    to: Vec3;
    values: readonly [T, T];
} | {
    center: Vec3;
    radius: number;
    values: readonly [T, T];
};

/** The face fields setFinish sets. */
export interface FinishPatch {
    paint?: {
        spec: number;
        a: number;
        r: number;
        g: number;
        b: number;
        pad: number;
    } | null;
    colorTheme?: number | null;
    opacity?: number;
    shine?: number;
    reflectivity?: number;
    selfIllumination?: number;
}

/** The systems a face can show the effect of. */
export type SystemName = 'ftl' | 'lifeSupport' | 'maneuver' | 'powerPlant' | 'sensor' | 'shield' | 'transporter' | 'weapon' | 'capacitor';

/** What tieToSystem takes beside the system. */
export interface TieOptions {
    /** For FTL drives, weapons and transporter pads: the station whose effect number the faces follow, by part id. */
    station?: number;
    /** Or the number itself: 1 to 4 for FTL drives, 1 to 10 for weapons and transporter pads. */
    index?: number;
    /** How the effect frame lies on each face: 'frame' (the default) over the whole face, 'flat' one texel. */
    layout?: EffectUvMode;
    /** The corners' effect intensity, 1 by default. */
    intensity?: number;
    /** Lower the faces' own glow to a dim base (self-illumination and corner glow at most 0.15), so the effect reads; on by default. */
    dimOwnGlow?: boolean;
}

/** What facesWhere looks for; every criterion given must hold. */
export interface FacesWhere {
    /** A texture of the list (surfaceOf) by id: the faces on its slot, and on a shared sheet those inside its rectangle. */
    texture?: string;
    /** A palette slot, as the game shows it. */
    slot?: number;
    /** A paint color, 0 to 255 each (the face's own, at any alpha above 0). */
    paint?: Rgb;
    /** A surface effect number; 0 for faces with none. */
    effect?: number;
    /** A named look (LOOKS): the faces whose fields are what it sets. */
    look?: LookName;
}
