// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type {
  CheckResult, Companion, Design, DesignDocument, allChecks, checkDelta, commandOf, commandOfCompanionEdit, commandOfEdits, commandWithCompanion, readCompanion,
  withCursor, writeCompanion,
} from '../api';
import type { cursorProblem } from '../companion/cursor';
import type { HostEvent, HostRequest } from './protocol';

/** The curated api's functions a CheckHost runs. */
export interface HostCore {
    readonly DesignDocument: typeof DesignDocument;
    readonly commandOf: typeof commandOf;
    readonly commandOfEdits: typeof commandOfEdits;
    readonly commandOfCompanionEdit: typeof commandOfCompanionEdit;
    readonly commandWithCompanion: typeof commandWithCompanion;
    readonly allChecks: typeof allChecks;
    readonly checkDelta: typeof checkDelta;
    readonly readCompanion: typeof readCompanion;
    readonly writeCompanion: typeof writeCompanion;
    readonly EMPTY_COMPANION: Companion;
    readonly withCursor: typeof withCursor;
    readonly cursorProblem: typeof cursorProblem;
}

/** What a host is given: where its events go, how it runs a check later, its clock in ms, and where its checks run. */
export interface CheckHostOptions {
    post(e: HostEvent): void;
    schedule(fn: () => void): void;
    now(): number;
    /**
     * Where a check that comes due goes, when given: the host runs none itself, and the check's answer comes back through
     * `checked` or `checkFailed`. Scheduling is as without it: one check per run of quick edits, none for a drag step.
     * Left out, the host checks in its own thread.
     */
    check?(job: {
        version: number;
        design: Design;
        shapeNotes: boolean;
        exactCompressed: boolean;
    }): void;
}

/** The host; the curated api exports it as CheckHost, with the core filled in. */
export declare class CheckHostBase {
    constructor(o: CheckHostOptions, core: HostCore);
    /** The open document, or null: for a caller in the host's own thread (the app's Claude tools), which applies its own commands to it and then calls noteChange. */
    get document(): DesignDocument | null;
    /** True when the companion file was read as unreadable at open. */
    get companionUnreadable(): boolean;
    /** For a caller that follows the document's changes: while a takeOutside request makes one, whether it is a new step, the last step made again, or no step. */
    get taking(): 'step' | 'amend' | 'inPlace' | null;
    /** The version now: 0 before a design is open. */
    get version(): number;
    /**
     * The version of the last change that moved the history (an open, an edit, a companion edit, an undo, a redo, an
     * amend, or a step noted with noteChange): an amend is taken only at this version. A reference rename or a cursor
     * move leaves it. 0 before a design is open.
     */
    get lastStepVersion(): number;
    /**
     * Records a change a same-thread caller made to `document` (apply, undo, redo): one version more and one check
     * scheduled, as an edit request does. Returns the new version. Throws SohError when no design is open.
     */
    noteChange(): number;
    /**
     * A check that ran elsewhere came back: posts 'checks' (the delta against the result posted before it) and 'timing',
     * as the host's own check does. A result for a version older than the last one posted, newer than the version now, or
     * for a document since replaced by an open, is dropped.
     */
    checked(version: number, result: CheckResult, ms: number): void;
    /** A check that ran elsewhere failed: posts 'checksFailed' for that version (dropped for a document since replaced). */
    checkFailed(version: number, error: string): void;
    /** Answers one request with one 'reply', and schedules the check a change asks for. */
    handle(r: HostRequest): void;
}
