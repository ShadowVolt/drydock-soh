// SPDX-License-Identifier: MIT
// What the app menu's Interior entries know of the tab: set by the workspace while it shows, read by view/context-menu.ts,
// which sends it to main with the state of the other menus.
import type { InteriorMenuState } from '../../shared/interior-menu';

let now: InteriorMenuState | null = null;
const listeners = new Set<() => void>();

/** The tab's state while it shows, else null. */
export function interiorMenu(): InteriorMenuState | null {
  return now;
}

/** Sets it, and tells who listens when it differs. */
export function setInteriorMenu(s: InteriorMenuState | null): void {
  if (JSON.stringify(s) === JSON.stringify(now)) return;
  now = s;
  for (const fn of [...listeners]) fn();
}

/** Calls `fn` after each change; answers what stops it. */
export function onInteriorMenu(fn: () => void): () => void {
  listeners.add(fn);
  return () => void listeners.delete(fn);
}
