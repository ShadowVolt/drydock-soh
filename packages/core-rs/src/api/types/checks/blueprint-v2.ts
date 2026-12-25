// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/**
 * Rule (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.h:43-48): 'old', the old figure alone against the limit; 'new', the server's (the v2 figure against the
 * limit, the old one against the ceiling); 'client', the new rule with the client's 2% margin.
 */
export type SizeRule = 'old' | 'new' | 'client';

/**
 * AuBpV2::SizeCheck (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.h:57-77), by field, without the payload; -1 where the game's field is -1 (not measured).
 * `codec` is 'zstd' when the v2 figure was measured, 'none' when it wasn't or was only estimated. `reportError` is
 * ReportError() (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.h:73-76): over 100 whole percent on the old rule, not ok on the others. `caveat` says how far Drydock's
 * figure can differ from the game's.
 */
export interface CompressedSizeCheck {
    rule: SizeRule;
    limit: number;
    ceiling: number;
    zlib: number;
    v2: number;
    v2Bound: number;
    v2Estimate: number;
    codec: 'none' | 'zstd' | 'zlib';
    ok: boolean;
    percent: number;
    shown: number;
    shownLimit: number;
    reportError: boolean;
    caveat: string;
    /**
     * False when the figure past the bound is the per-edit one: the level-3 frame in place of the level-19 size the game
     * makes there (compressedSizeCheck with `exact: false`); a check with `exact` true follows with the game's figure.
     */
    exact: boolean;
}
