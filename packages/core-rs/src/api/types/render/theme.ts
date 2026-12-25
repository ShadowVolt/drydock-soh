// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

export type RGB = readonly [number, number, number];

/** An empire's theme colours, each [r, g, b] from 0 to 255; those left out are DEFAULT_THEME's. */
export interface ThemeColors {
    readonly exteriorPrimary?: RGB;
    readonly exteriorSecondary?: RGB;
    readonly exteriorTertiary?: RGB;
    readonly interiorPrimary?: RGB;
    readonly interiorSecondary?: RGB;
    readonly interiorTertiary?: RGB;
}
