// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import { Preferences, prefsWindowOptions, registerPrefsIpc, type PrefsDeps, type PrefsWindowLike } from '../src/main/prefs-window';
import { DEFAULT_SETTINGS, PREFS_CHANNELS, type Settings } from '../src/shared/ipc';

/** A stand-in BrowserWindow: what was asked of it, and a way to close it as the user would. */
function fakeWindow() {
  const calls: string[] = [];
  const sent: [string, unknown][] = [];
  let closed: (() => void) | null = null;
  let destroyed = false;
  const mainFrame = { name: 'main frame' };
  const w: PrefsWindowLike & { calls: string[]; sent: [string, unknown][]; userCloses(): void } = {
    id: 40,
    calls,
    sent,
    webContents: {
      mainFrame,
      send: (channel: string, payload: unknown) => void sent.push([channel, payload]),
      isDestroyed: () => destroyed,
    },
    isDestroyed: () => destroyed,
    isMinimized: () => calls.includes('minimize'),
    restore: () => void calls.push('restore'),
    focus: () => void calls.push('focus'),
    close: () => {
      calls.push('close');
      w.userCloses();
    },
    on: (event: 'closed', fn: () => void) => {
      if (event === 'closed') closed = fn;
    },
    userCloses: () => {
      destroyed = true;
      closed?.();
    },
  };
  return w;
}

/** A stand-in ipcMain: the handlers by channel, and a way to call one as a given sender would. */
type Sender = { sender: unknown; senderFrame: unknown };
function fakeIpc() {
  const handlers = new Map<string, (e: Sender, ...args: unknown[]) => unknown>();
  const listeners = new Map<string, (e: Sender, ...args: unknown[]) => unknown>();
  return {
    handle: (channel: string, fn: (e: Sender, ...args: unknown[]) => unknown) => void handlers.set(channel, fn),
    on: (channel: string, fn: (e: Sender, ...args: unknown[]) => unknown) => void listeners.set(channel, fn),
    invoke: async (channel: string, e: Sender, ...args: unknown[]) => handlers.get(channel)!(e, ...args),
    send: (channel: string, e: Sender, ...args: unknown[]) => listeners.get(channel)!(e, ...args),
    channels: () => [...handlers.keys(), ...listeners.keys()].sort(),
  };
}

function setUp() {
  const made: ReturnType<typeof fakeWindow>[] = [];
  const asked: string[] = [];
  let saved: Settings = { ...DEFAULT_SETTINGS };
  const deps: PrefsDeps = {
    create: () => {
      const w = fakeWindow();
      made.push(w);
      return w;
    },
    settings: () => saved,
    updates: false,
    update: async (p) => {
      asked.push(`update ${JSON.stringify(p)}`);
      saved = { ...saved, ...p } as Settings;
      return saved;
    },
    pickDefaultProject: async () => {
      asked.push('pick');
      return saved;
    },
    pickHookFolder: async (parent) => {
      // The folder dialog is parented to the Preferences window itself.
      asked.push(parent === made[0] ? 'pick hook' : 'pick hook for another window');
      return { settings: saved, text: null };
    },
    pickCharacter: async (parent) => {
      asked.push(parent === made[0] ? 'pick character' : 'pick character for another window');
      return { settings: saved, text: null };
    },
    setClaude: async (on) => void asked.push(`claude ${on}`),
  };
  const prefs = new Preferences(deps);
  const ipc = fakeIpc();
  registerPrefsIpc(ipc, prefs, deps);
  return { made, asked, prefs, ipc };
}

describe('the Preferences window', () => {
  it('opens one window, focuses it on a second call, and answers its channels only from it', async () => {
    const { made, asked, prefs, ipc } = setUp();
    prefs.openPreferences();
    prefs.openPreferences();
    expect(made).toHaveLength(1);
    expect(made[0]!.calls).toEqual(['focus']);
    const w = made[0]!;
    const fromPrefs = { sender: w.webContents, senderFrame: w.webContents.mainFrame };
    expect(await ipc.invoke(PREFS_CHANNELS.settings, fromPrefs)).toEqual(DEFAULT_SETTINGS);
    expect(await ipc.invoke(PREFS_CHANNELS.updates, fromPrefs)).toBe(false);
    expect((await ipc.invoke(PREFS_CHANNELS.update, fromPrefs, { units: 'ft' })) as Settings).toMatchObject({ units: 'ft' });
    await ipc.invoke(PREFS_CHANNELS.pickDefaultProject, fromPrefs);
    await ipc.invoke(PREFS_CHANNELS.setClaude, fromPrefs, true);
    expect(asked).toEqual(['update {"units":"ft"}', 'pick', 'claude true']);

    // A design window's call, and one from a frame inside the Preferences page, are refused and change nothing
    const design = { webContents: { mainFrame: {}, send: () => undefined, isDestroyed: () => false } };
    for (const e of [{ sender: design.webContents, senderFrame: design.webContents.mainFrame }, { sender: w.webContents, senderFrame: { name: 'a sub-frame' } }, { sender: w.webContents, senderFrame: null }]) {
      for (const [channel, arg] of [[PREFS_CHANNELS.settings], [PREFS_CHANNELS.update, { units: 'm' }], [PREFS_CHANNELS.pickDefaultProject], [PREFS_CHANNELS.setClaude, false]] as const) {
        await expect(ipc.invoke(channel, e, arg)).rejects.toThrow(/Preferences/);
      }
      ipc.send(PREFS_CHANNELS.close, e);
    }
    expect(asked).toHaveLength(3);
    expect(w.calls).toEqual(['focus']);

    // A minimized window is restored before it is focused
    w.calls.push('minimize');
    prefs.openPreferences();
    expect(w.calls.slice(-2)).toEqual(['restore', 'focus']);

    // Its own close closes it; once closed, the next call makes a new one, and the old one's calls are refused
    ipc.send(PREFS_CHANNELS.close, fromPrefs);
    expect(w.calls.at(-1)).toBe('close');
    expect(prefs.window).toBeNull();
    await expect(ipc.invoke(PREFS_CHANNELS.settings, fromPrefs)).rejects.toThrow();
    prefs.openPreferences();
    expect(made).toHaveLength(2);
  });

  it('a change goes through checkSettingsPatch: a field the page may not set is refused before main saves anything', async () => {
    const { made, asked, prefs, ipc } = setUp();
    prefs.openPreferences();
    const w = made[0]!;
    const fromPrefs = { sender: w.webContents, senderFrame: w.webContents.mainFrame };
    for (const bad of [{ lastProject: '/x' }, { defaultProject: '/x' }, { units: 'yards' }, 'ft', { keymap: [{ action: 'nav.orbit', context: 'window', chords: [{ code: 'KeyO' }] }] }]) {
      await expect(ipc.invoke(PREFS_CHANNELS.update, fromPrefs, bad)).rejects.toThrow();
    }
    await expect(ipc.invoke(PREFS_CHANNELS.setClaude, fromPrefs, 'yes')).rejects.toThrow();
    expect(asked).toEqual([]);
  });

  it("the library hook folder's Choose… reaches main from the Preferences window only, and a settings change can't set the folder", async () => {
    const { made, asked, prefs, ipc } = setUp();
    prefs.openPreferences();
    const w = made[0]!;
    const fromPrefs = { sender: w.webContents, senderFrame: w.webContents.mainFrame };
    expect(await ipc.invoke(PREFS_CHANNELS.pickHookFolder, fromPrefs)).toEqual({ settings: DEFAULT_SETTINGS, text: null });
    expect(asked).toEqual(['pick hook']);
    // A design window's call is refused and asks nothing; the folder is set by main's dialog, never by a patch.
    const design = { webContents: { mainFrame: {}, send: () => undefined, isDestroyed: () => false } };
    await expect(ipc.invoke(PREFS_CHANNELS.pickHookFolder, { sender: design.webContents, senderFrame: design.webContents.mainFrame })).rejects.toThrow(/Preferences/);
    await expect(ipc.invoke(PREFS_CHANNELS.update, fromPrefs, { libraryHookDir: 'C:/elsewhere' })).rejects.toThrow();
    expect(asked).toEqual(['pick hook']);
  });

  it("the View section's camera rows reach main: zoom to mouse position and the eye height, which must lie from 1 to 20 ft (door builder Task 9)", async () => {
    const { made, asked, prefs, ipc } = setUp();
    prefs.openPreferences();
    const w = made[0]!;
    const fromPrefs = { sender: w.webContents, senderFrame: w.webContents.mainFrame };
    await expect(ipc.invoke(PREFS_CHANNELS.update, fromPrefs, { zoomToMouse: false })).resolves.toMatchObject({ zoomToMouse: false });
    await expect(ipc.invoke(PREFS_CHANNELS.update, fromPrefs, { eyeHeightFt: 6, eyeHeightFrom: null })).resolves.toMatchObject({ eyeHeightFt: 6, eyeHeightFrom: null });
    for (const bad of [{ eyeHeightFt: 0.5 }, { eyeHeightFt: 25 }, { zoomToMouse: 'on' }]) await expect(ipc.invoke(PREFS_CHANNELS.update, fromPrefs, bad)).rejects.toThrow();
    expect(asked).toEqual(['update {"zoomToMouse":false}', 'update {"eyeHeightFt":6,"eyeHeightFrom":null}']);
  });

  it('settings reach the open window only, and closing it from main is safe when none is open', () => {
    const { made, prefs } = setUp();
    prefs.send({ ...DEFAULT_SETTINGS, units: 'ft' });
    prefs.close();
    prefs.openPreferences();
    prefs.send({ ...DEFAULT_SETTINGS, units: 'ft' });
    expect(made[0]!.sent).toEqual([[PREFS_CHANNELS.changed, { ...DEFAULT_SETTINGS, units: 'ft' }]]);
    prefs.close();
    expect(made[0]!.calls).toEqual(['close']);
    prefs.send(DEFAULT_SETTINGS);
    expect(made[0]!.sent).toHaveLength(1);
  });

  it('the window: 760 by 560 at first and resizable, isolated and sandboxed, no Node, its own preload', () => {
    const o = prefsWindowOptions('/app/preload/prefs-preload.cjs', '/app/icon.png');
    expect(o).toMatchObject({ width: 760, height: 560, resizable: true, icon: '/app/icon.png' });
    expect(o.webPreferences).toEqual({ preload: '/app/preload/prefs-preload.cjs', contextIsolation: true, sandbox: true, nodeIntegration: false });
  });
});
