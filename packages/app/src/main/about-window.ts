// SPDX-License-Identifier: MIT
// Help › About Drydock: one window for the app, focused when it is open already, with its own page (about.html), its
// own preload and three channels. Main answers them only from that window's main frame, as it does the Preferences
// window's. The page loads nothing remote (its CSP is default-src 'none' with only 'self' scripts, styles, images and
// fonts), and the app's web-contents-created handler (main.ts) stops it navigating or opening windows. Its one way
// out is open(link): a name from ABOUT_LINKS, which main maps to a fixed path; never a URL or path from the page.
// The texts are read by main from dist/about by fixed names, so the page needs no file access at all.
//
// Prior art: VS Code's About dialog and Blender's splash and About (logo, name, version and build, license, credits,
// a way to the third-party notices). Electron's app.setAboutPanelOptions shows a native panel on macOS only, and has no
// room for long license texts, so the window is our own.
import type { BrowserWindowConstructorOptions } from 'electron';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { ABOUT_CHANNELS, isAboutLink, type AboutInfo, type AboutLink } from '../shared/ipc';
import { isUpdateCall, type UpdateCall, type UpdateStatus } from '../shared/update';
import { TEXT } from '../shared/text';

/** What the About code needs of its BrowserWindow. */
export interface AboutWindowLike {
  readonly id: number;
  readonly webContents: { readonly mainFrame: unknown; isDestroyed(): boolean };
  isDestroyed(): boolean;
  isMinimized(): boolean;
  restore(): void;
  focus(): void;
  close(): void;
  on(event: 'closed', fn: () => void): unknown;
}

export interface AboutDeps {
  /** Makes the window (aboutWindowOptions, no menu bar) and loads the page. */
  create(): AboutWindowLike;
  /** The texts the page shows (readAboutInfo). */
  info(): Promise<AboutInfo>;
}

/** The window's options: 640 × 720 at first and resizable, isolated and sandboxed with no Node, its own preload. */
export function aboutWindowOptions(preload: string, icon: string): BrowserWindowConstructorOptions {
  return {
    title: TEXT.about.title,
    icon,
    width: 640,
    height: 720,
    minWidth: 420,
    minHeight: 360,
    resizable: true,
    webPreferences: { preload, contextIsolation: true, sandbox: true, nodeIntegration: false },
  };
}

/**
 * The about files the page shows, by AboutInfo field and fixed name in dist/about. Only these are read; anything else
 * the build puts there stays unread unless a line is added here (a fonts and textures section would read dist/assets
 * the same way, by fixed names).
 */
export const ABOUT_FILES = Object.freeze({ license: 'LICENSE', notice: 'NOTICE', thirdParty: 'third-party-notices.txt' } as const);

/**
 * Reads the about files from `aboutDir` by their fixed names; a file that can't be read becomes TEXT.about.missing's
 * line.
 */
export async function readAboutInfo(o: { version: string; build: string; aboutDir: string }): Promise<AboutInfo> {
  const read = (name: string): Promise<string> => readFile(join(o.aboutDir, name), 'utf8').catch(() => TEXT.about.missing(name));
  const [license, notice, thirdParty] = await Promise.all([read(ABOUT_FILES.license), read(ABOUT_FILES.notice), read(ABOUT_FILES.thirdParty)]);
  return { name: TEXT.app.name, version: o.version, build: o.build, license, notice, thirdParty };
}

/** The one About window, if open. */
export class AboutWindow {
  private win: AboutWindowLike | null = null;

  constructor(private readonly d: AboutDeps) {}

  /** The window while it is open. */
  get window(): AboutWindowLike | null {
    return this.win && !this.win.isDestroyed() ? this.win : null;
  }

  /** Opens the window, or brings the open one forward. */
  open(): void {
    const open = this.window;
    if (open) {
      if (open.isMinimized()) open.restore();
      open.focus();
      return;
    }
    const w = this.d.create();
    this.win = w;
    w.on('closed', () => {
      if (this.win === w) this.win = null;
    });
  }

  /** Closes the window, if open. */
  close(): void {
    this.window?.close();
  }

  /** Whether a call came from the window's main frame. */
  owns(e: { sender: unknown; senderFrame: unknown }): boolean {
    const w = this.window;
    return w !== null && e.sender === w.webContents && e.senderFrame !== null && e.senderFrame === w.webContents.mainFrame;
  }
}

type Sender = { sender: unknown; senderFrame: unknown };
type IpcLike = {
  handle(channel: string, fn: (e: Sender, ...args: unknown[]) => unknown): void;
  on(channel: string, fn: (e: Sender, ...args: unknown[]) => unknown): void;
};

/**
 * Connects the About channels; a call from anything but the About window's main frame is refused. `openLink` gets
 * only a name from ABOUT_LINKS: anything else the page sends is dropped.
 */
export function registerAboutIpc(ipc: IpcLike, about: AboutWindow, d: { info(): Promise<AboutInfo>; openLink(link: AboutLink): void; update?: { status(): UpdateStatus; call(c: UpdateCall): void } }): void {
  ipc.handle(ABOUT_CHANNELS.info, (e) => {
    if (!about.owns(e)) throw new Error('Not the About window.');
    return d.info();
  });
  ipc.on(ABOUT_CHANNELS.open, (e, link) => {
    if (about.owns(e) && isAboutLink(link)) d.openLink(link);
  });
  ipc.handle(ABOUT_CHANNELS.update, (e) => {
    if (!about.owns(e)) throw new Error('Not the About window.');
    return d.update?.status() ?? null;
  });
  ipc.on(ABOUT_CHANNELS.updateCall, (e, call) => {
    if (about.owns(e) && isUpdateCall(call)) d.update?.call(call);
  });
  ipc.on(ABOUT_CHANNELS.close, (e) => {
    if (about.owns(e)) about.close();
  });
}
