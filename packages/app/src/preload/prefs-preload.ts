// SPDX-License-Identifier: MIT
// The Preferences window's bridge (window.drydockPrefs): the settings and their changes, main's folder dialog for the
// default project, the Claude Code switch and closing. Its own preload, with less than the design windows' (Electron's
// advice: one preload a kind of window, with only what it needs). Main answers these channels only from this window.
import { contextBridge, ipcRenderer, type IpcRendererEvent } from 'electron';
import { PREFS_CHANNELS, type PrefsBridge, type Settings } from '../shared/ipc';

const bridge: PrefsBridge = {
  settings: () => ipcRenderer.invoke(PREFS_CHANNELS.settings),
  updates: () => ipcRenderer.invoke(PREFS_CHANNELS.updates),
  update: (patch) => ipcRenderer.invoke(PREFS_CHANNELS.update, patch),
  pickDefaultProject: () => ipcRenderer.invoke(PREFS_CHANNELS.pickDefaultProject),
  pickHookFolder: () => ipcRenderer.invoke(PREFS_CHANNELS.pickHookFolder),
  pickCharacter: () => ipcRenderer.invoke(PREFS_CHANNELS.pickCharacter),
  setClaude: (on) => ipcRenderer.invoke(PREFS_CHANNELS.setClaude, on),
  antigravityPluginStatus: () => ipcRenderer.invoke(PREFS_CHANNELS.agStatus),
  installAntigravityPlugin: () => ipcRenderer.invoke(PREFS_CHANNELS.agInstall),
  removeAntigravityPlugin: () => ipcRenderer.invoke(PREFS_CHANNELS.agRemove),
  connectAi: () => ipcRenderer.invoke(PREFS_CHANNELS.connectAi),
  onSettings: (fn) => {
    const wrapped = (_e: IpcRendererEvent, s: Settings): void => fn(s);
    ipcRenderer.on(PREFS_CHANNELS.changed, wrapped);
    return () => void ipcRenderer.removeListener(PREFS_CHANNELS.changed, wrapped);
  },
  close: () => ipcRenderer.send(PREFS_CHANNELS.close),
};

contextBridge.exposeInMainWorld('drydockPrefs', bridge);
