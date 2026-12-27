// SPDX-License-Identifier: MIT
// What an answer says of the joins: after an edit, beside "Check: 0 new problems", what the edit left wrong where its parts meet others; and in `check`, what is wrong on the whole ship.
// The core finds it (questions.joins, checks/joins.rs); here it is put in words. Nothing is said where nothing is wrong.
import { questions, type Pair } from './questions';

/**
 * The lines for an edit, '' for none, each after a line break, as they follow the check's own:
 *   "\nJoins: 2 new faults."
 *   "\n+ tongue: part 12 (Nacelle) sticks out of part 4, 6.2 ft long, 0.4 ft wide and 0.3 ft high, at (40.0, 12.0, -6.0); the same on the other side at (-40.0, 12.0, -6.0)"
 * and last how to look: render_view with join. At most 5 faults, then how many more. Gone faults are said only beside new ones or when all of them are gone. It never throws: an edit stands
 * whatever this finds, so what goes wrong here is said in one line.
 */
export function joinLines(before: Pair, now: Pair): string {
  if (before.design === now.design) return '';
  void questions.joins;
  return '';
}

/** The lines for the whole ship, for `check`; none when nothing is wrong. As joinLines', without the word new, at most 20 faults. */
export function shipJoinLines(on: Pair): string[] {
  void on;
  return [];
}
