// SPDX-License-Identifier: MIT
// What main does when a design tab's page is lost and comes back: its renderer stopped ('crashed'), or its own script
// moved it to about:blank, which Electron commits without asking (navigation-guard.ts; 'moved'). Either way the page's
// state is gone while main and the document worker still hold the design, so the page is reloaded the same way: the
// worker lets go of busy, the tab's waiting calls are dropped, then h.pageGone drops the saves the old page was asked
// for, writes the recovery copy and points the tab at the file it has now; only then is the page loaded again, and it
// reopens that file. A second loss within a minute isn't reloaded (a design that stops the page as it loads would
// loop): a box says where the work is. Either way the reloaded page is told what pageGone says: where a design never
// saved was kept (it comes back blank), or that the latest changes couldn't be kept. A saved design's copy needs no
// note: the page is offered it as it reopens the file.
import type { PageGone } from './ipc-handlers';
import { tooManyCrashes } from './recovery';

/** How the page was lost: its renderer stopped, or it moved itself to about:blank from `home`, its last app URL. */
export type PageLoss = { how: 'crashed' } | { how: 'moved'; home: string };

/** What a tab's loss needs of main, for one tab. */
export interface PageLostDeps {
  /** The document worker lets go of busy (DocWorkers.pageReset). */
  pageReset(): void;
  /** The tab's waiting Claude calls and downloads are dropped. */
  dropCalls(): void;
  /** Whether main still has the tab. */
  hasTab(): boolean;
  /** h.pageGone: saves dropped, the recovery copy written, the tab's file made the one to reopen. */
  pageGone(): Promise<PageGone>;
  /**
   * The page is loaded again: reload() after a crash (the page keeps its app URL), loadURL(`url`) after a move (the
   * current entry is about:blank by then, so a reload would load that). False when it has no page now.
   */
  reload(url: string | null): boolean;
  /** Tells the reloaded page `text` (CHANNELS.notice), once it listens. */
  tell(text: string): void;
  /** A second loss within a minute: the box saying where the work is, once the copy is settled. */
  loopBox(o: { dirty: boolean; copy: string | null; lost: boolean; notice: string | null }): void;
  /** The tab's design's dirty flag now, for a pageGone that failed. */
  dirty(): boolean;
  warn(message: string): void;
}

/**
 * Handles a loss of the tab's page at `now` (ms): `losses` is the tab's history, crashes and moves together, which this
 * adds to. Resolves once the page is reloaded or the loop box asked for; late copies' notices follow on their own.
 */
export async function tabPageLost(d: PageLostDeps, losses: number[], loss: PageLoss, now: number): Promise<void> {
  d.pageReset();
  d.dropCalls();
  if (!d.hasTab()) return;
  const loop = tooManyCrashes(losses, now);
  losses.push(now);
  const gone = await d.pageGone().catch((e: unknown): PageGone => {
    d.warn(`the tab's recovery copy couldn't be written after its page ${loss.how === 'crashed' ? 'stopped' : 'moved to about:blank'}: ${String(e)}`);
    return { copy: null, notice: null, dirty: d.dirty(), late: null };
  });
  if (!d.hasTab()) return;
  const { copy, notice, dirty, late } = gone;
  if (loop) {
    d.warn(`the tab's page was lost twice within a minute (${loss.how}); it isn't loaded again`);
    const settled = late ? await late : { copy, notice, lost: gone.lost === true };
    d.loopBox({ dirty, copy: settled.copy, lost: settled.lost === true, notice: settled.notice });
    return;
  }
  if (!d.reload(loss.how === 'moved' ? loss.home : null)) return;
  if (notice !== null) d.tell(notice);
  void late?.then((r) => {
    if (r.notice !== null && d.hasTab()) d.tell(r.notice);
  });
}
