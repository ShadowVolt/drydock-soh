// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { EdgeRef } from './select';
import type { FaceAttributesPatch } from './slice';

/** One end of a bridge, face-level: a region of faces (indices into its faces), removed; or the opening through an edge. */
export type BridgeEndFaces = {
    region: readonly number[];
} | {
    opening: EdgeRef;
};

/** How a bridge is built. See bridgeFaces. */
export interface BridgeOptions {
    /** How many rows of faces along the tube (default 1; for 'smooth', enough that each step turns at most SMOOTH_STEP_DEG). */
    segments?: number;
    /** 'straight' (the default): each rail a straight line; 'smooth': a cubic leaving each end along its way out (bridgeRail). */
    curve?: 'straight' | 'smooth';
    /** For 'smooth' rails: how far each end's handle reaches, × the ends' centres' distance / 3 (default 1). Not used by straight rails. */
    strength?: number;
    /** How many points round the loop the pairing is turned from the best match (default 0; negative turns the other way). */
    twist?: number;
    /** Attributes set on the tube's faces, over those it takes from end A. */
    faceAttributes?: FaceAttributesPatch;
    /** Target state mesh for State parts. */
    state?: number;
}
