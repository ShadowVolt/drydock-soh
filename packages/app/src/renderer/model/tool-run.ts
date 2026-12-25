// SPDX-License-Identifier: MIT
// A hull tool's preview and Apply, without the DOM (tool-panel.ts draws them). Each commit asks the document worker
// for a preview 150 ms after the last one; an answer for older options is dropped. Apply sends the edits of the
// preview shown, never others: typed text it commits first is previewed before anything is applied.
import type * as api from '@drydock-soh/core/api';
import type { PreviewAnswer } from '../../shared/doc-protocol';
import { noAnswer } from '../core-log';

/** How long after the last commit the preview is asked for, and how long it may take before the footer says so. */
export const DEBOUNCE_MS = 150;
export const SLOW_MS = 150;

/** What the run needs from its panel. */
export interface ToolRunIo {
  /** The edits the options make now; throws for options that can't be built (the message is shown as a refusal). */
  edits(): api.Edit[];
  preview(edits: readonly api.Edit[]): Promise<PreviewAnswer>;
  /** A typed value isn't valid: no preview is asked while one stands. */
  blocked(): boolean;
  /** The preview to draw changed (`answer`, or none). */
  shown(): void;
  /** An answer came: the panel is drawn again. */
  answered(): void;
  /** The footer's state changed. */
  footer(): void;
}

export class ToolRun {
  /** The answer for the options last asked about, once it came; null while none has. */
  answer: Exclude<PreviewAnswer, { stale: true }> | null = null;
  /** The edits the shown answer is for: what Apply sends. */
  previewed: api.Edit[] | null = null;
  /** A commit is waiting for its preview (Apply waits too), and the preview is slow to come. */
  waiting = false;
  slow = false;
  /**
   * The last preview asked for got no answer: the request failed, or came back stale with no step to ask again (the
   * worker gone). Apply waits for the next preview that builds.
   */
  failed = false;
  private seq = 0;
  private debounce: ReturnType<typeof setTimeout> | null = null;
  private slowTimer: ReturnType<typeof setTimeout> | null = null;
  private applying = false;
  /** Apply is waiting for its own preview: a second press does nothing. */
  private pressed = false;
  /** The preview asked for and not yet answered. */
  private flight: Promise<void> | null = null;
  private closed = false;

  constructor(private readonly io: ToolRunIo) {}

  /**
   * Whether the Apply button is on: there is something to apply. A commit still waiting for its preview counts (a click
   * flushes it); a refused or failed preview, or a value that isn't valid, does not.
   */
  get canApply(): boolean {
    if (this.applying || this.pressed || this.io.blocked()) return false;
    return this.waiting || (this.previewed !== null && this.answer?.ok === true);
  }

  /** What the footer says: 'updating' once a preview is late, 'waiting' before, then the preview, a failure or none. */
  get foot(): 'updating' | 'waiting' | 'preview' | 'failed' | 'none' {
    if (this.slow) return 'updating';
    if (this.waiting) return 'waiting';
    if (this.answer?.ok) return 'preview';
    return this.failed ? 'failed' : 'none';
  }

  /** A commit: the preview is asked for 150 ms after the last one, never while a typed value isn't valid. */
  schedule(): void {
    if (this.closed || this.applying) return;
    this.clearTimers();
    this.seq++;
    this.waiting = true;
    this.slow = false;
    if (this.io.blocked()) {
      this.waiting = false;
      this.answer = null;
      this.previewed = null;
      this.io.shown();
      return this.io.footer();
    }
    this.io.footer();
    this.debounce = setTimeout(() => void this.ask(), DEBOUNCE_MS);
  }

  /** A drag of the tool's handle begins, which asks by itself for what it shows (tool-drag.ts): what waits here is dropped, and an answer on its way is no longer wanted. */
  hold(): void {
    this.clearTimers();
    this.seq++;
    this.waiting = true;
    this.slow = false;
    this.io.footer();
  }

  /**
   * Apply: the edits to make, or null when there are none to make. `commitTyped` commits a field's uncommitted text,
   * as leaving the field would, and says whether it did. Typed text, or a commit still waiting for its preview, is
   * previewed at once (no debounce), and Apply goes on only when that preview builds and is still the latest: the
   * edits are always the ones a preview showed. A refusal stays shown, and the panel open.
   */
  async apply(commitTyped: () => boolean): Promise<api.Edit[] | null> {
    if (this.applying || this.pressed || this.closed) return null;
    const typed = commitTyped();
    if (this.io.blocked()) return null;
    if (typed || this.waiting) {
      this.pressed = true;
      try {
        if (!typed && this.debounce === null && this.flight) {
          // A preview for these options is already running: wait for it.
          const seq = this.seq;
          await this.flight;
          if (seq !== this.seq) return null;
        } else {
          this.clearTimers();
          const seq = ++this.seq;
          this.waiting = true;
          this.slow = false;
          this.io.footer();
          await this.ask();
          if (seq !== this.seq) return null;
        }
      } finally {
        this.pressed = false;
      }
    }
    const edits = this.previewed;
    if (this.waiting || this.io.blocked() || this.answer?.ok !== true || !edits) return null;
    this.applying = true;
    this.clearTimers();
    return edits;
  }

  /**
   * Apply's edits were refused as they were made (a step came between the preview and the commit): the refusal is the
   * answer shown, with the value it names, and the run goes on, so the panel stays open with its options.
   */
  refused(a: { refused: string; suggest?: api.Suggestion }): void {
    if (this.closed) return;
    this.applying = false;
    this.clearTimers();
    this.waiting = false;
    this.slow = false;
    this.failed = false;
    this.answer = { ok: false, refused: a.refused, ...(a.suggest ? { suggest: a.suggest } : {}) };
    this.previewed = null;
    this.io.shown();
    this.io.answered();
    this.io.footer();
  }

  /** The panel closed: no answer is taken from here on. */
  close(): void {
    this.closed = true;
    this.seq++;
    this.clearTimers();
  }

  private clearTimers(): void {
    if (this.debounce !== null) clearTimeout(this.debounce);
    if (this.slowTimer !== null) clearTimeout(this.slowTimer);
    this.debounce = this.slowTimer = null;
  }

  private ask(): Promise<void> {
    const p = this.run();
    this.flight = p;
    void p.finally(() => {
      if (this.flight === p) this.flight = null;
    });
    return p;
  }

  private async run(): Promise<void> {
    this.debounce = null;
    const seq = this.seq;
    let edits: api.Edit[];
    try {
      edits = this.io.edits();
    } catch (e) {
      return this.answered(seq, [], { ok: false, refused: e instanceof Error ? e.message : String(e) });
    }
    this.slowTimer = setTimeout(() => {
      this.slowTimer = null;
      if (seq !== this.seq) return;
      this.slow = true;
      this.io.footer();
    }, SLOW_MS);
    let a: PreviewAnswer;
    try {
      a = await this.io.preview(edits);
    } catch (err) {
      noAnswer("a tool's preview", err);
      a = { ok: false, stale: true };
    }
    this.answered(seq, edits, a);
  }

  private answered(seq: number, edits: api.Edit[], a: PreviewAnswer): void {
    if (seq !== this.seq || this.closed) return;
    this.clearTimers();
    this.waiting = false;
    this.slow = false;
    // No answer: the request failed, or the worker is gone. (When a step came first, it asks again at once.)
    const failed = !a.ok && 'stale' in a;
    this.failed = failed;
    this.answer = failed ? null : a;
    this.previewed = a.ok ? edits : null;
    this.io.shown();
    this.io.answered();
  }
}
