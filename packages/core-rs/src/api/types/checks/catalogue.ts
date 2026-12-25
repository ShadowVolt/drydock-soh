// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Severity } from './problem';

export interface ProblemIdInfo {
    /** The check site, as an official source citation; for a designer diagnostic, the spec row it comes from. */
    source: string;
    /** The worst severity it is emitted at. */
    severity: Severity;
    /** Every severity it is emitted at, when more than one (door-states-missing is a warning or a note); left out otherwise. */
    severities?: readonly Severity[];
    blocksFinalize: boolean;
}
