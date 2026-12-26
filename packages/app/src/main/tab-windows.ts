// SPDX-License-Identifier: MIT
// The windows as shells and their tabs as views (shell-window.ts): which shell is which window, which view is which
// tab, which window has the focus, which tab each window shows, and the order a window and its tabs are made and taken
// down in. It is the one place that changes the tab model (tabs.ts); the handlers only read it. Each change to a
// window's tabs is pushed to its strip page (shell.html, src/shell/strip.ts). A window may hold no tab: it opens with
// none when it has no file, and stays when its last tab closes, its shell page then showing the empty pane under the
// strip and holding the keys (main takes New, Open and Preferences from it: empty-window.ts).
//
// Prior art: Electron's WebContentsView docs (setVisible, a view taken off its window keeps its renderer until
// webContents.close()); browsers keep the keys with the shown tab after a click on their strip or a dialog, and show
// the tab to the right of a closed one, else the one to its left; VS Code keeps a window open on its start pane when
// its last editor closes, and the keys must not go to nothing then.
import type { BrowserWindow, WebContents, WebContentsView } from 'electron';
import { CHANNELS, type PageReady } from '../shared/ipc';
import { SHELL_CHANNELS, type KeptCopy, type RecentFile, type StripState } from '../shared/tab-strip';
import { TEXT } from '../shared/text';
import type { WelcomeState } from '../shared/report';
import type { DocWorkers } from './doc-workers';
import type { Handlers, NewWindow } from './ipc-handlers';
import type { UpdateStatus } from '../shared/update';
import { keysBackFromStrip, layoutViews, makeShellWindow, makeTabView, paneHeightIn, STRIP_HEIGHT, type DockedPane } from './shell-window';
import { asTab, asWin, manyTabsNote, type TabId, type TabModel, type WinId } from './tabs';
import { bringForward, showMaximized } from './window-show';

export interface TabWindowsDeps {
  tabs: TabModel;
  h: Handlers;
  docs: DocWorkers;
  files: { shellPage: string; shellPreload: string | null; tabPage: string; tabPreload: string; icon: string };
  /** Each tab view's webContents as it is made: main.ts adds its crash and key listeners. */
  wireTab(tab: TabId, wc: WebContents, win: WinId): void;
  /** Each shell as it is made, after TabWindows' own listeners: main.ts adds its focus, close and crash listeners. */
  wireWindow(win: WinId, shell: BrowserWindow): void;
  /**
   * A tab is going, alone or with its window: main's own per-tab state (recovery keeper, Claude's waiting calls,
   * downloads) is dropped, before its workers stop and the handlers and the model forget it.
   */
  dropTab(tab: TabId): void;
  /** The strip's tooltips, with the keys of the user's keymap as it is now. */
  tips(): StripState['tips'];
  /** Window `win` shows tab `tab` now: main sets the window's title and the menu from it. */
  shown(win: WinId, tab: TabId): void;
  /** Window `win` shows the empty pane now (no tab): main sets the app's name as its title and rebuilds the menu. */
  shownEmpty(win: WinId): void;
  /** The empty pane's recent files. */
  recent(): RecentFile[];
  /** A design's path as a tab's tooltip shows it: the home folder as ~ (recent-files.ts shownFolder). */
  shownPath(path: string): string;
  /**
   * A question main asks shows over window `win` (question-overlay.ts): it is put back on top when `raise` (a view was
   * just added under the strip), and given the keys. True when one shows there: nothing in the window takes the keys
   * from it while it asks, as with the native box.
   */
  keysToQuestion?(win: WinId, raise?: boolean): boolean;
  /** The first run's welcome as window `win` shows it now, or null (welcome.ts). Asked at every draw of its strip. */
  welcome?(win: WinId, empty: boolean): WelcomeState | null;
  /** The copies kept of designs never saved, for window `win`'s start page, as last read from disk. */
  kept?(win: WinId): KeptCopy[];
  /** Whether there is a sample ship to open. */
  sample?(): boolean;
  /** The Claude pane while it shows in window `win` (claude-pane.ts); null, or left out, with none. */
  pane?(win: WinId): DockedPane | null;
  /** Gives the pane the keys when it had them last (ClaudePanes.takeKeys): true when it took them. */
  keysToPane?(win: WinId): boolean;
  /** A tab's page of window `win` took the keys (ClaudePanes.tabHasKeys). */
  tabHasKeys?(win: WinId): void;
  /** Whether the shown tab of window `win` plays its ship, which takes the strip's room too; left out, none does. */
  plays?(win: WinId): boolean;
  /** What the strip says of a newer version, or null for nothing. */
  update?(): UpdateStatus | null;
  /** The app's version string, shown cleanly on the Start / Welcome screen. */
  version?(): string;
}

export class TabWindows {
  private readonly shells = new Map<WinId, BrowserWindow>();
  private readonly views = new Map<TabId, WebContentsView>();
  private focused: WinId | null = null;
  /** What each window's strip was sent last, so an unchanged state isn't sent again. */
  private readonly pushed = new Map<WinId, string>();
  /** Each window's empty pane notice (the start notice), until a tab opens there. */
  private readonly notices = new Map<WinId, string>();
  /** The tabs where Claude waits for the user (a link approval), with how many asks wait there. */
  private readonly waiting = new Map<TabId, number>();
  /** Each tab's start, settled by its page's first pageReady, or failed when the tab goes first. */
  private readonly starts = new Map<TabId, { promise: Promise<PageReady>; done(r: PageReady): void; fail(e: Error): void }>();

  constructor(private readonly d: TabWindowsDeps) {
    // Every change to a window's tabs, order or active tab shows in its strip.
    d.tabs.onChange((win) => this.pushStrip(win));
  }

  /**
   * A shell with one tab holding o.file, or with no tab and the empty pane when o.file is null; answers the window id.
   * The model and the handlers know the window (and its tab) before the page loads.
   */
  openWindow(o: NewWindow): WinId {
    const { files } = this.d;
    const shell = makeShellWindow({ icon: files.icon, page: files.shellPage, preload: files.shellPreload });
    const win = asWin(shell.id);
    this.d.tabs.addWindow(win);
    this.d.h.addWindow(win, o);
    let tab: TabId | null = null;
    try {
      // A tab whose workers can't start leaves nothing half made: no tab, no window.
      if (o.file !== null) tab = this.addTab(win, shell, o.file);
    } catch (e) {
      this.d.h.removeWindow(win);
      this.d.tabs.removeWindow(win);
      shell.destroy();
      throw e;
    }
    this.shells.set(win, shell);

    // The window with the focus, for the menu: a shell's page or a tab's taking it, or the window's own focus event.
    // A window with no tab gives its shell page the keys as it comes forward (refocus leaves a background one alone).
    shell.on('focus', () => {
      this.focusedOn(win);
      if (this.d.tabs.activeOf(win) === null) this.refocus(win);
    });
    shell.webContents.on('focus', () => this.focusedOn(win));
    // The strip page never keeps the keys: a click on it that makes no strip call gives them back too.
    keysBackFromStrip(shell.webContents, () => {
      if (!shell.isDestroyed()) this.refocus(win);
    });
    shell.on('blur', () => {
      if (this.focused === win) this.focused = null;
    });
    // Views don't follow their window: each size change lays them out again.
    const layout = (): void => this.layout(win);
    shell.on('resize', layout);
    shell.on('maximize', layout);
    shell.on('unmaximize', layout);
    shell.on('restore', layout);
    shell.on('enter-full-screen', layout);
    shell.on('leave-full-screen', layout);
    shell.on('show', layout);
    shell.on('closed', () => this.closed(win));
    // The strip page, loaded or loaded again after it stopped, draws the window's tabs; if it took the keys as it
    // loaded, they go back to the shown tab. With no tab it takes them back whatever it had: the keys main takes there
    // reach it only through its focus.
    shell.webContents.on('did-finish-load', () => {
      this.pushed.delete(win);
      this.pushStrip(win);
      if (!shell.isDestroyed() && (shell.webContents.isFocused() || this.d.tabs.activeOf(win) === null)) this.refocus(win);
    });

    this.d.wireWindow(win, shell);
    if (tab !== null) this.activate(tab);
    else this.showEmpty(win);
    showMaximized(shell);
    return win;
  }

  /** A new tab at the end of `win`'s strip, holding `file`, shown at once; answers its id. Its status bar gets the memory note past MANY_TABS. */
  openTab(win: WinId, file: string | null): TabId {
    const shell = this.shellOf(win);
    if (!shell) throw new Error(`window ${win} has no shell`);
    const tab = this.addTab(win, shell, file);
    this.activate(tab);
    const note = manyTabsNote(this.d.tabs.tabsOf(win).length);
    const wc = this.contentsOf(tab);
    // Once its page has loaded: it listens from its start, so the note isn't lost.
    if (note !== null && wc) wc.once('did-finish-load', () => !wc.isDestroyed() && wc.send(CHANNELS.status, note));
    return tab;
  }

  /**
   * Shows `tab`: its view on, its window's other views off, each page told whether it is shown (a hidden view still
   * draws otherwise), the keys given to it, and main told (the title and the menu). The strip follows the model.
   */
  activate(tab: TabId): void {
    const win = this.d.tabs.windowOf(tab);
    const view = this.views.get(tab);
    if (win === null || !view || !this.shellOf(win)) return;
    // Shown whatever the model says: after a close the model has already made this tab the active one.
    this.d.tabs.activate(tab);
    for (const t of this.d.tabs.tabsOf(win)) {
      const v = this.views.get(t);
      if (!v) continue;
      v.setVisible(t === tab);
      if (!v.webContents.isDestroyed()) v.webContents.send(CHANNELS.shown, t === tab);
    }
    if (!view.webContents.isDestroyed()) view.webContents.focus();
    this.d.shown(win, tab);
  }

  /**
   * What tab `tab`'s page opened as it started, once it says (pageReady). Fails when the tab closes first, or is no tab.
   * A page loaded again after a crash doesn't change the answer.
   */
  ready(tab: TabId): Promise<PageReady> {
    return this.starts.get(tab)?.promise ?? Promise.reject(new Error(`tab ${tab} is not open`));
  }

  /** Tab `tab`'s page started (CHANNELS.pageReady, checked by main): ready(tab) answers with it. */
  pageReady(tab: TabId, r: PageReady): void {
    this.starts.get(tab)?.done(r);
  }

  /** Moves `tab` to `index` in its strip (a drag on the strip). */
  move(tab: TabId, index: number): void {
    this.d.tabs.move(tab, index);
  }

  /**
   * Closes `tab` as Ctrl+W does: an unsaved tab is shown and asked about first (h.closeTabAttempt). On a close the tab
   * is taken down, and the tab the model names is shown (or the one that was shown before the question); after the last
   * tab the window stays, on its empty pane. A close of a tab already gone does nothing.
   */
  async closeTab(tab: TabId): Promise<'closed' | 'kept'> {
    const win = this.d.tabs.windowOf(tab);
    if (win === null || !this.views.has(tab)) return 'closed';
    // The question shows over the design it names.
    const before = this.d.tabs.activeOf(win);
    const shownForQuestion = !this.d.h.mayCloseTabNow(tab) && before !== tab;
    if (shownForQuestion) this.activate(tab);
    if ((await this.d.h.closeTabAttempt(tab)) === 'keep') return 'kept';
    // Its window may have closed while the question showed.
    if (!this.views.has(tab)) return 'closed';
    const shell = this.shellOf(win);
    const left = this.takeDown(tab, shell);
    if (left === null) return 'closed';
    if (left.empty) {
      this.showEmpty(win);
      return 'closed';
    }
    const next = shownForQuestion && before !== null && this.views.has(before) ? before : left.active;
    if (next !== null) this.activate(next);
    return 'closed';
  }

  /**
   * Sends window `win`'s strip its state: the tabs in order with their names and dots, the active one, the empty pane
   * when there is no tab, the tooltips.
   */
  pushStrip(win: WinId): void {
    const shell = this.shellOf(win);
    // One sent while the strip page loads is lost; its did-finish-load sends the state again.
    if (!shell || shell.webContents.isDestroyed()) return;
    const ids = this.d.tabs.tabsOf(win);
    const welcome = this.d.welcome?.(win, ids.length === 0) ?? null;
    const pane = this.d.pane?.(win) ?? null;
    const update = this.d.update?.() ?? null;
    const kept = ids.length === 0 ? (this.d.kept?.(win) ?? []) : [];
    const sample = ids.length === 0 && (this.d.sample?.() ?? false);
    const state: StripState = {
      tabs: ids.map((t) => {
        const doc = this.d.h.documentOf(t);
        return { id: t, name: doc?.name ?? TEXT.document.untitled, path: doc?.path ? this.d.shownPath(doc.path) : null, dirty: doc?.dirty ?? false, waiting: this.waiting.has(t) };
      }),
      active: this.d.tabs.activeOf(win),
      empty: ids.length === 0 ? { notice: this.notices.get(win) ?? null, recent: this.d.recent(), ...(welcome ? { welcome } : {}), ...(kept.length > 0 ? { kept } : {}), ...(sample ? { sample } : {}), ...(this.d.version ? { version: this.d.version() } : {}) } : null,
      tips: this.d.tips(),
      ...(pane ? { pane: paneHeightIn(shell.getContentBounds().height, pane.height) } : {}),
      ...(update ? { update } : {}),
    };
    const json = JSON.stringify(state);
    if (this.pushed.get(win) === json) return;
    this.pushed.set(win, json);
    shell.webContents.send(SHELL_CHANNELS.strip, state);
  }

  /**
   * Claude starts (`on`) or stops waiting for the user in `tab`: the strip shows a dot on the tab while any ask waits
   * there. The tab isn't switched to. A tab that has gone is forgotten.
   */
  setWaiting(tab: TabId, on: boolean): void {
    const n = (this.waiting.get(tab) ?? 0) + (on ? 1 : -1);
    if (n > 0 && this.views.has(tab)) this.waiting.set(tab, n);
    else this.waiting.delete(tab);
    const win = this.d.tabs.windowOf(tab);
    if (win !== null) this.pushStrip(win);
  }

  /** The empty pane's notice line in window `win` (null takes it off); it goes once a tab opens there. */
  setNotice(win: WinId, text: string | null): void {
    if (text === null) this.notices.delete(win);
    else this.notices.set(win, text);
    this.pushStrip(win);
  }

  /** Lays window `win` out: its tabs under the strip, the Claude pane at its bottom. After each size change, and as the pane shows, hides or grows. */
  layout(win: WinId): void {
    const shell = this.shellOf(win);
    if (!shell) return;
    const pane = this.d.pane?.(win) ?? null;
    layoutViews(shell, this.viewsOf(win), pane, this.d.plays?.(win) ? 0 : STRIP_HEIGHT);
    // The empty pane keeps clear of it.
    if (this.d.pane) this.pushStrip(win);
  }

  /** The Claude pane's view on window `win`, over its tabs and under a question; removePane takes it off. */
  addPane(win: WinId, view: WebContentsView): void {
    this.shellOf(win)?.contentView.addChildView(view);
    this.d.keysToQuestion?.(win, true);
  }

  removePane(win: WinId, view: WebContentsView): void {
    this.shellOf(win)?.contentView.removeChildView(view);
  }

  /** The Claude pane of window `win` took the keys: its window has the focus, for the menu and for Claude's calls. */
  paneHasKeys(win: WinId): void {
    this.focusedOn(win);
  }

  /** Every window's strip again: after a settings change (the tooltips' keys). */
  pushAllStrips(): void {
    for (const win of this.shells.keys()) this.pushStrip(win);
  }

  viewOf(tab: TabId): WebContentsView | null {
    return this.views.get(tab) ?? null;
  }

  contentsOf(tab: TabId | null): WebContents | null {
    const wc = tab === null ? null : this.views.get(tab)?.webContents;
    return wc && !wc.isDestroyed() ? wc : null;
  }

  shellOf(win: WinId | null): BrowserWindow | null {
    const shell = win === null ? null : this.shells.get(win);
    return shell && !shell.isDestroyed() ? shell : null;
  }

  /** The shell of the window holding `tab`, for dialogs and the crash box. */
  shellOfTab(tab: TabId): BrowserWindow | null {
    return this.shellOf(this.d.tabs.windowOf(tab));
  }

  /** The tab whose view's webContents is `wc`, or null (a shell's page, the Preferences window). */
  tabOfContents(wc: WebContents): TabId | null {
    const tab = asTab(wc.id);
    return this.views.get(tab)?.webContents === wc ? tab : null;
  }

  /** The window whose shell's page is `wc`, or null. */
  winOfShell(wc: WebContents): WinId | null {
    for (const [win, shell] of this.shells) if (!shell.isDestroyed() && shell.webContents === wc) return win;
    return null;
  }

  /** Shows the tab, restores and focuses its window, gives its webContents the focus, and marks the window used. */
  focusTab(tab: TabId): void {
    const win = this.d.tabs.windowOf(tab);
    const shell = this.shellOf(win);
    const view = this.views.get(tab);
    if (win === null || !shell || !view) return;
    this.activate(tab);
    if (shell.isMinimized()) shell.restore();
    shell.focus();
    if (!view.webContents.isDestroyed()) view.webContents.focus();
    this.d.tabs.useWindow(win);
  }

  /** Shows the tab and brings its window forward (restored if minimized) for a dialog raised on its behalf; the window used last stays. */
  showForDialog(tab: TabId): void {
    this.activate(tab);
    const shell = this.shellOf(this.d.tabs.windowOf(tab));
    if (shell && !shell.isDestroyed()) bringForward(shell);
  }

  /**
   * Gives the active tab of `win` the focus (the "keys follow the shown tab" rule); in a window with no tab, its shell
   * page, so the keys main takes there (empty-window.ts) don't go to nothing, once the window is in front. While a
   * question shows over the window, it gets them instead.
   */
  refocus(win: WinId): void {
    if (this.d.keysToQuestion?.(win)) return;
    if (this.d.keysToPane && this.shellOf(win)?.isFocused() && this.d.keysToPane(win)) return;
    const active = this.d.tabs.activeOf(win);
    const shell = active === null ? this.shellOf(win) : null;
    // A window with no tab in the background stays there: on Windows a page's focus() brings its window forward, which
    // would also make it the window used last, where Claude's calls go. It takes the keys as it comes forward.
    if (shell && !shell.isFocused()) return;
    const wc = active === null ? (shell && !shell.webContents.isDestroyed() ? shell.webContents : null) : this.contentsOf(active);
    if (wc && !wc.isFocused()) wc.focus();
  }

  /** The window with the focus, from the views' and shells' webContents focus events and the windows' blur (always; see Task 1). */
  focusedWindow(): WinId | null {
    return this.focused !== null && this.shellOf(this.focused) ? this.focused : null;
  }

  /** Window `win` took the focus: the menu follows it, and Claude's calls go to its active tab (the window used last). */
  private focusedOn(win: WinId): void {
    this.focused = win;
    this.d.tabs.useWindow(win);
    // A question up there keeps the keys: a tab's page or the strip taking them hands them straight back.
    this.d.keysToQuestion?.(win);
  }

  /** Window `win` has no tab: its strip shows the empty pane, its shell page takes the keys, and main is told. */
  private showEmpty(win: WinId): void {
    this.pushStrip(win);
    this.refocus(win);
    this.d.shownEmpty(win);
  }

  /**
   * A tab at the end of `win`'s strip, made active in the model: workers first (a worker that can't start leaves
   * nothing half made), then the model and the handlers, then the view under the strip and its page. The empty pane's
   * notice goes: it was said.
   */
  private addTab(win: WinId, shell: BrowserWindow, file: string | null): TabId {
    const { files } = this.d;
    const view = makeTabView(files.tabPreload);
    const tab = asTab(view.webContents.id);
    try {
      this.d.docs.add(tab);
    } catch (e) {
      view.webContents.close();
      throw e;
    }
    this.notices.delete(win);
    this.d.tabs.addTab(win, tab);
    this.d.h.addTab(tab, win, file);
    this.views.set(tab, view);
    let done!: (r: PageReady) => void;
    let fail!: (e: Error) => void;
    const promise = new Promise<PageReady>((resolve, reject) => {
      done = resolve;
      fail = reject;
    });
    // A tab closed before anyone asks fails a promise no one waits on: not an error of the app's.
    promise.catch(() => undefined);
    this.starts.set(tab, { promise, done, fail });
    shell.contentView.addChildView(view);
    layoutViews(shell, [view], this.d.pane?.(win) ?? null);
    // A question up over the window stays on top of the new tab.
    this.d.keysToQuestion?.(win, true);
    view.webContents.on('focus', () => {
      this.d.tabHasKeys?.(win);
      this.focusedOn(win);
    });
    // A page that loads (or loads again after it stopped) hears whether its tab is shown: one sent while it loaded is lost.
    view.webContents.on('did-finish-load', () => {
      if (!view.webContents.isDestroyed()) view.webContents.send(CHANNELS.shown, this.d.tabs.activeOf(win) === tab);
    });
    this.d.wireTab(tab, view.webContents, win);
    void view.webContents.loadFile(files.tabPage);
    return tab;
  }

  /** The views of `win`'s tabs. */
  private viewsOf(win: WinId): WebContentsView[] {
    return this.d.tabs.tabsOf(win).flatMap((t) => this.views.get(t) ?? []);
  }

  /**
   * Takes `tab` down: main's state for it, then its workers (each step on its own, so one that throws leaves the rest
   * done), the handlers' and the model's part, and its view off the window with its renderer closed (a view off its
   * window keeps it otherwise). Answers what the model says is left in the window.
   */
  private takeDown(tab: TabId, shell: BrowserWindow | null): ReturnType<TabModel['removeTab']> {
    const view = this.views.get(tab);
    let left: ReturnType<TabModel['removeTab']> = null;
    try {
      try {
        this.d.dropTab(tab);
      } finally {
        this.d.docs.remove(tab);
      }
    } finally {
      this.d.h.removeTab(tab);
      left = this.d.tabs.removeTab(tab);
      this.views.delete(tab);
      this.waiting.delete(tab);
      this.starts.get(tab)?.fail(new Error(`tab ${tab} closed before its page started`));
      this.starts.delete(tab);
      if (view && shell) shell.contentView.removeChildView(view);
      if (view && !view.webContents.isDestroyed()) view.webContents.close();
    }
    return left;
  }

  /** The window closed: each tab is taken down (as a window's was), then the window's own state. */
  private closed(win: WinId): void {
    for (const tab of this.d.tabs.tabsOf(win)) this.takeDown(tab, null);
    this.d.h.removeWindow(win);
    this.d.tabs.removeWindow(win);
    this.shells.delete(win);
    this.pushed.delete(win);
    this.notices.delete(win);
    if (this.focused === win) this.focused = null;
  }
}
