// SPDX-License-Identifier: MIT
// The check worker's jobs, with the slowest one apart. A check with the exact compressed size of a large design packs it
// as the game does, at zstd's level 19, which takes seconds and can't be stopped. So that check runs in a thread of its
// own (`start`), while this one goes on answering; and it is ended as soon as the design changes, when nobody waits for
// it anymore.
//
// Every answer is what a CheckServer gives for the same job, with one difference: an exact check the design changed
// under is answered with that design's quick result, which says of itself that it isn't exact. No Node APIs here:
// check-worker.ts gives the thread.
import type * as api from '@drydock-soh/core/api';
import type { CheckMirrorJob } from '../shared/doc-protocol';

/** The exact check, running elsewhere. */
export interface ExactCheck {
  /** Ends it: it answers nothing from then on. */
  end(): void;
}

export interface ExactChecksOptions {
  readonly api: Pick<typeof api, 'CheckServer' | 'saveDesign'>;
  post(a: api.CheckAnswer): void;
  /** The clock in ms. */
  now(): number;
  /** Runs the exact check of a design file's bytes elsewhere, and says once what came of it, later. */
  start(ask: ExactAsk, done: (a: ExactAnswer) => void): ExactCheck;
}
export interface ExactAsk {
  readonly bytes: Uint8Array;
  readonly shapeNotes: boolean;
}
export type ExactAnswer = { readonly ok: true; readonly result: api.CheckResult } | { readonly ok: false; readonly error: string };

type Check = Extract<api.CheckJob, { type: 'check' }>;
type Quick = Extract<api.CheckAnswer, { type: 'checked'; ok: true }>;

export class ExactChecks {
  private readonly server: api.CheckServer;
  /** The quick results of the design as it is now, by the job's shape-notes flag. */
  private readonly quick = new Map<boolean, Quick>();
  /** The exact checks asked for and not answered, oldest first. The first is running, once `running` is set. */
  private waiting: { readonly job: Check; readonly quick: Quick; readonly since: number }[] = [];
  private running: ExactCheck | null = null;
  /** Where the server's answer goes while this class asks it something itself. */
  private mine: ((a: api.CheckAnswer) => void) | null = null;

  constructor(private readonly o: ExactChecksOptions) {
    this.server = new o.api.CheckServer({ post: (a) => (this.mine ?? o.post)(a), now: () => o.now() });
  }

  handle(j: CheckMirrorJob): void {
    if (j?.type === 'check') return this.check(j);
    if (j?.type === 'load' || (j?.type === 'patchBytes' && j.patch !== null)) this.changed();
    this.server.handle(j as api.CheckJob); // 'patchBytes' is the Rust core's own server's, which alone is sent one
  }

  private changed(): void {
    this.running?.end();
    this.running = null;
    this.quick.clear();
    const late = this.waiting;
    this.waiting = [];
    for (const w of late) this.o.post({ ...w.quick, id: w.job.id, version: w.job.version });
  }

  private check(job: Check): void {
    const since = this.o.now();
    const shapeNotes = job.shapeNotes === true;
    let quick = this.quick.get(shapeNotes);
    if (!quick) {
      const a = this.ask({ ...job, exactCompressed: false });
      if (a.type !== 'checked' || !a.ok) return this.o.post(a);
      this.quick.set(shapeNotes, (quick = a));
    }
    // A design whose size the quick check already has exactly gets the same answer from both.
    if (job.exactCompressed === false || quick.result.compressed?.exact !== false) return this.o.post({ ...quick, id: job.id, version: job.version, ms: this.o.now() - since });
    this.waiting.push({ job, quick, since });
    if (this.waiting.length === 1) this.next();
  }

  /** Starts the exact check that waits longest. */
  private next(): void {
    const w = this.waiting[0];
    if (!w) return;
    const { id, version } = w.job;
    const answer = (a: ExactAnswer): void => {
      this.running = null;
      this.waiting.shift();
      this.o.post(a.ok ? { type: 'checked', id, version, ok: true, result: a.result, ms: this.o.now() - w.since } : { type: 'checked', id, version, ok: false, error: a.error });
      this.next();
    };
    try {
      this.running = this.o.start({ bytes: this.o.api.saveDesign(this.server.design!), shapeNotes: w.job.shapeNotes === true }, answer);
    } catch (e) {
      answer({ ok: false, error: e instanceof Error ? e.message : String(e) });
    }
  }

  /** The server's one answer to a check. */
  private ask(j: Check): api.CheckAnswer {
    let got: api.CheckAnswer | null = null;
    this.mine = (a) => void (got = a);
    try {
      this.server.handle(j);
    } finally {
      this.mine = null;
    }
    return got!;
  }
}

/** The other end: the check itself, in the thread of its own. */
export function exactCheck(a: Pick<typeof api, 'allChecks' | 'loadDesign'>, ask: ExactAsk): ExactAnswer {
  try {
    return { ok: true, result: a.allChecks(a.loadDesign(ask.bytes), { shapeNotes: ask.shapeNotes, exactCompressed: true }) };
  } catch (e) {
    return { ok: false, error: (e instanceof Error ? e.message : String(e)) || 'unknown error' };
  }
}
