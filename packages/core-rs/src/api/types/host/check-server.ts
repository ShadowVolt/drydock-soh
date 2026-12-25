// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { allChecks, Design, loadDesign, patchDesign } from '../api';
import type { CheckAnswer, CheckJob } from './protocol';

/** The curated api's functions a CheckServer runs. */
export interface ServerCore {
    readonly loadDesign: typeof loadDesign;
    readonly patchDesign: typeof patchDesign;
    readonly allChecks: typeof allChecks;
}

/** What a server is given: where its answers go, and its clock in ms. */
export interface CheckServerOptions {
    post(a: CheckAnswer): void;
    now(): number;
}

/** The server; the curated api exports it as CheckServer, with the core filled in. */
export declare class CheckServerBase {
    constructor(o: CheckServerOptions, core: ServerCore);
    /** The copy as it is now; null when there is none to check. */
    get design(): Design | null;
    /** Handles one job: a load or patch changes the copy, a check answers with one 'checked'. */
    handle(j: CheckJob): void;
}
