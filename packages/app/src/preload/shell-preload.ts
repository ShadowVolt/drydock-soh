// SPDX-License-Identifier: MIT
// The tab strip's bridge (window.drydockShell): the strip's state as main pushes it, its four calls (show a tab, close
// one, move one, and the + for a new design), and the start page's (New Design, Open, a recent file, a kept copy, the sample ship). Its own
// preload with only what the shell page needs, as the Preferences window has (Electron's advice: one preload a kind of page). Main answers these channels only from a shell's main frame.
import { contextBridge, ipcRenderer, type IpcRendererEvent } from 'electron';
import { SHELL_CHANNELS, type ShellBridge, type StripState } from '../shared/tab-strip';

const bridge: ShellBridge = {
  onStrip: (fn) => {
    const wrapped = (_e: IpcRendererEvent, s: StripState): void => fn(s);
    ipcRenderer.on(SHELL_CHANNELS.strip, wrapped);
    return () => void ipcRenderer.removeListener(SHELL_CHANNELS.strip, wrapped);
  },
  activate: (tab) => ipcRenderer.send(SHELL_CHANNELS.activate, tab),
  close: (tab) => ipcRenderer.send(SHELL_CHANNELS.close, tab),
  move: (tab, index) => ipcRenderer.send(SHELL_CHANNELS.move, tab, index),
  add: () => ipcRenderer.send(SHELL_CHANNELS.add),
  newDesign: () => ipcRenderer.send(SHELL_CHANNELS.newDesign),
  open: () => ipcRenderer.send(SHELL_CHANNELS.open),
  openRecent: (path) => ipcRenderer.send(SHELL_CHANNELS.openRecent, path),
  welcome: (call) => ipcRenderer.send(SHELL_CHANNELS.welcome, call),
  openKept: (file, place) => ipcRenderer.send(SHELL_CHANNELS.openKept, file, place),
  discardKept: (file, place) => ipcRenderer.send(SHELL_CHANNELS.discardKept, file, place),
  openSample: () => ipcRenderer.send(SHELL_CHANNELS.openSample),
  update: (call) => ipcRenderer.send(SHELL_CHANNELS.update, call),
};

contextBridge.exposeInMainWorld('drydockShell', bridge);
