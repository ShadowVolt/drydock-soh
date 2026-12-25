// SPDX-License-Identifier: MIT
// The reader window's bridge (window.drydockReader): the text main shows in it, a copy of it, a web link of it, the size of the text and closing. Nothing else.
import { contextBridge, ipcRenderer } from 'electron';
import { READER_CHANNELS, type ReaderBridge } from '../shared/report';

const bridge: ReaderBridge = {
  doc: () => ipcRenderer.invoke(READER_CHANNELS.doc),
  copy: () => ipcRenderer.send(READER_CHANNELS.copy),
  open: (url) => ipcRenderer.send(READER_CHANNELS.open, url),
  close: () => ipcRenderer.send(READER_CHANNELS.close),
  zoom: (step) => ipcRenderer.send(READER_CHANNELS.zoom, step),
};

contextBridge.exposeInMainWorld('drydockReader', bridge);
