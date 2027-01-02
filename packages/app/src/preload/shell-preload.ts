// SPDX-License-Identifier: MIT
// The tab strip's bridge (window.drydockShell): the strip's state as main pushes it, its four calls (show a tab, close
// one, move one, and the + for a new design), and the start page's (New Design, Open, a recent file, a kept copy, the sample ship). Its own
// preload with only what the shell page needs, as the Preferences window has (Electron's advice: one preload a kind of page). Main answers these channels only from a shell's main frame.
import { contextBridge, ipcRenderer, type IpcRendererEvent } from 'electron';
import { SHELL_CHANNELS, type ShellBridge, type StripState } from '../shared/tab-strip';
import { MOD_OVERLAYS_CHANNEL, MODS_CHANNELS, type ModsBridge } from './mods-bridge';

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

const modsBridge: ModsBridge = {
  status: (clientBinaryPath) => ipcRenderer.invoke(MODS_CHANNELS.status, clientBinaryPath),
  catalog: () => ipcRenderer.invoke(MODS_CHANNELS.catalog),
  install: (zipBytes, expectedSha256) => ipcRenderer.invoke(MODS_CHANNELS.install, zipBytes, expectedSha256),
  installCatalogEntry: (id) => ipcRenderer.invoke(MODS_CHANNELS.installCatalogEntry, id),
  remove: (modId) => ipcRenderer.invoke(MODS_CHANNELS.remove, modId),
  setEnabled: (modId, enabled) => ipcRenderer.invoke(MODS_CHANNELS.setEnabled, modId, enabled),
  setOption: (modId, optionId, value) => ipcRenderer.invoke(MODS_CHANNELS.setOption, modId, optionId, value),
  setServers: (servers) => ipcRenderer.invoke(MODS_CHANNELS.setServers, servers),
  launch: (opts) => ipcRenderer.invoke(MODS_CHANNELS.launch, opts),
  inspectSoh: (fileBytes) => ipcRenderer.invoke(MODS_CHANNELS.inspectSoh, fileBytes),
  installSohPacks: (fileBytes, packIds) => ipcRenderer.invoke(MODS_CHANNELS.installSohPacks, fileBytes, packIds),
  openLog: () => ipcRenderer.invoke(MODS_CHANNELS.openLog),
  installHook: () => ipcRenderer.invoke(MODS_CHANNELS.installHook),
  pickClient: () => ipcRenderer.invoke(MODS_CHANNELS.pickClient),
  onOpen: (fn) => {
    const wrapped = (): void => fn();
    ipcRenderer.on(MODS_CHANNELS.open, wrapped);
    return () => void ipcRenderer.removeListener(MODS_CHANNELS.open, wrapped);
  },
  catalogFeatures: () => ipcRenderer.invoke(MODS_CHANNELS.catalogFeatures),
  listDevFolders: () => ipcRenderer.invoke(MODS_CHANNELS.listDevFolders),
  addDevFolder: (folder) => ipcRenderer.invoke(MODS_CHANNELS.addDevFolder, folder),
  removeDevFolder: (folder) => ipcRenderer.invoke(MODS_CHANNELS.removeDevFolder, folder),
  validateDevFolders: () => ipcRenderer.invoke(MODS_CHANNELS.validateDevFolders),
  packBuilderOpen: (source) => ipcRenderer.invoke(MODS_CHANNELS.packBuilderOpen, source),
  packBuilderSaveFolder: (req) => ipcRenderer.invoke(MODS_CHANNELS.packBuilderSaveFolder, req),
  packBuilderExportZip: (req) => ipcRenderer.invoke(MODS_CHANNELS.packBuilderExportZip, req),
  packBuilderInstallLocal: (req) => ipcRenderer.invoke(MODS_CHANNELS.packBuilderInstallLocal, req),
  bundledPacksList: () => ipcRenderer.invoke(MODS_CHANNELS.bundledPacksList),
  bundledPacksSet: (packIds) => ipcRenderer.invoke(MODS_CHANNELS.bundledPacksSet, packIds),
  pickOptionFolder: (modId, optionId) => ipcRenderer.invoke(MODS_CHANNELS.pickOptionFolder, modId, optionId),
  stageOptionFolder: (modId, optionId) => ipcRenderer.invoke(MODS_CHANNELS.stageOptionFolder, modId, optionId),
  readStagedMusic: (modId, optionId, relName) => ipcRenderer.invoke(MODS_CHANNELS.readStagedMusic, modId, optionId, relName),
  setDisplayOwner: (kind, modId) => ipcRenderer.invoke(MODS_CHANNELS.setDisplayOwner, kind, modId),
  setHideUnnamedSystems: (hide) => ipcRenderer.invoke(MODS_CHANNELS.setHideUnnamedSystems, hide),
  setUseXwayland: (useXwayland) => ipcRenderer.invoke(MODS_CHANNELS.setUseXwayland, useXwayland),
  setModOverlays: (on) => ipcRenderer.send(MOD_OVERLAYS_CHANNEL, on === true),
  onModOverlays: (fn) => {
    const wrapped = (_e: IpcRendererEvent, on: boolean): void => fn(on !== false);
    ipcRenderer.on(MOD_OVERLAYS_CHANNEL, wrapped);
    return () => void ipcRenderer.removeListener(MOD_OVERLAYS_CHANNEL, wrapped);
  },
};

contextBridge.exposeInMainWorld('drydockMods', modsBridge);
