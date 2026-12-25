// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { CompressedSizeCheck } from '../checks/blueprint-v2';
import type { SurfaceTexture } from '../companion/surface';

/** The palette as the Surface workspace shows it: each texture, each slot, and the costs. */
export interface PaletteReport {
    /**
     * kindDiffers: the stored list keeps it a Picture, but its faces run past its edge, so the game tiles it (the kind a
     * derived list gives, tiledSlots). The stored kind stands, as the user may have set it; the list says so in a line.
     */
    textures: {
        id: string;
        name: string;
        kind: 'image' | 'library' | 'material';
        repeats: boolean;
        place: SurfaceTexture['place'];
        faces: number;
        /** In ft², a door's faces once, as it stands closed. */
        area: number;
        /** The strips and pieces it has, counted as trimUse does: 0 for a picture without them. `found`: read from its faces, not kept in the notes. */
        strips: number;
        pieces: number;
        found: boolean;
        bytes: number;
        noSource: boolean;
        kindDiffers?: true;
    }[];
    slots: {
        slot: number;
        pinned: boolean;
        holds: 'texture' | 'sheet' | 'library' | 'material' | 'free';
        ids: string[];
        size: [number, number] | null;
        depth: 1 | 8 | 32 | null;
        faces: number;
        bytes: number;
        /** Only default floors and ceilings of rooms show it: they give it back when a texture needs it. */
        lent?: true;
    }[];
    /** Slots faces use, without those lent to default floors and ceilings. */
    used: number;
    /** The whole design's memory (memoryBreakdown's total) against the 120,000,000-byte limit. */
    memory: {
        bytes: number;
        limit: number;
        share: number;
    };
    /** The compressed-size check as an edit makes it (compressedSizeCheck with exact: false), or null when the design can't be written. */
    compressed: CompressedSizeCheck | null;
}
