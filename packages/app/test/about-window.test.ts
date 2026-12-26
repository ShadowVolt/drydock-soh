// SPDX-License-Identifier: MIT
// Help › About Drydock: one window for the app (the Preferences pattern), its page, its preload and the about files
// main reads for it by fixed names.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { AboutWindow, aboutWindowOptions, readAboutInfo, registerAboutIpc, type AboutWindowLike } from '../src/main/about-window';
import { windowAction, EMPTY_WINDOW_ACTIONS, type EmptyWindowDeps } from '../src/main/empty-window';
import { menuTemplate } from '../src/main/menu';
import { ABOUT_CHANNELS, ABOUT_LINKS, isMainAction, MAIN_ACTIONS, type AboutInfo } from '../src/shared/ipc';
import { KEYMAP } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';
import { buildId } from '../vite-build-id';
import type { MenuItemConstructorOptions } from 'electron';

const appDir = fileURLToPath(new URL('..', import.meta.url));

/** A stand-in BrowserWindow, as prefs-window.test.ts's. */
function fakeWindow() {
  const calls: string[] = [];
  let closed: (() => void) | null = null;
  let destroyed = false;
  const mainFrame = { name: 'main frame' };
  const w: AboutWindowLike & { calls: string[]; userCloses(): void } = {
    id: 41,
    calls,
    webContents: { mainFrame, isDestroyed: () => destroyed },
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

const INFO: AboutInfo = { name: 'Drydock', version: '1.0.0', build: 'abc1234, 2026-12-14', license: 'MIT', notice: 'NOTICE', thirdParty: 'three' };

function setUp() {
  const made: ReturnType<typeof fakeWindow>[] = [];
  const opened: string[] = [];
  const about = new AboutWindow({
    create: () => {
      const w = fakeWindow();
      made.push(w);
      return w;
    },
    info: async () => INFO,
  });
  const ipc = fakeIpc();
  registerAboutIpc(ipc, about, { info: async () => INFO, openLink: (l) => void opened.push(l) });
  return { made, opened, about, ipc };
}

describe('the About window', () => {
  it('the About window is one window: a second open focuses it, and its channels answer only its main frame', async () => {
    const { made, opened, about, ipc } = setUp();
    about.open();
    about.open();
    expect(made).toHaveLength(1);
    expect(made[0]!.calls).toEqual(['focus']);
    const w = made[0]!;
    const fromAbout = { sender: w.webContents, senderFrame: w.webContents.mainFrame };
    expect(await ipc.invoke(ABOUT_CHANNELS.info, fromAbout)).toEqual(INFO);
    expect(ipc.channels()).toEqual([ABOUT_CHANNELS.close, ABOUT_CHANNELS.info, ABOUT_CHANNELS.open].sort());

    // Another window's call, a sub-frame's and one with no frame are refused and change nothing
    const other = { webContents: { mainFrame: {} } };
    for (const e of [{ sender: other.webContents, senderFrame: other.webContents.mainFrame }, { sender: w.webContents, senderFrame: { name: 'a sub-frame' } }, { sender: w.webContents, senderFrame: null }]) {
      await expect(ipc.invoke(ABOUT_CHANNELS.info, e), ABOUT_CHANNELS.info).rejects.toThrow(/About/);
      ipc.send(ABOUT_CHANNELS.open, e, 'chromiumLicenses');
      ipc.send(ABOUT_CHANNELS.close, e);
    }
    expect(opened).toEqual([]);
    expect(w.calls).toEqual(['focus']);

    // A minimized window is restored before it is focused
    w.calls.push('minimize');
    about.open();
    expect(w.calls.slice(-2)).toEqual(['restore', 'focus']);

    // Its own close closes it; the next open makes a new one, and the old one's calls are refused
    ipc.send(ABOUT_CHANNELS.close, fromAbout);
    expect(w.calls.at(-1)).toBe('close');
    expect(about.window).toBeNull();
    await expect(ipc.invoke(ABOUT_CHANNELS.info, fromAbout)).rejects.toThrow();
    about.open();
    expect(made).toHaveLength(2);
    // Closing from main is safe with none open
    about.close();
    about.close();
  });

  it('a link opens only by its name from the allow-list: no URL, path or other value from the page is ever opened', () => {
    const { made, opened, about, ipc } = setUp();
    about.open();
    const w = made[0]!;
    const fromAbout = { sender: w.webContents, senderFrame: w.webContents.mainFrame };
    for (const bad of ['https://example.com', 'file:///etc/passwd', 'C:/Windows', '/etc', 'toString', '__proto__', 'constructor', '', 1, null, undefined, { link: 'chromiumLicenses' }, ['chromiumLicenses']]) {
      ipc.send(ABOUT_CHANNELS.open, fromAbout, bad);
    }
    expect(opened).toEqual([]);
    for (const l of ABOUT_LINKS) ipc.send(ABOUT_CHANNELS.open, fromAbout, l);
    expect(opened).toEqual([...ABOUT_LINKS]);
    expect([...ABOUT_LINKS]).toEqual(['chromiumLicenses']);
  });

  it('aboutWindowOptions: 640 × 720, resizable, isolated and sandboxed with no Node, its own preload', () => {
    const o = aboutWindowOptions('/p/about-preload.cjs', '/i.ico');
    expect(o).toMatchObject({ title: TEXT.about.title, icon: '/i.ico', width: 640, height: 720, resizable: true });
    expect(o.webPreferences).toEqual({ preload: '/p/about-preload.cjs', contextIsolation: true, sandbox: true, nodeIntegration: false });
  });
});

describe('readAboutInfo', () => {
  let root: string;
  beforeEach(() => {
    root = mkdtempSync(join(tmpdir(), 'about-'));
  });
  afterEach(() => rmSync(root, { recursive: true, force: true }));

  it('info() reads the name, version, build and the about files; a missing notices file reads as a line saying it is missing, never a throw', async () => {
    const about = join(root, 'about');
    mkdirSync(about);
    writeFileSync(join(about, 'LICENSE'), 'MIT License text');
    writeFileSync(join(about, 'NOTICE'), 'Shores of Hazeron License text');
    writeFileSync(join(about, 'third-party-notices.txt'), 'three 0.187.0');
    // A file beside them the page never asks for by name stays unread.
    writeFileSync(join(about, 'other.txt'), 'other');
    const info = await readAboutInfo({ version: '1.0.0', build: 'abc1234, 2026-12-14', aboutDir: about });
    expect(info).toEqual({ name: TEXT.app.name, version: '1.0.0', build: 'abc1234, 2026-12-14', license: 'MIT License text', notice: 'Shores of Hazeron License text', thirdParty: 'three 0.187.0' });

    rmSync(join(about, 'third-party-notices.txt'));
    rmSync(join(about, 'NOTICE'));
    const gone = await readAboutInfo({ version: '1.0.0', build: 'x', aboutDir: about });
    expect(gone.thirdParty).toBe(TEXT.about.missing('third-party-notices.txt'));
    expect(gone.notice).toBe(TEXT.about.missing('NOTICE'));
    expect(gone.license).toBe('MIT License text');
    // No folder at all
    const none = await readAboutInfo({ version: '1.0.0', build: 'x', aboutDir: join(root, 'nowhere') });
    expect(none.license).toBe(TEXT.about.missing('LICENSE'));
  });

  it("the build id is the git short hash and the build date (UTC), 'unknown' for the hash without git", () => {
    const when = new Date(Date.UTC(2026, 11, 14, 23, 30));
    expect(buildId(() => '9484ea2d\n', when)).toBe('9484ea2d, 2026-12-14');
    expect(
      buildId(() => {
        throw new Error('git not found');
      }, when),
    ).toBe('unknown, 2026-12-14');
    expect(buildId(() => '', when)).toBe('unknown, 2026-12-14');
  });

  it('a build from a tree with uncommitted changes is marked: the hash gets a +', () => {
    const when = new Date(Date.UTC(2026, 11, 14));
    expect(buildId(() => 'e3dd9b17', when, () => ' M packages/app/src/main/main.ts\n')).toBe('e3dd9b17+, 2026-12-14');
    expect(buildId(() => 'e3dd9b17', when, () => '')).toBe('e3dd9b17, 2026-12-14');
    expect(buildId(() => 'e3dd9b17', when, () => '\n')).toBe('e3dd9b17, 2026-12-14');
    // git status failing tells nothing: no mark; no hash: no mark either
    expect(
      buildId(() => 'e3dd9b17', when, () => {
        throw new Error('no git');
      }),
    ).toBe('e3dd9b17, 2026-12-14');
    expect(buildId(() => '', when, () => ' M x')).toBe('unknown, 2026-12-14');
  });
});

describe('help.about', () => {
  it('help.about is a keyless menu action in the Help menu, in MAIN_ACTIONS, and works in an empty window', () => {
    expect(KEYMAP.find((b) => b.action === 'help.about')).toMatchObject({ group: 'Help', context: 'window', chords: [] });
    expect(MAIN_ACTIONS).toContain('help.about');
    expect(isMainAction('help.about')).toBe(true);
    expect(EMPTY_WINDOW_ACTIONS).toContain('help.about');

    const sent: string[] = [];
    for (const empty of [false, true]) {
      const help = menuTemplate({ platform: 'win32', dev: false, command: (a) => sent.push(a), keymap: KEYMAP, clip: false, empty }).find((m) => m.label === TEXT.menu.help)!
        .submenu as MenuItemConstructorOptions[];
      const item = help.find((i) => i.label === TEXT.menu.about)!;
      expect(item.enabled).not.toBe(false);
      expect(item.accelerator).toBeUndefined();
      (item.click as () => void)();
    }
    expect(sent).toEqual(['help.about', 'help.about']);

    // In a window with no tab, main opens it itself
    let shown = 0;
    const deps: EmptyWindowDeps = { openTab: () => undefined, openDialogIn: async () => undefined, preferences: () => undefined, openInNewWindowIn: async () => undefined, about: () => void shown++ };
    expect(windowAction(deps, 1 as never, 'help.about')).toBe(true);
    expect(shown).toBe(1);
  });
});

describe('the About page', () => {
  const page = (): string => readFileSync(join(appDir, 'about.html'), 'utf8');
  const code = (): string => readFileSync(join(appDir, 'src/about/about.ts'), 'utf8');
  const preload = (): string => readFileSync(join(appDir, 'src/preload/about-preload.ts'), 'utf8');

  it('has a strict CSP and loads nothing remote: no URL in the page, its code or its preload, and no link that could navigate the window', () => {
    const csp = /Content-Security-Policy" content="([^"]+)"/.exec(page())?.[1] ?? '';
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
    for (const s of [page(), code(), preload()]) {
      expect(s).not.toMatch(/https?:\/\/(?!www\.w3\.org)/);
      expect(s).not.toMatch(/\bhref\s*=|\.href\b|innerHTML|outerHTML|insertAdjacentHTML|window\.open|location\s*=/);
    }
    // The logo is the master icon, from the build folder; the embedded updater is gone.
    expect(page()).toMatch(/<img[^>]+src="\.\/build\/icon\/drydock-icon\.svg"/);
    expect(page()).toMatch(/<script type="module" src="\.\/src\/about\/about\.ts"><\/script>/);
    expect(page()).not.toContain('id="update"');
    expect(existsSync(join(appDir, 'src/about/update-row.ts'))).toBe(false);
  });

  it('the preload exposes info, open by link name and close, without updater channels, and reads no file itself', () => {
    const p = preload();
    expect(p).toMatch(/exposeInMainWorld\('drydockAbout'/);
    expect(p).not.toMatch(/\bfs\b|readFile|require\(/);
    for (const c of ['info', 'open', 'close']) expect(p).toContain(`ABOUT_CHANNELS.${c}`);
    expect(p).not.toMatch(/updateCall|onUpdate|updateChanged|ABOUT_CHANNELS\.update\b/);
  });
});
