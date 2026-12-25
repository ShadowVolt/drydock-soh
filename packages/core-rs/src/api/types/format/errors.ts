// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/**
 * The value a refusal names that builds, as data beside its words: the edit whose argument it is, the path to the
 * field from the argument's name in EDIT_SIGNATURES down (['opts', 'width'], ['spec', 'line', 'step']), and the value
 * in core's units (feet, degrees), as the words name it after rounding. A host can offer it as a one-click fix.
 */
export interface Suggestion {
    /** The edit whose argument it names. */
    readonly op: string;
    /** From the edit's argument name (EDIT_SIGNATURES) down: ['opts', 'width'], ['spec', 'line', 'step']. */
    readonly path: readonly (string | number)[];
    /** The value that builds, in core's units (feet, degrees), as the words name it after rounding. */
    readonly value: number | readonly number[];
}
