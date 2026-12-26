// SPDX-License-Identifier: MIT
// What the design tab strip (shell.html, src/shell/strip.ts) and main share: the strip's state as main pushes it (with
// the empty pane under it when the window has no tab), the shell page's only calls (window.drydockShell,
// preload/shell-preload.ts) and their channels, and where a dragged tab lands. Types, names and two pure rules;
// nothing else runs here.

import type { RecoveredPlace } from './ipc';
import type { WelcomeCall, WelcomeState } from './report';
import type { UpdateCall, UpdateStatus } from './update';

/**
 * One tab as the strip draws it. Ids cross to the shell page as plain numbers; main turns them back into TabId only
 * after checking they are tabs of that shell's window.
 */
export interface StripTab {
  id: number;
  /** The design's name, as its title shows it. */
  name: string;
  /** The design's file, for the tooltip, with the home folder shown as ~; null for a design never saved. */
  path: string | null;
  dirty: boolean;
  /** Claude waits for the user in this tab (a link approval). */
  waiting: boolean;
}

/**
 * A design file the empty pane lists to open again: its name, its full path (what a click sends main, to look it up in
 * main's own list), its folder (shown dimmed) and its tooltip, both with the home folder shown as ~.
 */
export interface RecentFile {
  name: string;
  path: string;
  folder: string;
  tip: string;
}

/**
 * A copy kept of a design never saved, which no window holds: its file name and where it is (what a click sends main,
 * to look it up in its own list), the design's name, and when it was written (ms; null when that can't be read).
 */
export interface KeptCopy {
  file: string;
  place: RecoveredPlace;
  name: string;
  savedAt: number | null;
}

/** Whether `then` falls on the same day as `now` (both ms, in this PC's time): a copy of today is named by its time alone. */
export function sameDay(then: number, now: number): boolean {
  return new Date(then).toDateString() === new Date(now).toDateString();
}

/** The start page a window with no tab shows under its strip: the recent files, and what else there is to say. */
export interface EmptyPane {
  notice: string | null;
  recent: RecentFile[];
  /** The first run's welcome: the settings to set once, shown where the recent files stand afterwards. */
  welcome?: WelcomeState;
  /** Left out when no copy is kept. */
  kept?: KeptCopy[];
  /** The sample ship is there to open; left out when this build has none. */
  sample?: true;
  /** The running app version shown under the start page tagline. */
  version?: string;
}

/**
 * A window's strip: its tabs in order, the active one, the empty pane (set exactly when the window has no tab), and the
 * tooltips with the user's keys in them. `close` is the shown tab's close button (it names Close Tab's key),
 * `closeOther` every other tab's (no key: the key closes the shown tab); `newDesign` and `open` are the empty pane's
 * buttons.
 */
export interface StripState {
  tabs: StripTab[];
  active: number | null;
  empty: EmptyPane | null;
  tips: { add: string; close: string; closeOther: string; unsaved: string; waiting: string; newDesign: string; open: string };
  /** The Claude pane's height while it shows, which the empty pane keeps clear of. */
  pane?: number;
  /** A newer version to tell of; left out when there is nothing to say. */
  update?: UpdateStatus;
}

/** A tab's close button tooltip: the key is named only on the shown tab, the one Close Tab's key closes. */
export function closeTip(tips: StripState['tips'], shown: boolean): string {
  return shown ? tips.close : tips.closeOther;
}

/** The shell page's only way to main (window.drydockShell). */
export interface ShellBridge {
  /** Each state main pushes: at load, on every change to the window's tabs, and after a rebinding. */
  onStrip(fn: (s: StripState) => void): () => void;
  /** Shows tab `tab`. */
  activate(tab: number): void;
  /** Closes tab `tab`, asking first about unsaved changes. */
  close(tab: number): void;
  /** Moves tab `tab` to `index` in the strip. */
  move(tab: number, index: number): void;
  /** The strip's +: runs File › New for this window, a new design in a new tab. */
  add(): void;
  /** The empty pane's New Design: a new design in a tab of this window. */
  newDesign(): void;
  /** The empty pane's Open: the open dialog over this window, the pick in a tab of it. */
  open(): void;
  /** Opens one of the empty pane's recent files, by its path; main opens only a path its own list holds. */
  openRecent(path: string): void;
  /** The start page's settings of the first run, its guide, keys and Claude buttons. */
  welcome(call: WelcomeCall): void;
  /** Opens a kept copy as an unsaved design; main opens only one its own list has. */
  openKept(file: string, place: RecoveredPlace): void;
  /** Deletes a kept copy, after main has asked. */
  discardKept(file: string, place: RecoveredPlace): void;
  /** Opens the sample ship as a new design of its own. */
  openSample(): void;
  /** A click on what the strip says of a newer version. */
  update(call: UpdateCall): void;
}

/** The shell page's channels. Main answers them only from a shell's main frame, and only for that shell's window and its tabs. */
export const SHELL_CHANNELS = Object.freeze({
  // main to the strip
  strip: 'drydock-shell:strip',
  // the strip to main
  activate: 'drydock-shell:activate',
  close: 'drydock-shell:close',
  move: 'drydock-shell:move',
  add: 'drydock-shell:add',
  newDesign: 'drydock-shell:new-design',
  open: 'drydock-shell:open',
  openRecent: 'drydock-shell:open-recent',
  welcome: 'drydock-shell:welcome',
  openKept: 'drydock-shell:open-kept',
  discardKept: 'drydock-shell:discard-kept',
  openSample: 'drydock-shell:open-sample',
  update: 'drydock-shell:update',
} as const);

/**
 * The index a dragged tab takes when dropped on the tab at `over`, before or `after` its middle; `from` its index now.
 * Indexes count the strip as it is after the dragged tab is taken out.
 */
export function dropIndex(from: number, over: number, after: boolean): number {
  const at = over + (after ? 1 : 0);
  return from < at ? at - 1 : at;
}
