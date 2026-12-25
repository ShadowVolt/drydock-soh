// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** Where mergePoints puts the points: their centre, the first or last picked, or each connected group at its own centre. */
export type MergeAt = 'centre' | 'first' | 'last' | 'collapse';
