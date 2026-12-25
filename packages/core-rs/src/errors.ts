// SPDX-License-Identifier: MIT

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

/** The edit of a list that was refused: its number from 1, its op (null for one with no name), and its own words without either. */
export interface RefusedEdit {
  readonly number: number;
  readonly op: string | null;
  readonly reason: string;
}

/** Core's refusal, in words for the user. The one class of it, so that `instanceof` holds everywhere. */
export class SohError extends Error {
  /** The value that builds, where the refusal names one for a single field. */
  suggest?: Suggestion;
  /** Of a refused list of edits: which one, and what it said. Only Rust gives it. */
  edit?: RefusedEdit;
  /** Refused for want of palette slots, and how many are missing: roomOffers tells what can be done. */
  noRoom?: number;

  constructor(message: string, suggest?: Suggestion, edit?: RefusedEdit, noRoom?: number) {
    super(message);
    this.name = 'SohError';
    if (suggest) this.suggest = suggest;
    if (edit) this.edit = edit;
    if (noRoom) this.noRoom = noRoom;
  }
}

/** f(), or `fallback` when it throws a SohError (a body that doesn't decode); any other error is rethrown. */
export function guarded<T>(f: () => T, fallback: T): T {
  try {
    return f();
  } catch (e) {
    if (!(e instanceof SohError)) throw e;
    return fallback;
  }
}
