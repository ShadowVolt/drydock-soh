// SPDX-License-Identifier: MIT
// Which steps of the design's history were made since Play began. Tune's Undo and Redo go no further than those: what lies before is walls and
// rooms, which the running ship doesn't show, so nobody would see them go.
import type { How } from '@drydock-soh/core-rs';

export class PlaySteps {
  /** Steps made since then that are in the design; under 0 where Claude took back older ones. */
  private made = 0;
  /** Steps taken back since then that a redo brings back. */
  private taken = 0;
  /** The same before the last step, for one that goes as if it had never been made (a drag put back). */
  private before = 0;

  /** Each change, by its record's `how`; null: steps were missed, and none is known to be Play's anymore. */
  take(how: How | null): void {
    switch (how) {
      case 'step':
        this.before = this.taken;
        this.made++;
        this.taken = 0;
        return;
      case 'takenBack':
        this.made--;
        this.taken = this.before;
        return;
      case 'undo':
        this.made--;
        this.taken++;
        return;
      case 'redo':
        this.made++;
        this.taken--;
        return;
      case null:
        this.made = this.taken = this.before = 0;
        return;
      case 'amend': // the last step, made again
      case 'settled':
      case 'inPlace':
        return;
    }
  }

  can(which: 'undo' | 'redo'): boolean {
    return (which === 'undo' ? this.made : this.taken) > 0;
  }
}
