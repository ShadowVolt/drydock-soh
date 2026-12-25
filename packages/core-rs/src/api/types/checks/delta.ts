// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Problem } from './problem';

/** What changed between two checks: problems only in the later one, only in the earlier one, and how many are in both. */
export interface CheckDelta {
    added: Problem[];
    resolved: Problem[];
    unchanged: number;
}
