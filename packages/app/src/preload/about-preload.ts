// SPDX-License-Identifier: MIT
// The About window's bridge (window.drydockAbout): the texts main read for it, open by a link's name (ABOUT_LINKS),
// and closing. Nothing else: no file access, no URL, no path. Main answers these channels only from this window.
import { contextBridge, ipcRenderer } from 'electron';
import { ABOUT_CHANNELS, type AboutBridge } from '../shared/ipc';

const bridge: AboutBridge = {
  info: () => ipcRenderer.invoke(ABOUT_CHANNELS.info),
  open: (link) => ipcRenderer.send(ABOUT_CHANNELS.open, link),
  close: () => ipcRenderer.send(ABOUT_CHANNELS.close),
};

contextBridge.exposeInMainWorld('drydockAbout', bridge);
