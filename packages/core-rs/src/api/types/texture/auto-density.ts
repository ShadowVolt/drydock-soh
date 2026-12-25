// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** Whose sheet it is: the hull's own (seen from boarding distance) or a kit piece's or prop's (seen standing by it). */
export type DensityRole = 'hull' | 'kit';

/** What Auto chose: the density, the sheet it implies and its costs, the cap that bound ('none' when none did), and why. */
export interface AutoDensity {
    pxPerFt: number;
    /** The area of sheet it budgets for, as a square: packing gives the sheet its real sides (atlas-sheet.ts packSheet). */
    sheetPx: [number, number];
    decodedBytes: number;
    worstCompressedBytes: number;
    capped: 'none' | '2048' | 'memory' | 'compressed';
    /** The side of the largest square every cap allows at this depth: how far packing may grow the sheet, whatever its shape. */
    maxSidePx: number;
    notes: string[];
}
