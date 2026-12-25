// SPDX-License-Identifier: MIT
// The Preferences window: one for the app, focused when it is open already, with its own preload and channels. Main
// answers those channels only from that window's main frame, as registerIpc answers its own only from design windows.
// It gets no key listener of main's (New and Close): those keys stay the page's while it captures a new key.
//
// Prior art: Blender's Preferences, one window for the whole app; Electron's advice on one preload a kind of window,
// with only what it needs.
import type { BrowserWindowConstructorOptions } from 'electron';
import { PREFS_CHANNELS, type Settings, type SettingsPatch } from '../shared/ipc';
import { TEXT } from '../shared/text';
import { checkSettingsPatch } from './settings';

/** What the Preferences code needs of its BrowserWindow. */
export interface PrefsWindowLike {
  readonly id: number;
  readonly webContents: { readonly mainFrame: unknown; send(channel: string, payload: unknown): void; isDestroyed(): boolean };
  isDestroyed(): boolean;
  isMinimized(): boolean;
  restore(): void;
  focus(): void;
  close(): void;
  on(event: 'closed', fn: () => void): unknown;
}

export interface PrefsDeps {
  /** Makes the window (prefsWindowOptions, no menu bar) and loads the page. */
  create(): PrefsWindowLike;
  /** The settings now, as the page shows them (the Claude switch as it is now). */
  settings(): Settings;
  /** Whether this build can look for a newer version (Updater.hasAddress). */
  updates: boolean;
  /** Saves a checked change and tells every window, as a design window's updateSettings does. */
  update(patch: SettingsPatch): Promise<Settings>;
  /** Main's folder dialog over `parent`; a cancelled one changes nothing. Answers the settings. */
  pickDefaultProject(parent: PrefsWindowLike): Promise<Settings>;
  /** Main's folder dialog for the library hook folder over `parent`, checked and saved; the settings and one sentence or null. */
  pickHookFolder(parent: PrefsWindowLike): Promise<{ settings: Settings; text: string | null }>;
  /** Main's file dialog for the user's character over `parent`, read and saved; the settings and the refusal or null. */
  pickCharacter(parent: PrefsWindowLike): Promise<{ settings: Settings; text: string | null }>;
  /** The Settings menu's Let Claude Code connect, on or off. */
  setClaude(on: boolean): Promise<void>;
}

/** The window's options: 760 × 560 at first and resizable, isolated and sandboxed with no Node, its own preload. */
export function prefsWindowOptions(preload: string, icon: string): BrowserWindowConstructorOptions {
  return {
    title: TEXT.prefs.title,
    icon,
    width: 760,
    height: 560,
    minWidth: 560,
    minHeight: 360,
    resizable: true,
    webPreferences: { preload, contextIsolation: true, sandbox: true, nodeIntegration: false },
  };
}

/** The one Preferences window, if open. */
export class Preferences {
  private win: PrefsWindowLike | null = null;

  constructor(private readonly d: PrefsDeps) {}

  /** The window while it is open. */
  get window(): PrefsWindowLike | null {
    return this.win && !this.win.isDestroyed() ? this.win : null;
  }

  /** Opens the window, or brings the open one forward. */
  openPreferences(): void {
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

  /** Sends the settings to the window, if open: a change from any window or the menu shows there at once. */
  send(s: Settings): void {
    const w = this.window;
    if (w && !w.webContents.isDestroyed()) w.webContents.send(PREFS_CHANNELS.changed, s);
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

/** Connects the Preferences channels; a call from anything but the Preferences window's main frame is refused. */
export function registerPrefsIpc(ipc: IpcLike, prefs: Preferences, d: PrefsDeps): void {
  const handle = (channel: string, fn: (w: PrefsWindowLike, ...args: unknown[]) => unknown): void => {
    ipc.handle(channel, (e, ...args) => {
      const w = prefs.window;
      if (!w || !prefs.owns(e)) throw new Error('Not the Preferences window.');
      return fn(w, ...args);
    });
  };
  handle(PREFS_CHANNELS.settings, () => d.settings());
  handle(PREFS_CHANNELS.updates, () => d.updates);
  handle(PREFS_CHANNELS.update, (_w, patch) => d.update(checkSettingsPatch(patch)));
  handle(PREFS_CHANNELS.pickDefaultProject, (w) => d.pickDefaultProject(w));
  handle(PREFS_CHANNELS.pickHookFolder, (w) => d.pickHookFolder(w));
  handle(PREFS_CHANNELS.pickCharacter, (w) => d.pickCharacter(w));
  handle(PREFS_CHANNELS.setClaude, (_w, on) => {
    if (typeof on !== 'boolean') throw new Error('setClaude: true or false');
    return d.setClaude(on);
  });
  ipc.on(PREFS_CHANNELS.close, (e) => {
    if (prefs.owns(e)) prefs.close();
  });
}
