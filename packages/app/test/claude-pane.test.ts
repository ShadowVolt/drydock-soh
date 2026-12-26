// SPDX-License-Identifier: MIT
// The Claude pane's rules that no compiler holds: what a link may be, which program runs and with what, what a paste may
// carry, who main listens to. The terminal itself, and node-pty, are only seen in the running app.
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir, type release } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanPaste, onlyAsks } from '../src/claude/guard';
import { linksIn } from '../src/claude/links';
import { parentIn, treeOf } from '../src/main/claude-end';
import { claudeEnv, findClaude } from '../src/main/claude-find';
import { linkTarget, pathTarget, webTarget } from '../src/main/claude-links';
import { KeptOutput } from '../src/main/claude-output';
import type { ClaudePaneDeps } from '../src/main/claude-pane';
import { CLAUDE_CHANNELS } from '../src/shared/claude-pane';
import { asWin } from '../src/main/tabs';
import { TEXT } from '../src/shared/text';

class FakeContents {
  mainFrame = { name: 'main frame' };
  on(): void {}
  loadFile(): Promise<void> {
    return Promise.resolve();
  }
  isDestroyed(): boolean {
    return false;
  }
  isCrashed(): boolean {
    return false;
  }
  isFocused(): boolean {
    return false;
  }
  focus(): void {}
  close(): void {}
  sent: unknown[][] = [];
  send(...a: unknown[]): void {
    this.sent.push(a);
  }
}
vi.mock('electron', () => ({
  app: { on: () => undefined, accessibilitySupportEnabled: false },
  shell: { beep: () => undefined },
  Menu: {},
  BrowserWindow: class {},
  WebContentsView: class {
    webContents = new FakeContents();
    setBackgroundColor(): void {}
  },
}));
const system = vi.hoisted(() => ({ release: '10.0.19045' }));
vi.mock('node:os', async (real) => ({ ...(await real<{ release: typeof release }>()), release: () => system.release }));
const { ClaudePanes, readerStarts } = await import('../src/main/claude-pane');

const WIN = { base: 'C:\\Ships\\Mine', home: 'C:\\Home', platform: 'win32' as const };

describe('what a link in the pane may be', () => {
  it('a web address: http and https alone, no name before the host, the host in plain ASCII, nothing invisible', () => {
    expect(webTarget('https://example.com/a?b=1')).toBe('https://example.com/a?b=1');
    // A Cyrillic a in "example".
    expect(webTarget('https://ex\u0430mple.com/')).toMatch(/^https:\/\/xn--/);
    for (const t of ['javascript:alert(1)', 'ms-settings:x', 'file:///C:/a.txt', 'https://good.example@bad.example/', 'https://a.example/\u202etxt.exe']) expect(webTarget(t), t).toBeNull();
  });

  it('a path: from the folder Claude started in; never another computer, a device, a stream, or a drive without its root', () => {
    expect(pathTarget('sub/ship.SoH', WIN)).toBe('C:\\Ships\\Mine\\sub\\ship.SoH');
    expect(pathTarget('~/a.txt', WIN)).toBe('C:\\Home\\a.txt');
    expect(pathTarget('/c/Ships/a.ts:12:3', WIN)).toBe('C:\\Ships\\a.ts');
    expect(pathTarget('file:///C:/Ships/a%20b.txt', WIN)).toBe('C:\\Ships\\a b.txt');
    for (const t of ['\\\\host\\share\\a.png', '//host/share/a.png', 'file://host/share/a.png', '\\\\?\\C:\\a.png', '\\\\.\\pipe\\x', 'C:a.txt', 'C:\\a.txt:hidden', 'vscode://file/c', 'C:\\a\u202egnp.exe']) expect(pathTarget(t, WIN), t).toBeNull();
    const share = { ...WIN, base: '\\\\nas\\ships\\mine' };
    expect(pathTarget('a.png', share)).toBe('\\\\nas\\ships\\mine\\a.png');
    expect(pathTarget('..\\..\\..\\a.png', share)).toBe('\\\\nas\\ships\\a.png');
    expect(pathTarget('\\\\other\\ships\\a.png', share)).toBeNull();
  });

  describe('on the disk', () => {
    let dir = '';
    beforeEach(() => {
      dir = realpathSync(mkdtempSync(join(tmpdir(), 'drydock-links-')));
    });
    afterEach(() => rmSync(dir, { recursive: true, force: true }));

    it('only a design, a few pictures and plain text open; a program, a script and a page are only shown in their folder', async () => {
      const at = { base: dir, home: dir, platform: process.platform };
      const kinds = { 'a.SoH': 'design', 'a.png': 'picture', 'a.md': 'text', 'a.exe': 'show', 'a.png.cmd': 'show', 'a.js': 'show', 'a.html': 'show', 'a.svg': 'show', 'a.lnk': 'show', 'a.url': 'show', 'a.desktop': 'show', noend: 'show' } as const;
      for (const [name, what] of Object.entries(kinds)) {
        writeFileSync(join(dir, name), '');
        expect(await linkTarget(name, at), name).toEqual({ what, target: join(dir, name) });
      }
      mkdirSync(join(dir, 'sub'));
      expect(await linkTarget('sub', at)).toEqual({ what: 'folder', target: join(dir, 'sub') });
      expect(await linkTarget('gone.png', at)).toBeNull();
    });
  });

  it('the page proposes addresses without the sentence round them, and a ship by its whole name first', () => {
    const texts = (line: string): string[] => linksIn(line).map((f) => f[0]!.text);
    expect(texts('See (https://example.com/a_(b)), then src/a.ts:3.')).toEqual(['https://example.com/a_(b)', 'src/a.ts:3']);
    expect(texts('Saved C:\\My Ships\\Rio Two.SoH now')).toEqual(['C:\\My Ships\\Rio Two.SoH']);
    expect(linksIn('Saved Rio Two.SoH')[0]!.map((r) => r.text)).toEqual(['Saved Rio Two.SoH', 'Rio Two.SoH', 'Two.SoH']);
    expect(texts('nothing here, 1.5 m high')).toEqual([]);
  });
});

describe('what the terminal and a paste may do', () => {
  it('a paste carries no control character, and no line break where it would be Enter', () => {
    expect(cleanPaste('a\x1b[201~rm\r\nb\tc\x07\x9b', true)).toBe('a[201~rm\nb\tc');
    expect(cleanPaste('yes\nrm -rf\n', false)).toBe('yes rm -rf');
  });

  it('colors may be asked for, never set', () => {
    expect(onlyAsks(11, '?')).toBe(true);
    expect(onlyAsks(4, '1;?')).toBe(true);
    for (const [n, d] of [[11, '#222428'], [10, '?;red'], [4, '1;red'], [4, '1;?;2;red']] as const) expect(onlyAsks(n, d), d).toBe(false);
  });

  it('what a page loaded anew gets has the modes set long before, also one cut in two', () => {
    const k = new KeptOutput(10);
    k.add('\x1b[?20');
    k.add('04h');
    k.add('0123456789');
    expect(k.again()).toBe('\x1b[?2004h0123456789\x1b[?2004h');
    k.clear();
    expect(k.again()).toBe('');
  });
});

describe('the program', () => {
  const find = (files: Record<string, string>, env: Record<string, string>, platform: NodeJS.Platform = 'win32') =>
    findClaude({ platform, env, home: platform === 'win32' ? 'C:\\Home' : '/home/me', isProgram: (p) => p in files, read: (p) => files[p] ?? null });

  it('is found on PATH and in the installers\' folders, never in a relative one or as the desktop app\'s alias', () => {
    expect(find({ 'C:\\Home\\.local\\bin\\claude.exe': '' }, { Path: 'C:\\Windows' })).toEqual({ file: 'C:\\Home\\.local\\bin\\claude.exe', args: [] });
    expect(find({ 'claude.exe': '', '.\\claude.exe': '', 'C:\\L\\Microsoft\\WindowsApps\\claude.exe': '' }, { PATH: '.;;C:\\L\\Microsoft\\WindowsApps' })).toBeNull();
    expect(find({ '/home/me/.local/bin/claude': '' }, {}, 'linux')).toEqual({ file: '/home/me/.local/bin/claude', args: [] });
  });

  it("an npm installation's claude.cmd is never run: what it would start is", () => {
    const dir = 'C:\\npm\\node_modules\\@anthropic-ai\\claude-code';
    const at = (bin: string) => ({ 'C:\\npm\\claude.cmd': '', [`${dir}\\package.json`]: JSON.stringify({ bin: { claude: bin } }) });
    expect(find({ ...at('bin/claude.exe'), [`${dir}\\bin\\claude.exe`]: '' }, { PATH: 'C:\\npm' })).toEqual({ file: `${dir}\\bin\\claude.exe`, args: [] });
    expect(find({ ...at('cli.js'), [`${dir}\\cli.js`]: '', 'C:\\node\\node.exe': '' }, { PATH: 'C:\\npm;C:\\node' })).toEqual({ file: 'C:\\node\\node.exe', args: [`${dir}\\cli.js`] });
    expect(find({ ...at('..\\..\\..\\x.exe'), 'C:\\npm\\x.exe': '' }, { PATH: 'C:\\npm' })).toBeNull();
  });

  it("gets the user's environment without another session's marks, Drydock's own, or an AppImage's folders", () => {
    const env = claudeEnv({ HOME: '/h', CLAUDECODE: '1', CLAUDE_CONFIG_DIR: '/c', ELECTRON_RUN_AS_NODE: '1', DRYDOCK_USER_DATA: 'x', APPDIR: '/tmp/.mount_a', PATH: '/tmp/.mount_a/usr/bin:/usr/bin', LD_LIBRARY_PATH: '/tmp/.mount_a/usr/lib' }, 'linux', { MORE: '1' });
    expect(env).toEqual({ HOME: '/h', CLAUDE_CONFIG_DIR: '/c', PATH: '/usr/bin', MORE: '1', TERM: 'xterm-256color', COLORTERM: 'truecolor', TERM_PROGRAM: 'Drydock' });
  });

  it('ends with everything under it, whatever their names', () => {
    expect(parentIn('42 (a) b (c)) S 7 42 42 0')).toBe(7);
    expect(treeOf(5, new Map([[5, 1], [6, 5], [7, 6], [8, 1]]))).toEqual([5, 6, 7]);
  });
});

describe('who main listens to', () => {
  it("only a pane's own main frame; and a link opens only once its target was told", async () => {
    const opened: string[] = [];
    const deps = {
      attach: () => undefined, detach: () => undefined, changed: () => undefined, leave: () => undefined, wire: () => undefined,
      height: { read: () => 260, save: () => undefined }, told: { read: () => false, save: () => undefined }, connects: () => false,
      openWeb: (url: string) => void opened.push(url), log: () => undefined,
    } as unknown as ClaudePaneDeps;
    const panes = new ClaudePanes(deps);
    const on = new Map<string, (e: unknown, ...a: unknown[]) => unknown>();
    const ipc = { on: (c: string, fn: never) => void on.set(c, fn), handle: (c: string, fn: never) => void on.set(c, fn) };
    panes.register(ipc as unknown as Electron.IpcMain);
    const win = asWin(1);
    panes.toggle(win);
    const wc = panes.shown(win)!.view.webContents;
    const own = { sender: wc, senderFrame: wc.mainFrame };
    const url = 'https://example.com/';
    const settle = (): Promise<void> => new Promise((r) => setTimeout(r, 0));

    on.get(CLAUDE_CHANNELS.open)!(own, url);
    await settle();
    expect(opened).toEqual([]);
    await expect(on.get(CLAUDE_CHANNELS.target)!({ sender: wc, senderFrame: {} }, url)).rejects.toThrow();
    expect(await on.get(CLAUDE_CHANNELS.target)!(own, url)).toEqual({ what: 'web', target: url });
    on.get(CLAUDE_CHANNELS.open)!({ sender: {}, senderFrame: wc.mainFrame }, url);
    on.get(CLAUDE_CHANNELS.open)!(own, url);
    await settle();
    expect(opened).toEqual([url]);
    // The ship plays: the pane is out of sight, and comes back after it. Called meanwhile, it stays.
    panes.setAside(win, true);
    expect(panes.shown(win)).toBeNull();
    panes.setAside(win, false);
    expect(panes.shown(win)).not.toBeNull();
    panes.setAside(win, true);
    panes.toggle(win);
    expect(panes.shown(win)).not.toBeNull();
    panes.setAside(win, false);
    // It has the keys: the same key hides it.
    panes.toggle(win);
    expect(panes.shown(win)).toBeNull();
  });
});

describe('starting Claude', () => {
  /** A pane whose intro was read, with the connection `on`; Claude itself never starts, as node-pty's folder isn't there. */
  const pane = (on: boolean, more: Partial<ClaudePaneDeps> = {}) => {
    const logged: string[] = [];
    const did = { on, tries: 0 };
    const deps = {
      attach: () => undefined, detach: () => undefined, changed: () => undefined, leave: () => undefined, wire: () => undefined,
      height: { read: () => 260, save: () => undefined }, told: { read: () => true, save: () => undefined },
      aiProvider: { read: () => 'claude', save: () => undefined },
      connects: () => did.on,
      ptyFolder: () => {
        did.tries++;
        throw new Error('no node-pty here');
      },
      log: (m: string) => void logged.push(m), ...more,
    } as unknown as ClaudePaneDeps;
    const panes = new ClaudePanes(deps);
    const on_ = new Map<string, (e: unknown, ...a: unknown[]) => unknown>();
    panes.register({ on: (c: string, fn: never) => void on_.set(c, fn), handle: () => undefined } as unknown as Electron.IpcMain);
    panes.toggle(asWin(1));
    const wc = panes.shown(asWin(1))!.view.webContents as unknown as FakeContents;
    // The page is there, and is told each state from here on.
    const p = [...(panes as unknown as { panes: Map<unknown, { loaded: boolean; state: { is: string; why?: string } }> }).panes.values()][0]!;
    const say = (channel: string, ...a: unknown[]): void => void on_.get(channel)!({ sender: wc, senderFrame: wc.mainFrame }, ...a);
    return { p, say, did, logged };
  };

  it('with the connection turned off since, says first that a start turns it on again', () => {
    const { p, say, did } = pane(false);
    expect(p.state.is).toBe('intro');
    say(CLAUDE_CHANNELS.size, 80, 24);
    expect(p.state.is).toBe('intro');
    say(CLAUDE_CHANNELS.start);
    expect(p.state.is).not.toBe('intro');
    // Allowed and not connected yet: the next try asks nothing again.
    say(CLAUDE_CHANNELS.start);
    expect(p.state.is).not.toBe('intro');
    // On, and turned off while the pane says that Claude ended.
    const later = pane(true);
    expect(later.p.state.is).toBe('starting');
    later.did.on = false;
    later.p.state = { is: 'ended' };
    later.say(CLAUDE_CHANNELS.start);
    expect(later.p.state.is).toBe('intro');
    expect(did.on).toBe(false);
  });

  it("a setting that can't be saved stops neither the start nor the drag of the edge", () => {
    const save = (): void => {
      throw new Error('locked');
    };
    const { p, say, logged } = pane(true, { told: { read: () => false, save }, height: { read: () => 260, save } });
    say(CLAUDE_CHANNELS.start);
    expect(p.state.is).not.toBe('intro');
    say(CLAUDE_CHANNELS.height, 300, true);
    expect(logged.filter((m) => m.includes('locked'))).toHaveLength(2);
  });

  it.runIf(process.platform === 'win32')("a reading thread of node-pty's that hangs, breaks or has no file is a sentence in the pane, never a wait without end", async () => {
    const folder = mkdtempSync(join(tmpdir(), 'drydock-reader-'));
    const file = join(folder, 'lib', 'worker', 'conoutSocketWorker.js');
    mkdirSync(join(folder, 'lib', 'worker'), { recursive: true });
    const spawned = vi.fn();
    const g = globalThis as { spawned?: () => void };
    g.spawned = spawned;
    try {
      writeFileSync(file, 'setInterval(() => undefined, 1000);');
      await expect(readerStarts(folder, 300)).rejects.toThrow('300 ms');
      // As node-pty's own begins: it opens the output, then says so.
      writeFileSync(file, "const { workerData, parentPort } = require('node:worker_threads'); require('node:net').connect(workerData.conoutPipeName, () => parentPort.postMessage(1));");
      await readerStarts(folder);
      // A whole start, with a node-pty that would hold main in its spawn, and a Claude that is there.
      writeFileSync(file, "throw new Error('broken')");
      writeFileSync(join(folder, 'package.json'), '{ "main": "index.js" }');
      writeFileSync(join(folder, 'index.js'), "exports.spawn = () => { globalThis.spawned(); throw new Error('spawned'); };");
      writeFileSync(join(folder, 'claude.exe'), '');
      vi.stubEnv('PATH', folder);
      const { p, say } = pane(true, { ptyFolder: () => folder, connect: async () => undefined, environment: async () => null, folder: () => folder, mcpConfig: '{}' });
      say(CLAUDE_CHANNELS.size, 80, 24);
      await vi.waitFor(() => expect(p.state).toEqual({ is: 'failed', why: TEXT.claudePane.noReader }), 5000);
      expect(spawned).not.toHaveBeenCalled();
      // The file is free again: the next start gets as far as the spawn.
      writeFileSync(file, "const { workerData, parentPort } = require('node:worker_threads'); require('node:net').connect(workerData.conoutPipeName, () => parentPort.postMessage(1));");
      say(CLAUDE_CHANNELS.start);
      await vi.waitFor(() => expect(spawned).toHaveBeenCalledOnce(), 5000);
    } finally {
      vi.unstubAllEnvs();
      delete g.spawned;
      rmSync(folder, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
    }
  });

  it.runIf(process.platform === 'win32')('says in words that the pane needs a newer Windows, before it looks for anything', () => {
    system.release = '10.0.17763';
    try {
      const { p, say, did } = pane(true);
      say(CLAUDE_CHANNELS.size, 80, 24);
      expect(p.state).toEqual({ is: 'failed', why: TEXT.claudePane.oldWindows });
      expect(did.tries).toBe(0);
    } finally {
      system.release = '10.0.19045';
    }
  });

  it('auto-detects antigravity when only agy is installed, and falls back to claude otherwise', () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-auto-'));
    try {
      const bin = process.platform === 'win32' ? 'agy.exe' : 'agy';
      writeFileSync(join(dir, bin), '', { mode: 0o755 });
      vi.stubEnv('PATH', dir);
      vi.stubEnv('LOCALAPPDATA', dir);
      vi.stubEnv('APPDATA', dir);
      vi.stubEnv('USERPROFILE', dir);
      vi.stubEnv('HOME', dir);
      const { p } = pane(true, { aiProvider: undefined });
      expect((p as unknown as { provider: string }).provider).toBe('antigravity');
      // Without the plugin installed, auto-selected Antigravity shows intro rather than silently installing.
      expect(p.state.is).toBe('intro');
    } finally {
      vi.unstubAllEnvs();
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('switching to Antigravity without the plugin installed shows intro and never writes plugin files silently', () => {
    const root = mkdtempSync(join(tmpdir(), 'drydock-ag-switch-'));
    const home = join(root, 'home');
    const launcher = join(root, 'drydock-mcp-app.cjs');
    const logoSource = join(root, 'logo.svg');
    mkdirSync(home, { recursive: true });
    writeFileSync(launcher, '');
    writeFileSync(join(root, 'drydock-mcp-app-core.cjs'), '');
    writeFileSync(logoSource, '<svg/>');
    const saved: string[] = [];
    try {
      const { p, say } = pane(true, {
        aiProvider: { read: () => 'claude', save: (pr) => void saved.push(pr) },
        antigravityPlugin: { home, packaged: true, execPath: 'C:\\Drydock.exe', launcher, logoSource, platform: 'win32' },
      });
      say(CLAUDE_CHANNELS.provider, 'antigravity');
      expect((p as unknown as { provider: string }).provider).toBe('antigravity');
      expect(saved).toEqual(['antigravity']);
      expect(p.state).toEqual({ is: 'intro' });
      expect(existsSync(join(home, '.gemini', 'config', 'plugins', 'drydock', 'plugin.json'))).toBe(false);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it('switching providers stops an active process and transitions cleanly; Start installs plugin and spawns agy with zero extra args', async () => {
    const root = mkdtempSync(join(tmpdir(), 'drydock-ag-start-'));
    const home = join(root, 'home');
    const launcher = join(root, 'drydock-mcp-app.cjs');
    const logoSource = join(root, 'logo.svg');
    const ptyDir = join(root, 'pty');
    mkdirSync(home, { recursive: true });
    mkdirSync(join(ptyDir, 'lib', 'worker'), { recursive: true });
    writeFileSync(launcher, 'app');
    writeFileSync(join(root, 'drydock-mcp-app-core.cjs'), 'core');
    writeFileSync(join(root, 'drydock-mcp-app.json'), '{"tools":[]}');
    writeFileSync(logoSource, '<svg/>');
    writeFileSync(
      join(ptyDir, 'lib', 'worker', 'conoutSocketWorker.js'),
      "const { workerData, parentPort } = require('node:worker_threads'); require('node:net').connect(workerData.conoutPipeName, () => parentPort.postMessage(1));",
    );
    const bin = process.platform === 'win32' ? 'agy.exe' : 'agy';
    writeFileSync(join(root, bin), '', { mode: 0o755 });
    const calls: { file: string; args: string[]; env: Record<string, string> }[] = [];
    const g = globalThis as { agCalls?: typeof calls };
    g.agCalls = calls;
    writeFileSync(join(ptyDir, 'package.json'), '{ "main": "index.js" }');
    writeFileSync(
      join(ptyDir, 'index.js'),
      "exports.spawn = (file, args, opts) => { globalThis.agCalls.push({ file, args, env: opts.env }); return { pid: 999999, onData: () => {}, onExit: () => {}, write: () => {}, resize: () => {}, pause: () => {}, resume: () => {} }; };",
    );
    try {
      vi.stubEnv('PATH', root);
      vi.stubEnv('ANTIGRAVITY_CSRF_TOKEN', 'strip-me');
      vi.stubEnv('GEMINI_API_KEY', 'keep-me');
      vi.stubEnv('NODE_OPTIONS', '--no-experimental-fetch');
      const connect = vi.fn(async () => undefined);
      const { p, say } = pane(true, {
        aiProvider: { read: () => 'claude', save: () => undefined },
        antigravityPlugin: { home, packaged: true, execPath: process.execPath, launcher, logoSource, platform: process.platform },
        ptyFolder: () => ptyDir,
        connect,
        environment: async () => null,
        folder: () => root,
        mcpConfig: '{}',
      });
      say(CLAUDE_CHANNELS.provider, 'antigravity');
      expect(p.state).toEqual({ is: 'intro' });
      say(CLAUDE_CHANNELS.start);
      await vi.waitFor(() => expect(p.state).toEqual({ is: 'running' }), 5000);
      expect(connect).toHaveBeenCalledOnce();
      expect(existsSync(join(home, '.gemini', 'config', 'plugins', 'drydock', 'plugin.json'))).toBe(true);
      expect(calls).toHaveLength(1);
      expect(calls[0]!.args).toEqual([]);
      expect(calls[0]!.env.ANTIGRAVITY_CSRF_TOKEN).toBeUndefined();
      expect(calls[0]!.env.NODE_OPTIONS).toBeUndefined();
      expect(calls[0]!.env.GEMINI_API_KEY).toBe('keep-me');
      // Switching back while running stops the active process cleanly.
      say(CLAUDE_CHANNELS.provider, 'claude');
      expect((p as unknown as { provider: string }).provider).toBe('claude');
      expect((p as unknown as { pty: unknown }).pty).toBeNull();
    } finally {
      vi.unstubAllEnvs();
      delete g.agCalls;
      rmSync(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
    }
  });
});
