// SPDX-License-Identifier: MIT
// A window with no tab (its empty pane under the strip): the actions main does there itself, and which keys reach them.
// With no design page to take the keys, the window's shell page holds them (TabWindows gives it the focus), and main
// takes New, Open and Preferences (and About, should the user give it a key) from it by the user's keymap, through keyForMain's rule (Ctrl, Alt, Cmd or a
// function key held). Every other key does nothing there.
//
// Prior art: VS Code's empty window (the window stays when its last editor closes; New, Open and the settings still
// work from its keys; commands that need an editor do nothing).
import type { ActionId, Binding } from '../shared/keys';
import { keyForMain } from './menu';
import type { WinId } from './tabs';

/** The actions main does itself for a window with no tab, and the only ones whose keys it takes there. */
export const EMPTY_WINDOW_ACTIONS = Object.freeze(['file.new', 'file.open', 'app.preferences', 'help.claudePane', 'help.checkUpdates', 'help.about'] as const satisfies readonly ActionId[]);

/** The empty window's action for a key press on its shell page, or null: keyForMain's rule, with EMPTY_WINDOW_ACTIONS. */
export function emptyWindowKey(input: Parameters<typeof keyForMain>[0], platform: NodeJS.Platform, keymap: readonly Binding[]): ActionId | null {
  return keyForMain(input, platform, keymap, EMPTY_WINDOW_ACTIONS);
}

/** What windowAction does its actions with. */
export interface EmptyWindowDeps {
  /** A new tab at the end of `win`'s strip holding a new design, shown at once (TabWindows.openTab). */
  openTab(win: WinId, file: null): unknown;
  /** File › Open for a window with no tab (Handlers.openDialogIn). */
  openDialogIn(win: WinId): Promise<void>;
  /** The Preferences window. */
  preferences(): void;
  /** Help › About Drydock: the About window. */
  about(): void;
  /** The Claude pane of window `win`. */
  claudePane?(win: WinId): void;
  /** Help › Check for Updates…. */
  checkUpdates?(): void;
  /** File › Open in New Window for a window with no tab (Handlers.openInNewWindowDialogIn). */
  openInNewWindowIn(win: WinId): Promise<void>;
}

/**
 * Does `a` for window `win` when it is one of EMPTY_WINDOW_ACTIONS: New makes a tab, Open shows the open dialog over the
 * window and opens the pick in a tab, Preferences and About open. Open in New Window too (from the menu only: it has no key):
 * its dialog over the window, starting in its project folder, and the new window on that project. True when it was one.
 */
export function windowAction(d: EmptyWindowDeps, win: WinId, a: ActionId): boolean {
  if (a === 'file.new') d.openTab(win, null);
  else if (a === 'file.open') void d.openDialogIn(win).catch((e: unknown) => console.warn(`the open dialog failed for window ${win}: ${String(e)}`));
  else if (a === 'app.preferences') d.preferences();
  else if (a === 'help.about') d.about();
  else if (a === 'help.claudePane') d.claudePane?.(win);
  else if (a === 'help.checkUpdates') d.checkUpdates?.();
  else if (a === 'file.openInNewWindow') void d.openInNewWindowIn(win).catch((e: unknown) => console.warn(`Open in New Window failed for window ${win}: ${String(e)}`));
  else return false;
  return true;
}
