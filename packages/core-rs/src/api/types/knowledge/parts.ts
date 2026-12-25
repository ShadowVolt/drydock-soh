// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

export type ReferenceFamily = 'mesh' | 'void' | 'barrier' | 'screen' | 'station' | 'console' | 'icon' | 'state' | 'path' | 'other';

/**
 * How a part's geometry is laid out: 'faces', a face list; 'floor-quad', one quad lying on the floor (an icon at a
 * spot); 'wall-quad', one upright quad (a screen); 'point', an icon quad that marks a point; 'segment', a path or fence
 * segment; 'state-faces', a face list for each of the part's states.
 */
export type Placement = 'faces' | 'floor-quad' | 'wall-quad' | 'point' | 'segment' | 'state-faces';

export interface SettingReference {
    readonly name: string;
    /** The settings model's kind (model/settings.ts SettingSpec.kind). */
    readonly kind: string;
    /** For a choice: the names of the values 0, 1, 2, ... */
    readonly choices?: readonly string[];
    /** What a new part of the type holds: the game constructor's value. */
    readonly default: unknown;
    readonly meaning: string;
}

export interface PartReference {
    readonly type: number;
    /** As partTypeName gives it. */
    readonly name: string;
    /** The name the game's designer shows (the class's TypeName). */
    readonly title: string;
    readonly family: ReferenceFamily;
    /** One or two plain sentences. */
    readonly purpose: string;
    readonly requires: readonly string[];
    readonly placement: Placement;
    /** A state part's states, by id. */
    readonly states?: readonly {
        id: number;
        name: string;
    }[];
    readonly settings: readonly SettingReference[];
    /** The game source lines the entry comes from. */
    readonly source: string;
}
