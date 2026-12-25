// SPDX-License-Identifier: MIT
// The About window's bridge (window.drydockAbout): the texts main read for it, open by a link's name (ABOUT_LINKS),
// and closing. Nothing else: no file access, no URL, no path. Main answers these channels only from this window.
import { contextBridge, ipcRenderer, type IpcRendererEvent } from 'electron';
import { ABOUT_CHANNELS, type AboutBridge } from '../shared/ipc';
import type { UpdateStatus } from '../shared/update';

const bridge: AboutBridge = {
  info: () => ipcRenderer.invoke(ABOUT_CHANNELS.info),
  open: (link) => ipcRenderer.send(ABOUT_CHANNELS.open, link),
  update: () => ipcRenderer.invoke(ABOUT_CHANNELS.update),
  onUpdate: (fn) => {
    const wrapped = (_e: IpcRendererEvent, s: UpdateStatus): void => fn(s);
    ipcRenderer.on(ABOUT_CHANNELS.updateChanged, wrapped);
    return () => void ipcRenderer.removeListener(ABOUT_CHANNELS.updateChanged, wrapped);
  },
  updateCall: (call) => ipcRenderer.send(ABOUT_CHANNELS.updateCall, call),
  close: () => ipcRenderer.send(ABOUT_CHANNELS.close),
};

contextBridge.exposeInMainWorld('drydockAbout', bridge);
