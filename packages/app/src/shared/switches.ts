// SPDX-License-Identifier: MIT
// The parts of the guide and the release (GUIDE-AND-RELEASE.md), all on. While a switch is off, the app is as it was
// before that part: no menu row, no key, no line in F1 or F3, no page, no file, no listener. The file goes once the
// three have been tested.
import type { ActionId } from './keys';

export interface Switches {
  /** The guide panel at the side of the design page, and the usage log. */
  readonly guide: boolean;
  /** The pane at the bottom of a window that runs the user's own Claude Code. */
  readonly claudePane: boolean;
  /** Looking for a newer Drydock and installing it. */
  readonly updates: boolean;
}

export const SWITCHES: Switches = Object.freeze({ guide: true, claudePane: true, updates: true });

const BEHIND: Readonly<Partial<Record<ActionId, keyof Switches>>> = { 'help.buildGuide': 'guide', 'help.claudePane': 'claudePane', 'help.checkUpdates': 'updates' };

/** Whether action `a` is there at all. */
export function actionOn(a: ActionId): boolean {
  const s = BEHIND[a];
  return s === undefined || SWITCHES[s];
}
