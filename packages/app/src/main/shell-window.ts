// SPDX-License-Identifier: MIT
// A Drydock window as a shell: a BrowserWindow whose own page is the design tab strip (shell.html), with each tab's
// design page in a WebContentsView laid out under the strip. Views don't follow their window on their own, so main
// lays them out again on every resize (layoutViews). A tab view gets the design page's webPreferences exactly; the
// shell page gets the same three settings and its own preload (shell-preload.ts, the strip's calls only).
//
// Prior art: Electron's WebContentsView docs (contentView.addChildView, setBounds on each resize, webContents.close()
// after a view is taken off); browsers' tab strips, a fixed band over the page.
import { BrowserWindow, WebContentsView, type BrowserWindowConstructorOptions, type WebContentsViewConstructorOptions } from 'electron';
import { TEXT } from '../shared/text';
import { APP_BACKGROUND, WINDOW_RESTORE_SIZE } from './window-show';
import { TEST_HOOKS_ARG } from '../shared/ipc';
import { PANE_HEIGHTS } from '../shared/claude-pane';

/** The design tab strip's height, DIP (the look brief's tab strip). */
export const STRIP_HEIGHT = 30;

/** How high the Claude pane is in a content area `height` high when `wanted` was asked for: the design keeps PANE_HEIGHTS.designKeeps where there is room for both. `strip`: the height the design tabs take. */
export function paneHeightIn(height: number, wanted: number, strip = STRIP_HEIGHT): number {
  const room = Math.max(0, height - strip);
  return Math.min(room, Math.max(Math.min(wanted, room - PANE_HEIGHTS.designKeeps), PANE_HEIGHTS.least));
}

/** Where every tab view sits in a window whose content area is `content`: under the strip and over a pane `pane` high, never negative. `strip` is 0 while the shown tab plays: its view covers the design tabs. */
export function tabBounds(content: { width: number; height: number }, pane = 0, strip = STRIP_HEIGHT): { x: number; y: number; width: number; height: number } {
  return { x: 0, y: strip, width: Math.max(0, content.width), height: Math.max(0, content.height - strip - pane) };
}

/**
 * The shell's options: today's window (title, icon, WINDOW_RESTORE_SIZE, shown once ready) on the app's background,
 * isolated and sandboxed with no Node, its own preload or none.
 */
export function shellWindowOptions(o: { icon: string; preload: string | null }): BrowserWindowConstructorOptions {
  return {
    title: TEXT.app.name,
    icon: o.icon,
    ...WINDOW_RESTORE_SIZE,
    show: false, // shown maximized once ready (showMaximized)
    backgroundColor: APP_BACKGROUND,
    webPreferences: { ...(o.preload === null ? {} : { preload: o.preload }), contextIsolation: true, sandbox: true, nodeIntegration: false },
  };
}

/**
 * A tab view's options: the design page's webPreferences exactly. With DRYDOCK_TEST_HOOKS=1 in main's environment (the
 * smoke's parity cases), the page is also given `--drydock-test-hooks`, which makes it set window.drydockTest
 * (renderer/test-hooks.ts); any other value, or none, gives the page nothing more.
 */
export function tabViewOptions(preload: string, env: Readonly<Record<string, string | undefined>> = process.env): WebContentsViewConstructorOptions {
  const hooks = env.DRYDOCK_TEST_HOOKS === '1' ? { additionalArguments: [TEST_HOOKS_ARG] } : {};
  return { webPreferences: { preload, contextIsolation: true, sandbox: true, nodeIntegration: false, ...hooks } };
}

/** The shell: today's window options (title, icon, WINDOW_RESTORE_SIZE, show: false), its own page `page`, `preload` or none. */
export function makeShellWindow(o: { icon: string; page: string; preload: string | null }): BrowserWindow {
  const win = new BrowserWindow(shellWindowOptions(o));
  void win.loadFile(o.page);
  return win;
}

/** A tab's view: today's webPreferences exactly (preload, contextIsolation, sandbox, nodeIntegration false), on the app's background until its page draws. */
export function makeTabView(preload: string): WebContentsView {
  const view = new WebContentsView(tabViewOptions(preload));
  view.setBackgroundColor(APP_BACKGROUND);
  return view;
}

/** The Claude pane as a window lays it out: its view and the height asked for (claude-pane.ts ClaudePanes.shown). */
export interface DockedPane {
  readonly view: WebContentsView;
  readonly height: number;
}

/** Sets every view of `win` to tabBounds(win.getContentBounds()); hidden ones too, so showing one draws at once. A pane that shows has the window's bottom. `strip`: as in tabBounds. */
export function layoutViews(win: BrowserWindow, views: Iterable<WebContentsView>, pane: DockedPane | null = null, strip = STRIP_HEIGHT): void {
  if (win.isDestroyed()) return;
  const content = win.getContentBounds();
  const high = pane === null ? 0 : paneHeightIn(content.height, pane.height, strip);
  pane?.view.setBounds({ x: 0, y: content.height - high, width: Math.max(0, content.width), height: high });
  const at = tabBounds(content, high, strip);
  for (const v of views) v.setBounds(at);
}

/**
 * The "keys follow the shown tab" rule for the strip page: whenever it takes the focus (any click on it, a strip call
 * or not: empty strip space, a drag let go outside the strip), `giveBack` hands the keys to the shown tab once the
 * focus event has run. Mouse events still go to the strip by position, so clicks and drags work as before.
 */
export function keysBackFromStrip(
  strip: { on(event: 'focus', fn: () => void): unknown },
  giveBack: () => void,
  later: (fn: () => void) => void = (fn) => void setImmediate(fn),
): void {
  strip.on('focus', () => later(giveBack));
}
