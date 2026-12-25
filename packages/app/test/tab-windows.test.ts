// SPDX-License-Identifier: MIT
// TabWindows with Electron stood in for: a window may hold no tab. A window opened with no file starts on the empty
// pane, closing the last tab keeps the window and shows the pane, and the pane's window holds the keys (its shell page
// has the focus) so main's New, Open and Preferences keys reach main. The window lifecycle around it: a cancelled close
// question keeps the tab, a second close of the last tab does nothing more, and a crash loop never shows the pane over
// a live tab.
import { EventEmitter } from 'node:events';
import { tmpdir } from 'node:os';
import { join, sep } from 'node:path';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { shownFolder } from '../src/main/recent-files';

/** A webContents as TabWindows uses it: events, sends, the focus. */
class FakeContents extends EventEmitter {
  static next = 100;
  static focused: FakeContents | null = null;
  readonly id = FakeContents.next++;
  readonly sent: { channel: string; payload: unknown }[] = [];
  private destroyed = false;
  send(channel: string, payload?: unknown): void {
    this.sent.push({ channel, payload });
  }
  focus(): void {
    FakeContents.focused = this;
    this.emit('focus');
  }
  isFocused(): boolean {
    return FakeContents.focused === this;
  }
  isDestroyed(): boolean {
    return this.destroyed;
  }
  isCrashed(): boolean {
    return false;
  }
  isLoading(): boolean {
    return false;
  }
  async loadFile(): Promise<void> {}
  close(): void {
    this.destroyed = true;
    if (FakeContents.focused === this) FakeContents.focused = null;
  }
}

class FakeWindow extends EventEmitter {
  static next = 1;
  static all: FakeWindow[] = [];
  /** The window in front: a new window takes it, as a shown window does. */
  static front: FakeWindow | null = null;
  readonly id = FakeWindow.next++;
  readonly webContents = new FakeContents();
  readonly contentView = { children: [] as unknown[], addChildView: (v: unknown) => void this.contentView.children.push(v), removeChildView: (v: unknown) => void this.contentView.children.splice(this.contentView.children.indexOf(v), 1) };
  closes = 0;
  private destroyed = false;
  constructor() {
    super();
    FakeWindow.all.push(this);
    FakeWindow.front = this;
  }
  async loadFile(): Promise<void> {}
  isDestroyed(): boolean {
    return this.destroyed;
  }
  getContentBounds(): { x: number; y: number; width: number; height: number } {
    return { x: 0, y: 0, width: 1280, height: 800 };
  }
  isMinimized(): boolean {
    return false;
  }
  restore(): void {}
  isFocused(): boolean {
    return FakeWindow.front === this;
  }
  /** The user brings the window forward: it is in front, and says so. */
  focus(): void {
    FakeWindow.front = this;
    this.emit('focus');
  }
  setTitle(): void {}
  close(): void {
    this.closes += 1;
    this.destroy();
  }
  destroy(): void {
    if (this.destroyed) return;
    this.destroyed = true;
    if (FakeWindow.front === this) FakeWindow.front = null;
    this.emit('closed');
  }
}

class FakeView {
  readonly webContents = new FakeContents();
  visible = true;
  setVisible(v: boolean): void {
    this.visible = v;
  }
  setBounds(): void {}
  setBackgroundColor(): void {}
}

vi.mock('electron', () => ({ BrowserWindow: FakeWindow, WebContentsView: FakeView }));

const { TabWindows } = await import('../src/main/tab-windows');
const { TabModel } = await import('../src/main/tabs');
const { SHELL_CHANNELS } = await import('../src/shared/tab-strip');
const { windowAction } = await import('../src/main/empty-window');
type TabId = import('../src/main/tabs').TabId;
type WinId = import('../src/main/tabs').WinId;
type StripState = import('../src/shared/tab-strip').StripState;
type TabWindowsDeps = import('../src/main/tab-windows').TabWindowsDeps;

const TIPS: StripState['tips'] = { add: 'a', close: 'c', closeOther: 'o', unsaved: 'u', waiting: 'w', newDesign: 'n', open: 'p' };

describe('TabWindows: a window may hold no tab', () => {
  let tabs: InstanceType<typeof TabModel>;
  let shownEmpty: WinId[];
  let removed: TabId[];
  /** What h.addWindow was given for each window. */
  let addedWindows: unknown[];
  /** What the tab's close question answers ('keep' for Cancel), and whether a tab asks at all. */
  let answer: 'close' | 'keep';
  let dirty: boolean;
  let tw: InstanceType<typeof TabWindows>;
  /** Each tab's document as the handlers hold it (none: no document yet). */
  let docs: Map<TabId, { name: string; path: string | null; dirty: boolean }>;
  /** The home folder the strip's tooltips show as ~. */
  const home = join(tmpdir(), 'drydock-home');
  /** A question over a window (main's QuestionOverlays): the window it is over, its page, and the raises asked for. */
  let question: { over: WinId | null; page: FakeContents; raised: number };

  beforeEach(() => {
    docs = new Map();
    FakeWindow.all = [];
    FakeWindow.front = null;
    FakeContents.focused = null;
    tabs = new TabModel();
    shownEmpty = [];
    removed = [];
    addedWindows = [];
    answer = 'close';
    dirty = false;
    question = { over: null, page: new FakeContents(), raised: 0 };
    const h = {
      addWindow: (_w: WinId, o: unknown) => void addedWindows.push(o),
      removeWindow: () => undefined,
      addTab: () => undefined,
      removeTab: (t: TabId) => void removed.push(t),
      documentOf: (t: TabId) => docs.get(t) ?? null,
      mayCloseTabNow: () => !dirty,
      closeTabAttempt: async () => (dirty ? answer : 'close'),
    };
    const deps: TabWindowsDeps = {
      tabs,
      h: h as unknown as TabWindowsDeps['h'],
      docs: { add: () => undefined, remove: () => undefined } as unknown as TabWindowsDeps['docs'],
      files: { shellPage: 'shell.html', shellPreload: null, tabPage: 'index.html', tabPreload: 'preload.cjs', icon: 'icon.png' },
      wireTab: () => undefined,
      wireWindow: () => undefined,
      dropTab: () => undefined,
      tips: () => TIPS,
      shown: () => undefined,
      shownEmpty: (win) => void shownEmpty.push(win),
      recent: () => [],
      shownPath: (p: string) => shownFolder(p, home, process.platform),
      keysToQuestion: (win, raise) => {
        if (question.over !== win) return false;
        if (raise) question.raised += 1;
        question.page.focus();
        return true;
      },
    };
    tw = new TabWindows(deps);
  });

  const shellOf = (win: WinId): FakeWindow => FakeWindow.all.find((w) => w.id === win)!;
  /** The strip state window `win`'s page was sent last. */
  const lastStrip = (win: WinId): StripState => {
    const s = shellOf(win).webContents.sent.filter((m) => m.channel === SHELL_CHANNELS.strip).at(-1);
    if (!s) throw new Error(`window ${win}'s strip was sent nothing`);
    return s.payload as StripState;
  };
  /** Window `win`'s strip page has loaded: TabWindows sends it the state. */
  const loaded = (win: WinId): void => void shellOf(win).webContents.emit('did-finish-load');

  it('openWindow with no file makes a window with no tab; its strip state has empty set and no tabs', () => {
    const win = tw.openWindow({ file: null, from: null });
    expect(tabs.windows()).toEqual([win]);
    expect(tabs.tabsOf(win)).toEqual([]);
    expect(FakeWindow.all).toHaveLength(1);
    expect(lastStrip(win)).toMatchObject({ tabs: [], active: null, empty: { notice: null, recent: [] } });
    expect(shownEmpty).toEqual([win]);
    // The pane's window holds the keys: its shell page has the focus, so main sees New, Open and Preferences.
    expect(shellOf(win).webContents.isFocused()).toBe(true);
    // A window with a file starts on its tab, with no pane.
    const other = tw.openWindow({ file: '/ships/A.SoH', from: null });
    loaded(other);
    expect(tabs.tabsOf(other)).toHaveLength(1);
    expect(lastStrip(other).empty).toBeNull();
    expect(shownEmpty).toEqual([win]);
  });

  it("a tab's tooltip path shows the home folder as ~, so the account folder never shows on hover", () => {
    const win = tw.openWindow({ file: null, from: null });
    const inside = tw.openTab(win, null);
    const outside = tw.openTab(win, null);
    const untitled = tw.openTab(win, null);
    docs.set(inside, { name: 'A.SoH', path: join(home, 'Ships', 'A.SoH'), dirty: false });
    docs.set(outside, { name: 'B.SoH', path: join(tmpdir(), 'elsewhere', 'B.SoH'), dirty: false });
    docs.set(untitled, { name: 'Untitled', path: null, dirty: true });
    tw.pushStrip(win);
    expect(lastStrip(win).tabs.map((t) => t.path)).toEqual([join('~', 'Ships', 'A.SoH'), join(tmpdir(), 'elsewhere', 'B.SoH'), null]);
    expect(JSON.stringify(lastStrip(win))).not.toContain(JSON.stringify(home + sep).slice(1, -1));
  });

  it('closing the last tab keeps the window: its shell is not closed, the strip shows the empty pane, main is told shownEmpty', async () => {
    const win = tw.openWindow({ file: '/ships/A.SoH', from: null });
    const tab = tabs.activeOf(win)!;
    expect(await tw.closeTab(tab)).toBe('closed');
    expect(shellOf(win).closes).toBe(0);
    expect(shellOf(win).isDestroyed()).toBe(false);
    expect(tabs.windows()).toEqual([win]);
    expect(tabs.tabsOf(win)).toEqual([]);
    expect(removed).toEqual([tab]);
    expect(lastStrip(win)).toMatchObject({ tabs: [], active: null, empty: { notice: null, recent: [] } });
    expect(shownEmpty).toEqual([win]);
    expect(shellOf(win).webContents.isFocused()).toBe(true);
    // A tab opened there hides the pane again.
    tw.openTab(win, null);
    expect(lastStrip(win).empty).toBeNull();
  });

  it('closing the last tab whose question was cancelled keeps the tab', async () => {
    const win = tw.openWindow({ file: '/ships/A.SoH', from: null });
    loaded(win);
    const tab = tabs.activeOf(win)!;
    dirty = true;
    answer = 'keep';
    expect(await tw.closeTab(tab)).toBe('kept');
    expect(tabs.tabsOf(win)).toEqual([tab]);
    expect(shellOf(win).closes).toBe(0);
    expect(lastStrip(win).empty ?? null).toBeNull();
    expect(shownEmpty).toEqual([]);
  });

  it('Ctrl+W (closeTab on nothing) in an empty window does nothing, and a second close of the last tab while the first is taking it down does nothing more', async () => {
    const empty = tw.openWindow({ file: null, from: null });
    const sentBefore = shellOf(empty).webContents.sent.length;
    // No tab of any window: nothing to close.
    expect(await tw.closeTab(999 as TabId)).toBe('closed');
    expect(shellOf(empty).closes).toBe(0);
    expect(shellOf(empty).webContents.sent.length).toBe(sentBefore);

    const win = tw.openWindow({ file: '/ships/A.SoH', from: null });
    const tab = tabs.activeOf(win)!;
    const [a, b] = await Promise.all([tw.closeTab(tab), tw.closeTab(tab)]);
    expect([a, b]).toEqual(['closed', 'closed']);
    expect(removed).toEqual([tab]);
    expect(shellOf(win).closes).toBe(0);
    expect(shownEmpty).toEqual([empty, win]);
  });

  it('a crash loop on the last tab (its page not reloaded) leaves the tab and its box: the strip shows the tab, not the empty pane', () => {
    const win = tw.openWindow({ file: '/ships/A.SoH', from: null });
    loaded(win);
    const tab = tabs.activeOf(win)!;
    // main.ts's crash flow doesn't reload the page in a loop; TabWindows hears nothing and keeps the tab.
    tw.contentsOf(tab)!.emit('render-process-gone', {}, { reason: 'crashed' });
    expect(tabs.tabsOf(win)).toEqual([tab]);
    expect(lastStrip(win).tabs.map((t) => t.id)).toEqual([tab]);
    expect(lastStrip(win).empty ?? null).toBeNull();
    expect(shellOf(win).closes).toBe(0);
  });

  it('while a question shows over a window, the keys stay with it there, a new tab keeps it on top, and other windows go on', () => {
    const win = tw.openWindow({ file: '/ships/A.SoH', from: null });
    const other = tw.openWindow({ file: '/ships/B.SoH', from: null });
    const tab = tabs.activeOf(win)!;
    question.over = win;
    question.page.focus();
    // refocus (after a dialog, the strip's calls, the window's focus) gives the question the keys, not the tab.
    tw.refocus(win);
    expect(question.page.isFocused()).toBe(true);
    // A tab's page or the strip taking the focus there: back to the question.
    tw.contentsOf(tab)!.focus();
    expect(question.page.isFocused()).toBe(true);
    shellOf(win).webContents.focus();
    expect(question.page.isFocused()).toBe(true);
    // A tab opened there (Claude's open_design) goes under the question, which keeps the keys.
    const added = tw.openTab(win, null);
    expect(question.raised).toBe(1);
    expect(question.page.isFocused()).toBe(true);
    expect(tabs.activeOf(win)).toBe(added);
    // Another window is not blocked.
    tw.refocus(other);
    expect(tw.contentsOf(tabs.activeOf(other))!.isFocused()).toBe(true);
    // The question answered: refocus gives the shown tab the keys again.
    question.over = null;
    tw.refocus(win);
    expect(tw.contentsOf(added)!.isFocused()).toBe(true);
  });

  it('refocus in a window with no tab gives its shell page the keys', async () => {
    const win = tw.openWindow({ file: '/ships/A.SoH', from: null });
    await tw.closeTab(tabs.activeOf(win)!);
    // A dialog over the window took the focus; it goes back to the shell page, as a tab's goes back to its page.
    FakeContents.focused = null;
    tw.refocus(win);
    expect(shellOf(win).webContents.isFocused()).toBe(true);
  });

  it('a background window whose last tab closes stays in the background and is not the window used last; brought forward, its shell page takes the keys', async () => {
    const w1 = tw.openWindow({ file: '/ships/A.SoH', from: null });
    const w2 = tw.openWindow({ file: '/ships/B.SoH', from: null });
    // The user is in window 2: in front, used last, its tab holding the keys.
    shellOf(w2).focus();
    expect(tabs.lastUsedWindow).toBe(w2);
    // Window 1's tab closes from its strip without the window coming forward.
    await tw.closeTab(tabs.activeOf(w1)!);
    expect(tabs.tabsOf(w1)).toEqual([]);
    expect(lastStrip(w1).empty).not.toBeNull();
    expect(FakeWindow.front).toBe(shellOf(w2));
    expect(shellOf(w1).webContents.isFocused()).toBe(false);
    expect(tabs.lastUsedWindow).toBe(w2);
    // The user brings window 1 forward: it is used last, and its shell page holds the keys.
    shellOf(w1).focus();
    expect(tabs.lastUsedWindow).toBe(w1);
    expect(shellOf(w1).webContents.isFocused()).toBe(true);
  });

  it("a window opened from a window with no tab hands that window to the handlers, so its project carries over", () => {
    tw.openWindow({ file: '/ships/A.SoH', from: null, fromWin: 7 as WinId });
    expect(addedWindows).toEqual([{ file: '/ships/A.SoH', from: null, fromWin: 7 }]);
  });

  it('the shell page of a window with no tab, loaded again after it stopped, takes the keys back whether or not it had them', () => {
    const win = tw.openWindow({ file: null, from: null });
    // The page stopped and reloads without the focus.
    FakeContents.focused = null;
    loaded(win);
    expect(shellOf(win).webContents.isFocused()).toBe(true);
    // With a tab, a reload that didn't take the keys leaves them where they are.
    const tab = tw.openTab(win, null);
    FakeContents.focused = null;
    loaded(win);
    expect(shellOf(win).webContents.isFocused()).toBe(false);
    expect(tw.contentsOf(tab)!.isFocused()).toBe(false);
  });

  it('setNotice shows the start notice in the empty pane; a tab opened in the window drops it', () => {
    const win = tw.openWindow({ file: null, from: null });
    tw.setNotice(win, 'kept copies');
    expect(lastStrip(win).empty).toEqual({ notice: 'kept copies', recent: [] });
    const tab = tw.openTab(win, null);
    expect(lastStrip(win).empty).toBeNull();
    return tw.closeTab(tab).then(() => expect(lastStrip(win).empty).toEqual({ notice: null, recent: [] }));
  });

  it('windowAction: New adds a tab, Open shows the dialog over the window, Preferences and About open; nothing else is taken', async () => {
    const win = tw.openWindow({ file: null, from: null });
    const dialogs: WinId[] = [];
    let prefs = 0;
    let about = 0;
    const newWindows: WinId[] = [];
    const d = {
      openTab: (w: WinId, f: null) => tw.openTab(w, f),
      openDialogIn: async (w: WinId) => void dialogs.push(w),
      preferences: () => void prefs++,
      about: () => void about++,
      openInNewWindowIn: async (w: WinId) => void newWindows.push(w),
    };
    expect(windowAction(d, win, 'file.new')).toBe(true);
    expect(tabs.tabsOf(win)).toHaveLength(1);
    expect(windowAction(d, win, 'file.open')).toBe(true);
    expect(dialogs).toEqual([win]);
    expect(windowAction(d, win, 'app.preferences')).toBe(true);
    expect(prefs).toBe(1);
    expect(windowAction(d, win, 'help.about')).toBe(true);
    expect(about).toBe(1);
    // Open in New Window (the menu's; it has no key) goes to its own path for this window.
    expect(windowAction(d, win, 'file.openInNewWindow')).toBe(true);
    expect(newWindows).toEqual([win]);
    for (const a of ['file.close', 'file.save', 'tab.next', 'help.keys', 'edit.undo'] as const) expect(windowAction(d, win, a)).toBe(false);
    expect(tabs.tabsOf(win)).toHaveLength(1);
  });
});
