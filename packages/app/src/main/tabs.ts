// SPDX-License-Identifier: MIT
// The design tabs' model: each window's tabs in strip order with one active tab, and the order windows were used in.
// No Electron here. The tab rules that may change after use live in this file: where a new tab goes, which tab is
// active after a close, cycling, and when the memory note shows. Only main changes the model; handlers only read it.
import { TEXT } from '../shared/text';

/** A tab's id: its view's webContents.id. Branded, so a window id never passes for one. */
export type TabId = number & { readonly __tab: true };
/** A window's id: its BrowserWindow.id. */
export type WinId = number & { readonly __win: true };
/** A raw webContents.id as a tab id; call it only where the id is made. */
export const asTab = (n: number): TabId => n as TabId;
/** A raw BrowserWindow.id as a window id; call it only where the id is made. */
export const asWin = (n: number): WinId => n as WinId;

/** Past this many tabs in a window, the new tab's status bar says each tab uses about a window's memory. */
export const MANY_TABS = 6;

/** The memory note for a window now holding `count` tabs: TEXT.tabs.many(count) past MANY_TABS, else null. */
export function manyTabsNote(count: number): string | null {
  return count > MANY_TABS ? TEXT.tabs.many(count) : null;
}

/** One window's strip. */
interface Strip {
  tabs: TabId[];
  active: TabId | null;
}

/** Every window's tabs in strip order with one active tab, and the order windows were last used in. */
export class TabModel {
  /** Windows in the order they were added. */
  private readonly strips = new Map<WinId, Strip>();
  private readonly owner = new Map<TabId, WinId>();
  /** Windows from least to most recently used. */
  private readonly used: WinId[] = [];
  private readonly listeners = new Set<(win: WinId) => void>();

  /** Adds an empty window and marks it used. */
  addWindow(win: WinId): void {
    if (this.strips.has(win)) throw new Error(`window ${win} is already in the tab model`);
    this.strips.set(win, { tabs: [], active: null });
    this.useWindow(win);
  }

  /** Drops the window and answers the tabs it held (main closes their views). Not told to onChange. */
  removeWindow(win: WinId): TabId[] {
    const strip = this.strips.get(win);
    if (!strip) return [];
    for (const tab of strip.tabs) this.owner.delete(tab);
    this.strips.delete(win);
    const at = this.used.indexOf(win);
    if (at >= 0) this.used.splice(at, 1);
    return [...strip.tabs];
  }

  /** Adds `tab` at the end of `win`'s strip; it becomes active unless activate is false (the first tab always is). */
  addTab(win: WinId, tab: TabId, o: { activate?: boolean } = {}): void {
    const strip = this.strips.get(win);
    if (!strip) throw new Error(`window ${win} is not in the tab model`);
    if (this.owner.has(tab)) throw new Error(`tab ${tab} is already in the tab model`);
    strip.tabs.push(tab);
    this.owner.set(tab, win);
    if (strip.active === null || o.activate !== false) strip.active = tab;
    this.changed(win);
  }

  /** Drops `tab`; the tab to its right becomes active if it was active, else the one to its left. Null for an unknown tab. */
  removeTab(tab: TabId): { win: WinId; active: TabId | null; empty: boolean } | null {
    const win = this.owner.get(tab);
    if (win === undefined) return null;
    const strip = this.strips.get(win)!;
    const at = strip.tabs.indexOf(tab);
    strip.tabs.splice(at, 1);
    this.owner.delete(tab);
    if (strip.active === tab) strip.active = strip.tabs[at] ?? strip.tabs[at - 1] ?? null;
    this.changed(win);
    return { win, active: strip.active, empty: strip.tabs.length === 0 };
  }

  /** Makes `tab` its window's active tab. False when unknown or already active. */
  activate(tab: TabId): boolean {
    const win = this.owner.get(tab);
    if (win === undefined) return false;
    const strip = this.strips.get(win)!;
    if (strip.active === tab) return false;
    strip.active = tab;
    this.changed(win);
    return true;
  }

  /** Moves `tab` to `index` in its strip (clamped). False when nothing moved. */
  move(tab: TabId, index: number): boolean {
    const win = this.owner.get(tab);
    if (win === undefined) return false;
    const { tabs } = this.strips.get(win)!;
    const from = tabs.indexOf(tab);
    const to = Math.max(0, Math.min(tabs.length - 1, Math.trunc(index)));
    if (to === from) return false;
    tabs.splice(from, 1);
    tabs.splice(to, 0, tab);
    this.changed(win);
    return true;
  }

  /** The tab `by` places along from the active one, wrapping; null with no tabs. Doesn't activate it. */
  step(win: WinId, by: 1 | -1): TabId | null {
    const strip = this.strips.get(win);
    if (!strip || strip.active === null) return null;
    const n = strip.tabs.length;
    return strip.tabs[(strip.tabs.indexOf(strip.active) + by + n) % n]!;
  }

  windowOf(tab: TabId): WinId | null {
    return this.owner.get(tab) ?? null;
  }

  /** A copy, so closing tabs while walking it skips none. */
  tabsOf(win: WinId): readonly TabId[] {
    return [...(this.strips.get(win)?.tabs ?? [])];
  }

  activeOf(win: WinId): TabId | null {
    return this.strips.get(win)?.active ?? null;
  }

  /** Every window, in the order they were added. */
  windows(): WinId[] {
    return [...this.strips.keys()];
  }

  /** Window `win` was used (focused, or brought forward for Claude): Claude's calls go there (claudeTarget). */
  useWindow(win: WinId): void {
    if (!this.strips.has(win)) return;
    const at = this.used.indexOf(win);
    if (at >= 0) this.used.splice(at, 1);
    this.used.push(win);
  }

  /** Every window, from the one used last to the one used longest ago: the order a quit asks them in. */
  windowsByUse(): WinId[] {
    return [...this.used].reverse();
  }

  get lastUsedWindow(): WinId | null {
    return this.used.at(-1) ?? null;
  }

  /**
   * Where Claude's calls go: the window used last and its active tab (null when it has none); null with no window. Never
   * an older window's tab: a call made while the window used last is empty works there or is refused.
   */
  claudeTarget(): { win: WinId; tab: TabId | null } | null {
    const win = this.lastUsedWindow;
    return win === null ? null : { win, tab: this.activeOf(win) };
  }

  /** Told after any change to a window's tabs, order or active tab. Answers the call that stops it. */
  onChange(fn: (win: WinId) => void): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }

  private changed(win: WinId): void {
    for (const fn of [...this.listeners]) fn(win);
  }
}
