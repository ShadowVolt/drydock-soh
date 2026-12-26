// SPDX-License-Identifier: MIT
// Dedicated Updates window separated from About Drydock: one window for the app, focused when already open, with its
// own page (update.html), its own preload, and channels guarded by owns(e).
import type { BrowserWindowConstructorOptions } from 'electron';
import { UPDATE_CHANNELS, isUpdateCall, type UpdateCall, type UpdateStatus, type UpdateWindowInfo } from '../shared/update';
import { TEXT } from '../shared/text';

export interface UpdateWindowLike {
  readonly id: number;
  readonly webContents: { readonly mainFrame: unknown; isDestroyed(): boolean; send(channel: string, ...args: unknown[]): void };
  isDestroyed(): boolean;
  isMinimized(): boolean;
  restore(): void;
  focus(): void;
  close(): void;
  on(event: 'closed', fn: () => void): unknown;
}

export interface UpdateWindowDeps {
  create(): UpdateWindowLike;
}

export function updateWindowOptions(preload: string, icon: string): BrowserWindowConstructorOptions {
  return {
    title: TEXT.updates.windowTitle,
    icon,
    width: 440,
    height: 260,
    minWidth: 360,
    minHeight: 220,
    resizable: true,
    webPreferences: { preload, contextIsolation: true, sandbox: true, nodeIntegration: false },
  };
}

export class UpdateWindow {
  private win: UpdateWindowLike | null = null;
  constructor(private readonly d: UpdateWindowDeps) {}

  get window(): UpdateWindowLike | null {
    return this.win && !this.win.isDestroyed() ? this.win : null;
  }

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

  close(): void {
    this.window?.close();
  }

  owns(e: { sender: unknown; senderFrame: unknown }): boolean {
    const w = this.window;
    return w !== null && e.sender === w.webContents && e.senderFrame !== null && e.senderFrame === w.webContents.mainFrame;
  }

  sendStatus(s: UpdateStatus): void {
    const w = this.window;
    if (w && !w.webContents.isDestroyed()) w.webContents.send(UPDATE_CHANNELS.status, s);
  }

  sendDailyCheck(on: boolean): void {
    const w = this.window;
    if (w && !w.webContents.isDestroyed()) w.webContents.send(UPDATE_CHANNELS.dailyChanged, on);
  }
}

type Sender = { sender: unknown; senderFrame: unknown };
type IpcLike = {
  handle(channel: string, fn: (e: Sender, ...args: unknown[]) => unknown): void;
  on(channel: string, fn: (e: Sender, ...args: unknown[]) => unknown): void;
};

/**
 * Connects the Updates window channels; a call from anything other than the Updates window's main frame is refused.
 */
export function registerUpdateIpc(
  ipc: IpcLike,
  win: UpdateWindow,
  d: {
    info(): UpdateWindowInfo;
    call(c: UpdateCall): void;
    setDailyCheck(on: boolean): void;
  },
): void {
  ipc.handle(UPDATE_CHANNELS.info, (e) => {
    if (!win.owns(e)) throw new Error('Not the Updates window.');
    return d.info();
  });
  ipc.on(UPDATE_CHANNELS.call, (e, call) => {
    if (win.owns(e) && isUpdateCall(call)) d.call(call);
  });
  ipc.handle(UPDATE_CHANNELS.daily, (e, on) => {
    if (!win.owns(e)) throw new Error('Not the Updates window.');
    if (typeof on !== 'boolean') throw new Error('dailyCheck: true or false');
    d.setDailyCheck(on);
  });
  ipc.on(UPDATE_CHANNELS.close, (e) => {
    if (win.owns(e)) win.close();
  });
}
