// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** A volume the designer gives a slider: the fixed systems, and each bay and FTL drive by its part id. */
export type VolumeKey = 'armor' | 'capacitor' | 'cryo' | 'fuel' | 'hold' | 'lifeSupport' | 'maneuverDrive' | 'powerPlant' | 'sensors' | 'shields' | 'framework' | `bay:${number}` | `ftl:${number}`;

export interface Allocation {
    readonly key: VolumeKey;
    /** Whole cubic meters. */
    readonly m3: number;
}

export interface Rebalanced {
    readonly allocations: readonly Allocation[];
    /** What changed, in the same order: cubic meters gained, or lost when negative. */
    readonly moved: readonly {
        readonly key: VolumeKey;
        readonly by: number;
    }[];
}
