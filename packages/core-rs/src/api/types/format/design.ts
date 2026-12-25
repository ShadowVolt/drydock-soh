// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Part } from './parts';

export interface PaletteSlot {
    texLibId: number;
    image: Uint8Array | null;
    imageName: string | null;
}

/**
 * Read-only fields are either decoded views of raw bytes that encodeDesign
 * ignores (verState, palette, typeVersion) or define the layout of the raw
 * bytes kept with them (designType, headRest, pre, tail).
 */
export interface Design {
    readonly designType: 1 | 2;
    id: number;
    name: string | null;
    archId: number;
    archName: string | null;
    /** Version in the high nibble, state in the low nibble. */
    readonly verState: number;
    /** Raw bytes from the version/state byte up to the end of the views. */
    readonly headRest: Uint8Array;
    /** Decoded read-only view of headRest; encodeDesign ignores it. */
    readonly palette: readonly PaletteSlot[];
    /** Spacecraft (version byte >> 4) or building (version byte) type version. */
    readonly typeVersion: number;
    /** Type-specific fields before the part list. */
    readonly pre: Uint8Array;
    parts: Part[];
    /** Type-specific fields after the part list. */
    readonly tail: Uint8Array;
}
