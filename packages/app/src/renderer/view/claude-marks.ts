// SPDX-License-Identifier: MIT
// The rule for Claude's marks, without the DOM: after a change by Claude, the parts it added or changed that are drawn
// are marked in the view and what it said goes to the status bar; the user's next action clears the marks. It never
// touches the selection, which it doesn't hold.
import type * as api from '@drydock-soh/core/api';

export interface MarkTarget {
  show(ids: readonly number[]): void;
  status(text: string): void;
  /** Whether part `id` is drawn in the view (a removed part, or one with no mesh, is not). */
  drawn(id: number): boolean;
}

export class ClaudeMarks {
  private marked = false;

  constructor(private readonly o: MarkTarget) {}

  /** A step landed. Claude's marks its parts; the user's clears them. */
  change(e: api.ChangeEvent, by: 'user' | 'claude', said?: string): void {
    if (by !== 'claude') {
      this.userActed();
      return;
    }
    const ids: number[] = [];
    for (const id of [...(e.added ?? []), ...(e.changed ?? [])]) if (!ids.includes(id) && this.o.drawn(id)) ids.push(id);
    this.marked = true;
    this.o.show(ids);
    if (said) this.o.status(said);
  }

  /** A pointer press in the view, a key the view handles, a selection change or a hand edit. */
  userActed(): void {
    if (!this.marked) return;
    this.marked = false;
    this.o.show([]);
  }
}
