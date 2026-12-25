// SPDX-License-Identifier: MIT
// The tab model: each window's tabs in strip order with one active tab, and the window used last (main/tabs.ts).
import { describe, expect, it } from 'vitest';
import { asTab, asWin, MANY_TABS, manyTabsNote, TabModel, type TabId, type WinId } from '../src/main/tabs';
import { TEXT } from '../src/shared/text';

const W1 = asWin(1);
const W2 = asWin(2);
const t = (n: number): TabId => asTab(n);
const ids = (tabs: readonly TabId[]): number[] => tabs.map(Number);

/** A model with window 1 holding `tabs` in order, the last one active. */
function oneWindow(...tabs: number[]): TabModel {
  const m = new TabModel();
  m.addWindow(W1);
  for (const n of tabs) m.addTab(W1, t(n));
  return m;
}

describe('TabModel', () => {
  it('tabs go to the end of the strip and the new one is active; the first tab is active even when asked not to be', () => {
    const m = new TabModel();
    m.addWindow(W1);
    m.addTab(W1, t(10), { activate: false });
    expect(m.activeOf(W1)).toBe(10);
    m.addTab(W1, t(11));
    m.addTab(W1, t(12));
    expect(ids(m.tabsOf(W1))).toEqual([10, 11, 12]);
    expect(m.activeOf(W1)).toBe(12);
    m.addTab(W1, t(13), { activate: false });
    expect(ids(m.tabsOf(W1))).toEqual([10, 11, 12, 13]);
    expect(m.activeOf(W1)).toBe(12);
    expect(m.windowOf(t(13))).toBe(W1);
  });

  it('closing the active tab activates its right neighbour, else its left; the last one leaves the window empty', () => {
    const m = oneWindow(10, 11, 12);
    m.activate(t(11));
    expect(m.removeTab(t(11))).toEqual({ win: W1, active: 12, empty: false });
    expect(m.removeTab(t(12))).toEqual({ win: W1, active: 10, empty: false });
    expect(m.removeTab(t(10))).toEqual({ win: W1, active: null, empty: true });
    expect(m.activeOf(W1)).toBeNull();
    expect(m.tabsOf(W1)).toEqual([]);
    expect(m.windowOf(t(10))).toBeNull();
    expect(m.removeTab(t(10))).toBeNull();
  });

  it('closing a tab that is not active keeps the active one', () => {
    const m = oneWindow(10, 11, 12);
    expect(m.removeTab(t(10))).toEqual({ win: W1, active: 12, empty: false });
    expect(ids(m.tabsOf(W1))).toEqual([11, 12]);
    expect(m.activeOf(W1)).toBe(12);
  });

  it('step wraps both ways and does not activate', () => {
    const m = oneWindow(10, 11, 12);
    expect(m.step(W1, 1)).toBe(10);
    expect(m.step(W1, -1)).toBe(11);
    expect(m.activeOf(W1)).toBe(12);
    const one = oneWindow(10);
    expect(one.step(W1, 1)).toBe(10);
    expect(one.step(W1, -1)).toBe(10);
    const none = new TabModel();
    none.addWindow(W1);
    expect(none.step(W1, 1)).toBeNull();
    expect(none.step(W2, 1)).toBeNull();
  });

  it('move reorders within the strip and clamps the index', () => {
    const m = oneWindow(10, 11, 12);
    expect(m.move(t(10), 2)).toBe(true);
    expect(ids(m.tabsOf(W1))).toEqual([11, 12, 10]);
    expect(m.move(t(10), 99)).toBe(false); // already last
    expect(m.move(t(12), -5)).toBe(true);
    expect(ids(m.tabsOf(W1))).toEqual([12, 11, 10]);
    expect(m.move(t(99), 0)).toBe(false);
    expect(m.activeOf(W1)).toBe(12); // moving changes no active tab
  });

  it('windowsByUse lists the windows from the one used last to the one used longest ago, for the quit questions', () => {
    const m = new TabModel();
    const W3 = asWin(3);
    expect(m.windowsByUse()).toEqual([]);
    m.addWindow(W1);
    m.addWindow(W2);
    m.addWindow(W3);
    m.useWindow(W1);
    expect(m.windowsByUse()).toEqual([W1, W3, W2]);
    m.useWindow(W2);
    expect(m.windowsByUse()).toEqual([W2, W1, W3]);
    m.removeWindow(W1);
    expect(m.windowsByUse()).toEqual([W2, W3]);
    // A copy: changing it changes nothing in the model.
    m.windowsByUse().pop();
    expect(m.windowsByUse()).toEqual([W2, W3]);
  });

  it("Claude's target is the window used last with its active tab, falling back to the window before when one closes", () => {
    const m = new TabModel();
    expect(m.claudeTarget()).toBeNull();
    expect(m.lastUsedWindow).toBeNull();
    m.addWindow(W1);
    m.addTab(W1, t(10));
    m.addWindow(W2);
    m.addTab(W2, t(20));
    expect(m.lastUsedWindow).toBe(W2); // adding a window marks it used
    expect(m.claudeTarget()).toEqual({ win: W2, tab: 20 });
    m.useWindow(W1);
    expect(m.lastUsedWindow).toBe(W1);
    expect(m.claudeTarget()).toEqual({ win: W1, tab: 10 });
    m.useWindow(asWin(3)); // not a window: ignored
    expect(m.lastUsedWindow).toBe(W1);
    m.addTab(W2, t(21)); // activating in another window doesn't move the target
    expect(m.claudeTarget()).toEqual({ win: W1, tab: 10 });
    expect(m.windows()).toEqual([W1, W2]); // add order, not use order
    expect(ids(m.removeWindow(W1))).toEqual([10]);
    expect(m.windowOf(t(10))).toBeNull();
    expect(m.lastUsedWindow).toBe(W2);
    expect(m.claudeTarget()).toEqual({ win: W2, tab: 21 });
    expect(m.windows()).toEqual([W2]);
    expect(m.removeWindow(W1)).toEqual([]);
  });

  it("claudeTarget is the window used last with its active tab, and its tab is null when that window is empty, even with tabs elsewhere", () => {
    const m = new TabModel();
    m.addWindow(W1);
    m.addTab(W1, t(10));
    m.addWindow(W2); // used last, but empty
    expect(m.lastUsedWindow).toBe(W2);
    expect(m.claudeTarget()).toEqual({ win: W2, tab: null });
    // Its last tab closed: still that window, still no tab; never window 1's.
    m.addTab(W2, t(20));
    expect(m.claudeTarget()).toEqual({ win: W2, tab: 20 });
    m.removeTab(t(20));
    expect(m.claudeTarget()).toEqual({ win: W2, tab: null });
    m.useWindow(W1);
    expect(m.claudeTarget()).toEqual({ win: W1, tab: 10 });
  });

  it('a window id and a tab id with the same number stay apart', () => {
    const m = new TabModel();
    m.addWindow(W1);
    m.addTab(W1, t(2));
    m.addWindow(W2);
    m.addTab(W2, t(1));
    expect(m.windowOf(t(1))).toBe(W2);
    expect(m.windowOf(t(2))).toBe(W1);
    expect(ids(m.tabsOf(W1))).toEqual([2]);
  });

  it('adding a tab to an unknown window, or a tab twice, is refused', () => {
    const m = oneWindow(10);
    expect(() => m.addTab(W2, t(20))).toThrow();
    expect(() => m.addTab(W1, t(10))).toThrow();
    m.addWindow(W2);
    expect(() => m.addTab(W2, t(10))).toThrow();
  });

  it('onChange names the window after add, remove, activate and move, and not for a no-op', () => {
    const m = new TabModel();
    const told: WinId[] = [];
    const off = m.onChange((w) => told.push(w));
    m.addWindow(W1);
    m.addWindow(W2);
    m.useWindow(W1);
    expect(told).toEqual([]); // no window's tabs changed yet
    m.addTab(W1, t(10));
    m.addTab(W1, t(11));
    m.addTab(W2, t(20));
    expect(told).toEqual([W1, W1, W2]);
    told.length = 0;
    expect(m.activate(t(10))).toBe(true);
    expect(m.move(t(10), 1)).toBe(true);
    m.removeTab(t(11));
    expect(told).toEqual([W1, W1, W1]);
    told.length = 0;
    expect(m.activate(t(10))).toBe(false); // already active
    expect(m.activate(t(99))).toBe(false); // unknown
    expect(m.move(t(10), 5)).toBe(false); // already last (its only place)
    expect(m.removeTab(t(99))).toBeNull();
    expect(told).toEqual([]);
    off();
    m.addTab(W1, t(12));
    expect(told).toEqual([]);
  });
});

describe('the memory note', () => {
  it('the memory note comes past six tabs and not at six', () => {
    expect(MANY_TABS).toBe(6);
    expect(manyTabsNote(6)).toBeNull();
    expect(manyTabsNote(1)).toBeNull();
    expect(manyTabsNote(7)).toBe(TEXT.tabs.many(7));
  });
});
