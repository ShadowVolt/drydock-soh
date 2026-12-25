// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { ColourError, Image } from './image';
import type { PlannedEdit } from './planner';
import type { PaletteReport } from './slots';

/** What Pack would do: the edits, the palette before and after, the slots freed, the sheets, reductions, pieces kept apart, notes. */
export interface PackPlan {
    edits: PlannedEdit[];
    before: PaletteReport;
    after: PaletteReport;
    /** Slots faces used before and none use after. */
    freed: number[];
    sheets: {
        slot: number;
        image: Image;
        pieces: {
            id: string;
            rect: [number, number, number, number];
        }[];
    }[];
    /** Each sharing of colors that changed pixels, by texture id, with its error (in the notes too). */
    reductions: {
        ids: string[];
        error: ColourError;
    }[];
    /** Textures left on sheets of their own because sharing would show, and why. */
    apart: {
        ids: string[];
        why: string;
    }[];
    notes: string[];
}

/** Pack's options: the largest sheet side (2048 by default) and the shares of the game's limits it may take. */
export interface PackOptions {
    maxSheetPx?: number;
    budget?: {
        memoryShare?: number;
        compressedShare?: number;
    };
}
