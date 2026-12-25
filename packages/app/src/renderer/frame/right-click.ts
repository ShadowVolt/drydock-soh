// SPDX-License-Identifier: MIT
// One right click in the view opens one menu. A running tool has the click first (ToolPointer.menu). Then the first owner that has
// something of its own under the pointer gives the whole menu (a room, on Interior). With none, it is the Object or Mesh menu, on
// every tab. Whoever has entries for what is picked adds them at the end of that one, so nobody opens a second menu.
import type { MenuChoice } from '../model/edit-menus';

type Px = readonly [number, number];

/** An entry that runs by itself, with what was typed in its field where it has one. */
export type AddedEntry = MenuChoice & { run(px: Px, typed?: string): void };

export interface RightClickSource {
  /** The whole menu, when what lies under `px` is this owner's; null leaves the click to the next. */
  own?(px: Px): { readonly title: string; readonly entries: readonly AddedEntry[] } | null;
  /** Entries at the end of the Object or Mesh menu, for what is picked now; none: an empty list. */
  adds?(px: Px): readonly AddedEntry[];
}

const sources: RightClickSource[] = [];

/** `s` is asked at each right click from now on, the newest first. The answer takes it out. */
export function onRightClick(s: RightClickSource): () => void {
  sources.unshift(s);
  return () => {
    const i = sources.indexOf(s);
    if (i >= 0) sources.splice(i, 1);
  };
}

/** The menu of the first owner with something under `px`, or null. */
export function ownMenu(px: Px): { readonly title: string; readonly entries: readonly AddedEntry[] } | null {
  for (const s of sources) {
    const menu = s.own?.(px);
    if (menu) return menu;
  }
  return null;
}

/** What is added at the end of the Object or Mesh menu at `px`, a line drawn before each owner's first. */
export function addedEntries(px: Px): AddedEntry[] {
  return sources.flatMap((s) => (s.adds?.(px) ?? []).map((e, i) => (i === 0 ? { ...e, separator: true } : e)));
}
