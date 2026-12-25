// SPDX-License-Identifier: MIT
// How a new Drydock window first shows: maximized on the screen it opens on, as the owner asked, and shown only once
// it is, so it never flashes at its restore size first. The app keeps no window size between runs; the restore size
// is what the window goes back to when it is restored from maximized.

/**
 * index.html's --bg-app (test/theme.test.ts holds them equal): a window and each tab view start in it, so nothing white
 * shows under the strip before a design page draws.
 */
export const APP_BACKGROUND = '#222428';

/** The size a window goes back to when restored from maximized. */
export const WINDOW_RESTORE_SIZE = Object.freeze({ width: 1280, height: 800 });

/** The part of a BrowserWindow showMaximized uses. */
export interface ShowableWindow {
  once(event: 'ready-to-show', listener: () => void): unknown;
  maximize(): void;
  show(): void;
}

/**
 * Shows `win` (made with show: false) maximized once its page is ready to draw. Electron's maximize shows a hidden
 * window already maximized; show then gives it focus.
 */
export function showMaximized(win: ShowableWindow): void {
  win.once('ready-to-show', () => {
    win.maximize();
    win.show();
  });
}

/** The part of a BrowserWindow bringForward uses. */
export interface ForwardableWindow {
  isMinimized(): boolean;
  restore(): void;
  focus(): void;
}

/** Brings `win` to the front, restoring it first if it is minimized, so a dialog raised for one of its tabs isn't left unseen. */
export function bringForward(win: ForwardableWindow): void {
  if (win.isMinimized()) win.restore();
  win.focus();
}
