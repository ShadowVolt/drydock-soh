// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/**
 * How the effects are shown: 'live' as the game's designer shows them, the FTL drives, the maneuver drive and
 * transporter pads at Low on odd seconds and High on even ones (lowHigh, OpenShoresMain@1c4a45c src/lib/atom/entities/design/dadesigner.cpp:5878); 'low' and
 * 'high' hold
 * one; 'off' shows none.
 */
export type EffectState = 'live' | 'off' | 'low' | 'high';

/** The clock: the last sequential frame (0-5) and the random frame (0-5). */
export interface EffectClock {
    readonly step: number;
    readonly rand: number;
}
