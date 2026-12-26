// SPDX-License-Identifier: MIT
// Preload script for update.html (the dedicated Updates window).
import { contextBridge, ipcRenderer } from 'electron';
import { UPDATE_CHANNELS, type UpdateBridge, type UpdateCall, type UpdateStatus } from '../shared/update';

const bridge: UpdateBridge = {
  info: () => ipcRenderer.invoke(UPDATE_CHANNELS.info),
  call: (c: UpdateCall) => ipcRenderer.send(UPDATE_CHANNELS.call, c),
  setDailyCheck: (on: boolean) => ipcRenderer.invoke(UPDATE_CHANNELS.daily, on),
  onStatus: (fn: (s: UpdateStatus) => void) => {
    const listener = (_e: Electron.IpcRendererEvent, s: UpdateStatus): void => fn(s);
    ipcRenderer.on(UPDATE_CHANNELS.status, listener);
    return () => {
      ipcRenderer.removeListener(UPDATE_CHANNELS.status, listener);
    };
  },
  onDailyCheck: (fn: (on: boolean) => void) => {
    const listener = (_e: Electron.IpcRendererEvent, on: boolean): void => fn(on);
    ipcRenderer.on(UPDATE_CHANNELS.dailyChanged, listener);
    return () => {
      ipcRenderer.removeListener(UPDATE_CHANNELS.dailyChanged, listener);
    };
  },
  close: () => ipcRenderer.send(UPDATE_CHANNELS.close),
};

contextBridge.exposeInMainWorld('drydockUpdate', bridge);
