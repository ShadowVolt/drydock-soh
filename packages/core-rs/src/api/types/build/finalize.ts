// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { CheckResult, Problem } from '../checks/problem';
import type { Design } from '../format/design';
import type { HullSuggestion } from './hull-suggestions';
import type { OffsetFound } from './offset-search';

/**
 * A step of the pass: what it is, and how far the pass is (`done` of `of` steps). Yielded once as each step starts, and
 * again with `within`, how far that step is, between the offset's grid counts and measures and between the boxes the
 * suggestions measure, so a host can show progress and stop there.
 */
export interface FinalizeStep {
    readonly kind: 'offset' | 'suggestion' | 'framework' | 'check';
    readonly done: number;
    readonly of: number;
    readonly within?: {
        readonly done: number;
        readonly of: number;
    };
}

/** Which step brought a refusal: the design as given ('design'), or a step of the pass. */
export type FinalizeStage = 'design' | FinalizeStep['kind'];

export interface FinalizeResult {
    /** The final copy; the design as given when the pass refused at the start. */
    readonly design: Design;
    readonly offset: OffsetFound | null;
    /**
     * Set when the offset used isn't the best one measured: the best gained `gain` m³ but adds a check problem, so the
     * next best was used. Null when the offset used is the best (or gains the same as it), and null when no offset is
     * used at all: the search's own note says why then.
     */
    readonly passedOver: {
        readonly gain: number;
    } | null;
    /** The suggestions offered for the moved copy; those in `accepted` are in `design`. */
    readonly suggestions: readonly HullSuggestion[];
    readonly accepted: readonly string[];
    /** The hull volume measured on the design as given and on the copy, m³ (0 when not measured). */
    readonly volume: {
        readonly before: number;
        readonly after: number;
    };
    /** The framework volume before and after, m³. */
    readonly framework: {
        readonly before: number;
        readonly after: number;
    };
    /** The check of the copy (of the design as given when refused at the start). */
    readonly check: CheckResult;
    /** What refuses Finalize; empty when the copy may be written. */
    readonly refusals: readonly Problem[];
    /** The step that brought the refusals; null when there are none. */
    readonly refusedAt: FinalizeStage | null;
    /** The compressed size near the game's limit (checkDesign's `compressed-size-near-limit`): written, but said. */
    readonly nearLimit: Problem | null;
    /** What the pass says besides: why there is no offset or suggestion, the commit's notes. */
    readonly notes: readonly string[];
}
