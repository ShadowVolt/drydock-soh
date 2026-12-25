// SPDX-License-Identifier: MIT
// Edit › Undo History: a floating list at the pointer of the design's undo steps, oldest first after "Original", Claude's
// marked, the one the design is at now marked as current. Choosing another undoes or redoes every step between, one
// request at a time, so each is its own step event and the document, Claude's history and the page's copy stay in step.
// The list is the worker's (DocumentHost.history), which knows who made each step.
//
// Edits the tab asked for and has not made yet come first, as they do for Ctrl+Z (`beforeUndo`): the list waits for them, so
// it has them, and one asked for while it is open is made before the jump, which then finds the list out of date.
//
// A jump refuses while a move, turn, resize or extrude runs (it never cuts into one), and when a step came after the
// list opened. The adjust-last panel closes on the first undo, as it does on Ctrl+Z. Should a step come in while the
// jump runs (Claude's, or another by hand), the jump stops where it is and says so.
//
// Prior art: Blender's Edit › Undo History, which lists the steps with the current one marked and loads the chosen one.
import type { HistoryAnswer } from '../../shared/doc-protocol';
import { TEXT } from '../../shared/text';
import type { ActionRegistry } from '../actions/registry';
import type { MenuChoice } from '../model/edit-menus';
import type { DocumentHost } from '../worker-host';
import { FloatingMenu } from './floating-menu';

type Px = readonly [number, number];
export type HistoryMove = { undo: number } | { redo: number };

/** The undos (back) or redos (on) that go from `at` steps in to `target` steps in. */
export function stepsTo(at: number, target: number): HistoryMove {
  return target <= at ? { undo: at - target } : { redo: target - at };
}

/** The list's entries: "Original" then each step, Claude's with "(Claude)" after it; entry `i` is `i` steps in. */
export function historyChoices(list: HistoryAnswer): MenuChoice[] {
  const labels = [TEXT.history.original, ...list.steps.map((s) => (s.by === 'claude' ? TEXT.history.byClaude(s.label) : s.label))];
  return labels.map((label, i) => ({ id: String(i), label, enabled: true, ...(i === list.at ? { current: true } : {}) }));
}

/**
 * Undoes or redoes `move`'s steps on `host`, one request at a time. 'busy' when a move, turn or resize started before
 * the next one; 'changed' when a step not of this jump came in (Claude's, a hand one) or nothing was left to undo or
 * redo; in both cases it stops where it is.
 */
export async function jumpBy(host: Pick<DocumentHost, 'undo' | 'redo' | 'onChange'>, move: HistoryMove, busy: () => boolean): Promise<'done' | 'busy' | 'changed'> {
  const back = 'undo' in move;
  const n = back ? move.undo : move.redo;
  let waiting = false;
  let seen = 0;
  let foreign = false;
  // Each request's own step event comes before its reply; any other change is not this jump's.
  const off = host.onChange((_e, by) => {
    if (by === 'claude' || !waiting || seen > 0) foreign = true;
    else seen++;
  });
  try {
    for (let i = 0; i < n; i++) {
      if (foreign) return 'changed';
      if (busy()) return 'busy';
      waiting = true;
      seen = 0;
      const change = await (back ? host.undo() : host.redo());
      waiting = false;
      if (foreign || change === null) return 'changed';
    }
    return 'done';
  } finally {
    off();
  }
}

export interface HistoryListDeps {
  host(): DocumentHost;
  /** The element the list opens in (the view). */
  parent(): HTMLElement;
  /** Where the list opens: `at` when given (a menu's place), else the pointer or the view's middle. */
  place(at?: Px): Px;
  /** A move, turn, resize or extrude is running. */
  busy(): boolean;
  status(text: string): void;
  /** Resolves once the edits the tab asked for and has not made are made (Workspace.beforeUndo). */
  beforeUndo?(): Promise<void>;
}

export class HistoryList {
  /** A jump is running: a choice made meanwhile (in the list opened again) is dropped. */
  private jumping = false;

  /** `menu`: the floating menu it shows in (a test's stand-in). */
  constructor(
    private readonly d: HistoryListDeps,
    private readonly menu: Pick<FloatingMenu, 'show'> = new FloatingMenu(),
  ) {}

  /** Asks the worker for the history and shows it at `at` (else the pointer). */
  async show(at?: Px): Promise<void> {
    const host = this.d.host();
    await this.d.beforeUndo?.();
    const list = await host.history();
    if (list === null) {
      this.d.status(TEXT.history.lost);
      return;
    }
    if (this.d.host() !== host) return; // another design was opened meanwhile
    const mark = host.mark;
    this.menu.show(this.d.parent(), this.d.place(at), TEXT.history.title, historyChoices(list), (c) => {
      this.choose(host, mark, list.at, Number(c.id)).catch((err: unknown) => this.d.status(err instanceof Error ? err.message : String(err)));
    }, { scroll: true });
  }

  /** Jumps from `at` to `target` steps in, if the design is still the one listed and nothing is running. */
  private async choose(host: DocumentHost, mark: string, at: number, target: number): Promise<void> {
    if (this.d.host() !== host || this.jumping) return;
    if (this.d.busy()) {
      this.d.status(TEXT.history.busy);
      return;
    }
    this.jumping = true;
    let r: Awaited<ReturnType<typeof jumpBy>>;
    try {
      await this.d.beforeUndo?.();
      if (this.d.host() !== host) return; // another design was opened meanwhile
      if (host.mark !== mark) {
        this.d.status(TEXT.history.outOfDate);
        return;
      }
      r = await jumpBy(host, stepsTo(at, target), () => this.d.busy());
    } finally {
      this.jumping = false;
    }
    if (r === 'busy') this.d.status(TEXT.history.busy);
    else if (r === 'changed') this.d.status(TEXT.history.stopped);
  }
}

/** Registers Edit › Undo History: grayed with the reason when the design has nothing to undo or redo. */
export function registerHistoryList(r: ActionRegistry, list: Pick<HistoryList, 'show'>, host: () => Pick<DocumentHost, 'undoLabel' | 'redoLabel'>): () => void {
  return r.register('history.list', {
    available: () => {
      const h = host();
      return h.undoLabel !== null || h.redoLabel !== null ? true : TEXT.history.empty;
    },
    run: (at) => list.show(at),
  });
}
