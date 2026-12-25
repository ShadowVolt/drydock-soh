// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/**
 * A placed part's overrides: its shape, its paint, or both, differ from its library part's; `module`, there only when
 * true, says a station's, console's or turret's module does; `spots`, there only when true, says a station's or
 * console's crew spots do (withCrewSpotsOf).
 */
export interface PartOverride {
    readonly shape: boolean;
    readonly paint: boolean;
    readonly module?: true;
    readonly spots?: true;
}

/** What a revert takes: a placed prop by key, or one placed part by id. */
export type PropTarget = {
    placed: string;
} | {
    part: number;
};
