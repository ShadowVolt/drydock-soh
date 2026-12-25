// SPDX-License-Identifier: MIT
// The app-wide navigation guard (main.ts web-contents-created): no page of the app navigates away from itself or opens
// a window of its own. Main's own loads (loadFile, loadURL, reload) are not navigations a page asks for, so they pass.
//
// Every move a page asks for is stopped at will-navigate, but one: Electron 45 emits neither will-navigate nor
// will-frame-navigate for a move to about:blank (their docs: "Emitted when a user or the page wants to start
// navigation"; Chromium commits about:blank without a network request, so the navigation throttles behind both events
// never run). Checked by hand on 45.3.4 (Surface A Task 0): only did-start-navigation fires, and calling stop() from it,
// at once or on the next tick, ends the main process; on the next turn the move has already committed. So the move
// can't be refused: it is undone instead. When a page's main frame lands on about:blank, the guard loads the page it
// was on again, as the About window did on its own before; a design tab's page goes through its own reload (onBlank).
//
// Prior art: Electron's security checklist (13, "Disable or limit navigation"; 14, "Disable or limit creation of new
// windows").

/** What the guard needs of a webContents. */
export interface GuardedContents {
  on(event: 'will-navigate', fn: (e: { preventDefault(): void }) => void): unknown;
  on(event: 'did-navigate', fn: (e: unknown, url: string) => void): unknown;
  setWindowOpenHandler(fn: () => { action: 'deny' }): void;
  loadURL(url: string): Promise<void>;
  isDestroyed(): boolean;
}

/** The pages that reload themselves their own way after a move to about:blank (onBlank), in place of the plain reload. */
const blankHandlers = new WeakMap<object, (home: string) => void>();

/**
 * Gives `contents` its own way back from about:blank: a design tab's page is reloaded as a crashed one is
 * (page-lost.ts), since main and its worker still hold the design and the page must reopen the file the tab has now.
 * `back` gets the page's last app URL: the about:blank entry is the current one by then, so a reload() would load it.
 * The About, Preferences, strip and question pages keep the plain reload.
 */
export function onBlank(contents: object, back: (home: string) => void): void {
  blankHandlers.set(contents, back);
}

/** Whether `url` is about:blank (with or without a query or fragment). */
export function isBlank(url: string): boolean {
  return /^about:blank(?:[?#]|$)/i.test(url);
}

/**
 * Guards `contents`: every move its page asks for is stopped, and every window it opens is denied. A move to
 * about:blank, which can't be stopped (see above), is undone: the last page it showed is loaded again. `log` hears it.
 */
export function guardNavigation(contents: GuardedContents, log: (message: string) => void = () => undefined): void {
  contents.on('will-navigate', (e) => e.preventDefault());
  contents.setWindowOpenHandler(() => ({ action: 'deny' }));
  // The page the contents shows: the last main-frame URL it committed that isn't about:blank. did-navigate is the main
  // frame's alone (did-frame-navigate has the subframes'); a move within the page (a #fragment) is did-navigate-in-page.
  let home: string | null = null;
  contents.on('did-navigate', (_e, url) => {
    if (!isBlank(url)) {
      home = url;
      return;
    }
    if (home === null || contents.isDestroyed()) return;
    const own = blankHandlers.get(contents);
    if (own) {
      log(`a design page moved itself to about:blank from ${home}; its tab handles it (page-lost.ts)`);
      own(home);
      return;
    }
    log(`a page moved itself to about:blank; ${home} is loaded again`);
    contents.loadURL(home).catch((e: unknown) => log(`${home} couldn't be loaded again: ${e instanceof Error ? e.message : String(e)}`));
  });
}
