// SPDX-License-Identifier: MIT
// Dedicated Updates window: single-instance focus, strict zero-remote CSP, theme token parity with index.html,
// IPC main-frame guard, live daily-check sync, and build/preload registration.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { UpdateWindow, registerUpdateIpc, updateWindowOptions, type UpdateWindowLike } from '../src/main/update-window';
import { TEXT } from '../src/shared/text';
import { UPDATE_CHANNELS, type UpdateCall, type UpdateStatus, type UpdateWindowInfo } from '../src/shared/update';

const appDir = fileURLToPath(new URL('..', import.meta.url));
const ROOT = /:root\s*\{([^}]*)\}/;
const CSS_COLOUR = /#[0-9a-fA-F]{3,8}\b|\b(?:rgba?|hsla?)\(|(?<![\w-])(?:white|black)(?![\w-])/g;

function rootTokens(page: string): Record<string, string> {
  const body = ROOT.exec(page)?.[1] ?? '';
  const out: Record<string, string> = {};
  for (const m of body.matchAll(/(--[\w-]+)\s*:\s*([^;]+);/g)) out[m[1]!] = m[2]!.trim();
  return out;
}

function fakeWindow() {
  const calls: string[] = [];
  const sent: Array<[string, ...unknown[]]> = [];
  let closed: (() => void) | null = null;
  let destroyed = false;
  const mainFrame = { name: 'updates main frame' };
  const w: UpdateWindowLike & { calls: string[]; sent: Array<[string, ...unknown[]]>; userCloses(): void } = {
    id: 52,
    calls,
    sent,
    webContents: {
      mainFrame,
      isDestroyed: () => destroyed,
      send: (channel, ...args) => void sent.push([channel, ...args]),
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

const INFO: UpdateWindowInfo = {
  version: '1.0.0-pre.3',
  build: 'abc1234, 2026-12-26',
  checkForUpdates: true,
  status: { is: 'idle', at: null, on: true },
};

function setUp() {
  const made: ReturnType<typeof fakeWindow>[] = [];
  const called: UpdateCall[] = [];
  const dailyChanges: boolean[] = [];
  const win = new UpdateWindow({
    create: () => {
      const w = fakeWindow();
      made.push(w);
      return w;
    },
  });
  const ipc = fakeIpc();
  registerUpdateIpc(ipc, win, {
    info: () => INFO,
    call: (c) => void called.push(c),
    setDailyCheck: (on) => void dailyChanges.push(on),
  });
  return { made, called, dailyChanges, win, ipc };
}

describe('the Updates window', () => {
  it('is single-instance, restores when minimized, and guards IPC channels to its main frame', async () => {
    const { made, called, dailyChanges, win, ipc } = setUp();
    win.open();
    win.open();
    expect(made).toHaveLength(1);
    expect(made[0]!.calls).toEqual(['focus']);
    const w = made[0]!;
    const fromUpdates = { sender: w.webContents, senderFrame: w.webContents.mainFrame };
    expect(await ipc.invoke(UPDATE_CHANNELS.info, fromUpdates)).toEqual(INFO);
    expect(ipc.channels()).toEqual([UPDATE_CHANNELS.call, UPDATE_CHANNELS.close, UPDATE_CHANNELS.daily, UPDATE_CHANNELS.info].sort());

    const other = { webContents: { mainFrame: {} } };
    for (const bad of [
      { sender: other.webContents, senderFrame: other.webContents.mainFrame },
      { sender: w.webContents, senderFrame: { name: 'sub-frame' } },
      { sender: w.webContents, senderFrame: null },
    ]) {
      await expect(ipc.invoke(UPDATE_CHANNELS.info, bad)).rejects.toThrow(/Updates/);
      await expect(ipc.invoke(UPDATE_CHANNELS.daily, bad, false)).rejects.toThrow(/Updates/);
      ipc.send(UPDATE_CHANNELS.call, bad, 'check');
      ipc.send(UPDATE_CHANNELS.close, bad);
    }
    expect(called).toEqual([]);
    expect(dailyChanges).toEqual([]);

    for (const invalid of ['bogus', '', null, 1, {}]) ipc.send(UPDATE_CHANNELS.call, fromUpdates, invalid);
    expect(called).toEqual([]);

    ipc.send(UPDATE_CHANNELS.call, fromUpdates, 'check');
    ipc.send(UPDATE_CHANNELS.call, fromUpdates, 'get');
    ipc.send(UPDATE_CHANNELS.call, fromUpdates, 'restart');
    expect(called).toEqual(['check', 'get', 'restart']);

    await expect(ipc.invoke(UPDATE_CHANNELS.daily, fromUpdates, 'yes')).rejects.toThrow(/dailyCheck/);
    await ipc.invoke(UPDATE_CHANNELS.daily, fromUpdates, false);
    await ipc.invoke(UPDATE_CHANNELS.daily, fromUpdates, true);
    expect(dailyChanges).toEqual([false, true]);

    const status: UpdateStatus = { is: 'fetching', version: '1.1.0', share: 0.42 };
    win.sendStatus(status);
    win.sendDailyCheck(false);
    expect(w.sent).toEqual([
      [UPDATE_CHANNELS.status, status],
      [UPDATE_CHANNELS.dailyChanged, false],
    ]);

    w.calls.push('minimize');
    win.open();
    expect(w.calls.slice(-2)).toEqual(['restore', 'focus']);

    ipc.send(UPDATE_CHANNELS.close, fromUpdates);
    expect(w.calls.at(-1)).toBe('close');
    expect(win.window).toBeNull();
    await expect(ipc.invoke(UPDATE_CHANNELS.info, fromUpdates)).rejects.toThrow();

    win.sendStatus({ is: 'current', at: Date.now() });
    win.sendDailyCheck(true);
    win.close();
  });

  it('updateWindowOptions: 440 x 260, resizable, isolated and sandboxed with no Node', () => {
    const o = updateWindowOptions('/p/update-preload.cjs', '/i.ico');
    expect(o).toMatchObject({ title: TEXT.updates.windowTitle, icon: '/i.ico', width: 440, height: 260, resizable: true });
    expect(o.webPreferences).toEqual({ preload: '/p/update-preload.cjs', contextIsolation: true, sandbox: true, nodeIntegration: false });
  });
});

describe('the Updates page and build wiring', () => {
  const page = (): string => readFileSync(join(appDir, 'update.html'), 'utf8');
  const index = (): string => readFileSync(join(appDir, 'index.html'), 'utf8');
  const code = (): string => readFileSync(join(appDir, 'src/update/update.ts'), 'utf8');
  const preload = (): string => readFileSync(join(appDir, 'src/preload/update-preload.ts'), 'utf8');

  it('has strict zero-remote CSP, exact index.html tokens, dark scrollbars, and spacing scale', () => {
    const html = page();
    const csp = /Content-Security-Policy" content="([^"]+)"/.exec(html)?.[1] ?? '';
    const rules = Object.fromEntries(csp.split(';').map((r) => r.trim().split(/\s+/)).map(([k, ...v]) => [k!, v.join(' ')]));
    expect(rules).toEqual({
      'default-src': "'none'",
      'script-src': "'self'",
      'style-src': "'self' 'unsafe-inline'",
      'img-src': "'self'",
      'font-src': "'self'",
      'base-uri': "'none'",
      'form-action': "'none'",
    });
    const mine = rootTokens(html);
    const main = rootTokens(index());
    expect(Object.keys(mine).length).toBeGreaterThan(0);
    for (const [k, v] of Object.entries(mine)) expect(v, k).toBe(main[k]);
    expect([...html.replace(ROOT, '').matchAll(CSS_COLOUR)].map((m) => m[0])).toEqual([]);
    const used = [...html.matchAll(/var\((--[\w-]+)/g)].map((m) => m[1]!);
    expect(used.filter((v) => !(v in mine))).toEqual([]);
    const off: string[] = [];
    for (const m of html.matchAll(/(?<![\w-])(?:padding|margin|gap)(?:-[a-z]+)?\s*:\s*([^;}]+)/g)) {
      for (const px of m[1]!.matchAll(/-?(\d+(?:\.\d+)?)px/g)) if (![0, 2, 4, 8, 12, 16, 24].includes(Number(px[1]))) off.push(m[0].trim());
    }
    expect(off).toEqual([]);
    expect(html).toMatch(/::-webkit-scrollbar-thumb/);
    expect(html).toMatch(/::-webkit-scrollbar-track/);
    for (const s of [html, code(), preload()]) {
      expect(s).not.toMatch(/https?:\/\/(?!www\.w3\.org)/);
      expect(s).not.toMatch(/\bhref\s*=|\.href\b|innerHTML|outerHTML|insertAdjacentHTML|window\.open|location\s*=/);
    }
    expect(code()).not.toMatch(/\b0x[0-9a-fA-F]{6}\b|#[0-9a-fA-F]{3}(?:[0-9a-fA-F]{3})?\b/);
  });

  it('handles every UpdateStatus state and exposes only UPDATE_CHANNELS via preload', () => {
    const src = code();
    for (const state of ['noAddress', 'idle', 'checking', 'current', 'available', 'fetching', 'ready', 'failed']) {
      expect(src).toContain(`case '${state}':`);
    }
    const p = preload();
    expect(p).toMatch(/exposeInMainWorld\('drydockUpdate'/);
    expect(p).not.toMatch(/\bfs\b|readFile|require\(/);
    for (const c of Object.keys(UPDATE_CHANNELS)) expect(p).toContain(`UPDATE_CHANNELS.${c}`);
  });

  it('registers update-preload and update.html in Vite, check-preloads, and package.json', () => {
    expect(readFileSync(join(appDir, 'vite.preload.config.ts'), 'utf8')).toContain("'update-preload': 'src/preload/update-preload.ts'");
    expect(readFileSync(join(appDir, 'vite.renderer.config.ts'), 'utf8')).toContain("update: at('update.html')");
    expect(readFileSync(join(appDir, 'scripts/check-preloads.mjs'), 'utf8')).toContain("'update-preload.cjs'");
    expect(readFileSync(join(appDir, 'package.json'), 'utf8')).toContain('--mode update-preload');
  });
});
