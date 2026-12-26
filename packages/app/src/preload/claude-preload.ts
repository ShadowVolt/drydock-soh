// SPDX-License-Identifier: MIT
// The Claude pane's bridge (window.drydockClaude): what the terminal prints and gets typed, its size, and the pane's
// few buttons. No design, no settings, no file access. Main answers these channels only from a pane's main frame.
import { contextBridge, ipcRenderer, type IpcRendererEvent } from 'electron';
import { CLAUDE_CHANNELS, type ClaudePaneBridge, type ClaudePaneState, type PaneLook } from '../shared/claude-pane';

function listen<T>(channel: string, fn: (v: T) => void): () => void {
  const wrapped = (_e: IpcRendererEvent, v: T): void => fn(v);
  ipcRenderer.on(channel, wrapped);
  return () => void ipcRenderer.removeListener(channel, wrapped);
}

const bridge: ClaudePaneBridge = {
  onState: (fn) => listen<ClaudePaneState>(CLAUDE_CHANNELS.state, fn),
  onOutput: (fn) => listen<string>(CLAUDE_CHANNELS.output, fn),
  onReplay: (fn) => listen<string>(CLAUDE_CHANNELS.replay, fn),
  onLook: (fn) => listen<PaneLook>(CLAUDE_CHANNELS.look, fn),
  drawn: (chars) => ipcRenderer.send(CLAUDE_CHANNELS.drawn, chars),
  bell: () => ipcRenderer.send(CLAUDE_CHANNELS.bell),
  toShip: () => ipcRenderer.send(CLAUDE_CHANNELS.toShip),
  start: () => ipcRenderer.send(CLAUDE_CHANNELS.start),
  input: (data) => ipcRenderer.send(CLAUDE_CHANNELS.input, data),
  size: (cols, rows) => ipcRenderer.send(CLAUDE_CHANNELS.size, cols, rows),
  height: (px, done) => ipcRenderer.send(CLAUDE_CHANNELS.height, px, done),
  target: (text) => ipcRenderer.invoke(CLAUDE_CHANNELS.target, text),
  open: (text) => ipcRenderer.send(CLAUDE_CHANNELS.open, text),
  install: () => ipcRenderer.send(CLAUDE_CHANNELS.install),
  hide: () => ipcRenderer.send(CLAUDE_CHANNELS.hide),
  end: () => ipcRenderer.send(CLAUDE_CHANNELS.end),
  setProvider: (provider) => ipcRenderer.send(CLAUDE_CHANNELS.provider, provider),
};

contextBridge.exposeInMainWorld('drydockClaude', bridge);
