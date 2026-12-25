// SPDX-License-Identifier: MIT
// Where a design the user (or Claude) opens goes: the one place the opening rule lives, so a change after use is made
// here. No Electron here. The hand's opens (File › Open, the project list, the recovered list's Open) and Claude's go
// through it.
//
// Prior art: browsers and VS Code add a tab for New and Open, and show an editor already open rather than opening the
// file twice. No tab is ever reused for another design, so nothing the user sees is replaced without a word.
import type { TabId } from './tabs';

export type OpenTarget = { kind: 'here' } | { kind: 'newTab' } | { kind: 'switch'; tab: TabId };

/**
 * Where a design opened from tab `from` (null: a window with no tab) goes: the tab that has `path` open or is opening it
 * (any window), which is `here` when that is `from` itself (its own file again: the page's own question decides, as
 * today); else a new tab in from's window. A null path (New) is always a new tab.
 */
export function openTarget(o: { from: TabId | null; path: string | null; holder: TabId | null }): OpenTarget {
  if (o.path !== null && o.holder !== null) return o.holder === o.from ? { kind: 'here' } : { kind: 'switch', tab: o.holder };
  return { kind: 'newTab' };
}
