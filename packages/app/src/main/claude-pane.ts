// SPDX-License-Identifier: MIT
// The Claude pane: one a window, docked at its bottom, the same over all its tabs. It runs the user's own Claude Code,
// unchanged, in a pseudoterminal of main's, connected to this Drydock by --mcp-config, and draws it with a page of its
// own (claude.html) that can start nothing. Drydock never sees or handles the login. What the terminal prints may be a
// stranger's text (a ship's description): links show their whole target, and nothing on the disk is ever run.
//
// The page is sandboxed, has no Node, and its rules (claude.html) let it load nothing but its own files. All it can say
// is in ClaudePaneBridge; main answers only the main frame of a pane's own page, for that pane's window, and checks each
// value. What the terminal's escape sequences may do is the page's to stop (src/claude/terminal.ts), what a link may open
// is claude-links.ts, which program runs claude-find.ts, and how it ends claude-end.ts.
//
// Neither terminal text nor addresses go to the log: it can be sent with a bug report.
//
// Prior art: VS Code's terminal (Ctrl+`, the pseudoterminal in another process than the page, output held back while the
// page has too much of it undrawn: https://xtermjs.org/docs/guides/flowcontrol/).
import { app, Menu, shell, WebContentsView, type IpcMainEvent, type IpcMainInvokeEvent, type WebContents } from 'electron';
import type { IPty } from 'node-pty';
import { randomUUID } from 'node:crypto';
import { statSync } from 'node:fs';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
import { homedir, release } from 'node:os';
import { join } from 'node:path';
import { Worker } from 'node:worker_threads';
import { CLAUDE_CHANNELS, PANE_HEIGHTS, type AiProvider, type ClaudePaneState, type InstalledAgents, type PaneLook, type PaneTarget } from '../shared/claude-pane';
import { TEXT } from '../shared/text';
import { antigravityPluginDir, antigravityPluginStatus, installAntigravityPlugin, type AntigravityPluginOpts, type AntigravityPluginStatus } from './antigravity-plugin';
import { endTree } from './claude-end';
import { agyEnv, claudeEnv, detectInstalledAgents, findAgent, ON_DISK, type FindDeps } from './claude-find';
import { linkTarget } from './claude-links';
import { KeptOutput } from './claude-output';
import type { WinId } from './tabs';
import { APP_BACKGROUND } from './window-show';

/** Where each assistant CLI is installed from; the page that says how. */
const INSTALL_PAGES: Readonly<Record<AiProvider, string>> = {
  claude: 'https://code.claude.com/docs/en/setup',
  antigravity: 'https://antigravity.google/docs/cli/reference',
};
/** Characters sent to the page and not drawn yet: over the first the process is held back, under the second it goes on. */
const HOLD_AT = 400_000;
const GO_ON_AT = 100_000;
/** The longest text one message of the page may type (a paste). */
const LONGEST_INPUT = 4 * 1024 * 1024;
/** A page that stops this often within a minute isn't loaded again by itself. */
const STOPS_IN_A_MINUTE = 3;
/** The least time between two bells, ms: what is printed may ring as often as it likes. */
const BELL_EVERY = 2000;
/** The first Windows 10 build (1903) on which node-pty uses Windows' own console: before it, it takes winpty, which isn't in the package. */
const FIRST_BUILD = 18309;
/** Windows' build number, or null elsewhere. */
const windowsBuild = (): number | null => (process.platform === 'win32' ? Number(release().split('.')[2]) || null : null);
/** The links whose target the page was told, kept a window. */
const TOLD_LINKS = 200;

export interface ClaudePaneDeps {
  /** claude.html and claude-preload.cjs. */
  page: string;
  preload: string;
  /** node-pty's own folder: in the package the one in app.asar.unpacked. Throws when it isn't there. */
  ptyFolder(): string;
  /** Puts `view` on window `win`, over its tabs and under a question, or takes it off. */
  attach(win: WinId, view: WebContentsView): void;
  detach(win: WinId, view: WebContentsView): void;
  /** The pane showed, hid or has another height: main lays the window out again. */
  changed(win: WinId): void;
  /** Lets the keys go back to the shown tab, after the pane hid. */
  leave(win: WinId): void;
  /** The pane's page as it is made: main adds its key and focus listeners. */
  wire(win: WinId, wc: WebContents): void;
  height: { read(): number; save(px: number): void };
  /** Whether the intro was read (Settings.claudePaneTold). */
  told: { read(): boolean; save(): void };
  /** Default provider preference (Settings.aiProvider); null means auto-detect. */
  aiProvider?: { read(): AiProvider | null; save(provider: AiProvider): void };
  /** Toggleable Antigravity plugin configuration; required to install/update when launching Antigravity. */
  antigravityPlugin?: AntigravityPluginOpts;
  /** Whether Let Claude Code connect is on. */
  connects(): boolean;
  /** Switches the MCP endpoint on when it is off; rejects with why it couldn't start. */
  connect(): Promise<void>;
  /** This install's server, as --mcp-config takes it (mcp-endpoint.ts mcpJsonEntry). */
  mcpConfig: string;
  /** Where Claude starts: the window's project folder, else the user's documents. Never a ship's own folder: it may be an unpacked download, with settings in it that Claude Code would take for the user's. */
  folder(win: WinId): string;
  /** More variables for the process (usage-tokens.ts), or null. */
  environment(session: string): Promise<Record<string, string> | null>;
  /** Links, by what they are; each path is absolute and was looked at just before. */
  openDesign(win: WinId, path: string): void;
  openPicture(path: string): void;
  openText(path: string): void;
  openFolder(path: string): void;
  showInFolder(path: string): void;
  openWeb(url: string): void;
  log(m: string): void;
}

/**
 * node-pty, from the unpacked folder. It must be required by that path: its Windows half starts a worker thread from a
 * file beside itself, and a thread can't start from inside app.asar. It is loaded at the first start of a pane, so a
 * PC it doesn't load on still runs Drydock.
 */
export function loadPty(folder: string): typeof import('node-pty') {
  return createRequire(join(folder, 'package.json'))(folder) as typeof import('node-pty');
}

/**
 * Tries node-pty's reading thread on a pipe of our own; rejects when it isn't up within `ms`. On Windows node-pty's spawn
 * holds main until that thread has opened the output, with no limit and no word: with its file missing, broken or held by
 * a virus scanner, all of Drydock would hang, unsaved ships included.
 */
export async function readerStarts(folder: string, ms = 10_000): Promise<void> {
  const pipe = `\\\\.\\pipe\\drydock-reader-${randomUUID()}`;
  const server = createServer((s) => void s.on('error', () => undefined));
  let thread: Worker | undefined;
  let late: NodeJS.Timeout | undefined;
  try {
    await new Promise<void>((done, fail) => {
      late = setTimeout(() => fail(new Error(`not up after ${ms} ms`)), ms);
      server.on('error', fail);
      server.listen(pipe, () => {
        thread = new Worker(join(folder, 'lib', 'worker', 'conoutSocketWorker.js'), { workerData: { conoutPipeName: pipe } });
        thread.on('error', fail);
        thread.on('exit', () => fail(new Error('it ended at once')));
        thread.on('message', () => done());
      });
    });
  } finally {
    clearTimeout(late);
    // Not waited for: a thread that hangs may not end either.
    void thread?.terminate();
    server.close();
  }
}

/** One window's pane. */
interface Pane {
  readonly win: WinId;
  readonly view: WebContentsView;
  readonly kept: KeptOutput;
  /** What each link text was said to open, as shown to the user. */
  readonly told: Map<string, string>;
  shown: boolean;
  /** It would show, but the ship plays in its window (setAside). */
  aside: boolean;
  /** The pane had the window's keys last. */
  keys: boolean;
  height: number;
  provider: AiProvider;
  installed: InstalledAgents;
  state: ClaudePaneState;
  /** The page is there and listens. */
  loaded: boolean;
  /** Claude starts once the page says how large the terminal is. */
  startAtSize: boolean;
  /** The user chose Start Claude under the words that say it turns the connection on, and it hasn't been turned on since. */
  mayConnect: boolean;
  cols: number;
  rows: number;
  pty: IPty | null;
  session: string | null;
  /** The folder Claude was started in. */
  folder: string;
  waiting: string[];
  flush: ReturnType<typeof setImmediate> | null;
  undrawn: number;
  held: boolean;
  stops: number[];
  bellAt: number;
  gone: boolean;
}

/** What of node-pty's insides is needed to keep a fault of its helpers from ending Drydock (package.json pins 1.1.0). */
interface PtyInsides {
  on?(event: 'error', fn: (e: unknown) => void): void;
  _agent?: { readonly exitCode?: number; _inSocket?: NodeJS.EventEmitter; _conoutSocketWorker?: { _worker?: NodeJS.EventEmitter; dispose?(): void } };
}

const messageOf = (e: unknown): string => (e instanceof Error ? e.message : String(e));
const isCount = (n: unknown, least: number, most: number): n is number => typeof n === 'number' && Number.isInteger(n) && n >= least && n <= most;
const isFolder = (path: string): boolean => {
  try {
    return statSync(path).isDirectory();
  } catch {
    return false;
  }
};

export class ClaudePanes {
  private readonly panes = new Map<WinId, Pane>();
  /** The one try of node-pty's reading thread (readerStarts), on Windows; after a failure the next start tries anew. */
  private reader: Promise<void> | null = null;

  constructor(readonly d: ClaudePaneDeps) {}

  /** Shows the pane of window `win` and gives it the keys, or hides it when it has them. */
  toggle(win: WinId): void {
    const p = this.panes.get(win) ?? this.make(win);
    if (p.shown && p.keys) return this.hide(p);
    if (!p.shown || p.aside) {
      p.shown = true;
      p.aside = false; // called while the ship plays, it stays
      // The page stopped too often and was left alone: asked for by hand, it gets another try.
      if (p.view.webContents.isCrashed()) this.load(p);
      this.d.attach(win, p.view);
      this.d.changed(win);
    }
    p.keys = true;
    p.view.webContents.focus();
  }

  /** The ship in window `win` begins to play (`on`), which wants the whole window, or is done: the pane goes out of sight and comes back, with Claude at work as before. The keys stay with the ship. The caller lays the window out. */
  setAside(win: WinId, on: boolean): void {
    const p = this.panes.get(win);
    if (!p?.shown || p.aside === on || p.view.webContents.isDestroyed()) return;
    p.aside = on;
    if (!on) return this.d.attach(win, p.view);
    p.keys = false;
    this.d.detach(win, p.view);
  }

  /** The pane's view and height while it shows, for the window's layout; null while it is hidden or there is none. */
  shown(win: WinId): { view: WebContentsView; height: number } | null {
    const p = this.panes.get(win);
    return p?.shown && !p.aside ? { view: p.view, height: p.height } : null;
  }

  /** The id Drydock gave the Claude session that runs in window `win`'s pane (--session-id), or null while none runs. */
  session(win: WinId): string | null {
    const p = this.panes.get(win);
    return p && p.provider === 'claude' ? p.session : null;
  }

  /** Whether Claude runs in any pane, shown or hidden. */
  get running(): boolean {
    return [...this.panes.values()].some((p) => p.pty !== null);
  }

  /** Gives the pane the keys when it had them last and shows; false otherwise. For after a dialog, a click on the strip and the window's return. */
  takeKeys(win: WinId): boolean {
    const p = this.panes.get(win);
    if (!p?.shown || p.aside || !p.keys || p.view.webContents.isDestroyed() || p.view.webContents.isCrashed()) return false;
    if (!p.view.webContents.isFocused()) p.view.webContents.focus();
    return true;
  }

  /** A tab's page of window `win` took the keys: the pane no longer had them last. */
  tabHasKeys(win: WinId): void {
    const p = this.panes.get(win);
    if (p) p.keys = false;
  }

  /** Window `win` closed: its Claude ends, with every process it started. */
  drop(win: WinId): void {
    const p = this.panes.get(win);
    if (!p) return;
    this.panes.delete(win);
    p.gone = true;
    p.shown = false;
    this.stop(p);
    if (!p.view.webContents.isDestroyed()) p.view.webContents.close();
  }

  /** Connects CLAUDE_CHANNELS. */
  register(ipc: Electron.IpcMain): void {
    const C = CLAUDE_CHANNELS;
    const on = (channel: string, fn: (p: Pane, ...args: unknown[]) => void): void => {
      ipc.on(channel, (e, ...args: unknown[]) => {
        const p = this.paneOf(e);
        if (p) fn(p, ...args);
      });
    };
    on(C.start, (p) => {
      if (p.state.is === 'intro') p.mayConnect = true;
      // Turned off since, or Antigravity plugin removed/not yet installed: show the intro first.
      else if (p.pty === null && !p.mayConnect && (!this.d.connects() || (p.provider === 'antigravity' && !this.agStatus().installed))) return this.say(p, { is: 'intro' });
      this.keep(() => this.d.told.save());
      void this.start(p);
    });
    on(C.input, (p, data) => {
      if (typeof data === 'string' && data.length <= LONGEST_INPUT) p.pty?.write(data);
    });
    on(C.size, (p, cols, rows) => {
      if (!isCount(cols, 2, 2000) || !isCount(rows, 1, 1000)) return;
      this.resize(p, cols, rows);
      if (!p.startAtSize) return;
      p.startAtSize = false;
      void this.start(p);
    });
    on(C.height, (p, px, done) => {
      if (typeof px !== 'number' || !Number.isFinite(px)) return;
      p.height = Math.round(Math.min(Math.max(px, PANE_HEIGHTS.least), PANE_HEIGHTS.most));
      this.d.changed(p.win);
      if (done === true) this.keep(() => this.d.height.save(p.height));
    });
    on(C.drawn, (p, chars) => {
      if (!isCount(chars, 0, Number.MAX_SAFE_INTEGER)) return;
      p.undrawn = Math.max(0, p.undrawn - chars);
      this.holdOrGoOn(p);
    });
    on(C.bell, (p) => {
      const now = Date.now();
      if (now - p.bellAt < BELL_EVERY) return;
      p.bellAt = now;
      shell.beep();
    });
    on(C.open, (p, text) => {
      if (typeof text === 'string') void this.open(p, text).catch((e: unknown) => this.d.log(`a link in the Claude pane couldn't be opened: ${messageOf(e)}`));
    });
    on(C.install, (p) => this.d.openWeb(INSTALL_PAGES[p.provider]));
    on(C.provider, (p, next) => {
      if (next !== 'claude' && next !== 'antigravity') return;
      if (p.provider === next) return;
      this.stop(p);
      p.provider = next;
      p.mayConnect = false;
      p.startAtSize = false;
      p.kept.clear();
      p.undrawn = 0;
      this.keep(() => this.d.aiProvider?.save(next));
      p.installed = detectInstalledAgents(this.findDeps());
      this.sendLook(p);
      if (this.isReady(next)) {
        if (p.loaded) void this.start(p);
        else {
          p.startAtSize = true;
          this.say(p, { is: 'starting' });
        }
      } else {
        this.say(p, { is: 'intro' });
      }
    });
    on(C.hide, (p) => this.hide(p));
    on(C.toShip, (p) => {
      p.keys = false;
      this.d.leave(p.win);
    });
    on(C.end, (p) => {
      if (p.pty === null) return;
      this.stop(p);
      this.say(p, { is: 'ended', code: null });
    });
    ipc.handle(C.target, async (e, text: unknown) => {
      const p = this.paneOf(e);
      if (!p) throw new Error('Not the Claude pane.');
      if (typeof text !== 'string') return null;
      const t = await this.judge(p, text);
      if (t) {
        p.told.delete(text);
        p.told.set(text, sameTarget(t));
        for (const k of p.told.keys()) {
          if (p.told.size <= TOLD_LINKS) break;
          p.told.delete(k);
        }
      }
      return t;
    });
    app.on('accessibility-support-changed', () => {
      for (const p of this.panes.values()) this.sendLook(p);
    });
  }

  /** Saves a setting. One that can't be saved is asked or set anew the next time, and stops nothing here. */
  private keep(save: () => void): void {
    try {
      save();
    } catch (e) {
      this.d.log(`a setting of the Claude pane couldn't be saved: ${messageOf(e)}`);
    }
  }

  private paneOf(e: IpcMainEvent | IpcMainInvokeEvent): Pane | null {
    for (const p of this.panes.values()) {
      const wc = p.view.webContents;
      if (e.sender === wc && !wc.isDestroyed() && e.senderFrame !== null && e.senderFrame === wc.mainFrame) return p;
    }
    return null;
  }

  private findDeps(): FindDeps {
    return { platform: process.platform, env: process.env, home: homedir(), ...ON_DISK };
  }

  private agStatus(): AntigravityPluginStatus {
    if (!this.d.antigravityPlugin) {
      return { installed: false, upToDate: false, dir: antigravityPluginDir(homedir()) };
    }
    return antigravityPluginStatus(this.d.antigravityPlugin);
  }

  private initialProvider(installed: InstalledAgents): AiProvider {
    const saved = this.d.aiProvider?.read() ?? null;
    if (saved === 'claude' || saved === 'antigravity') return saved;
    return !installed.claude && installed.antigravity ? 'antigravity' : 'claude';
  }

  private isReady(provider: AiProvider): boolean {
    if (!this.d.told.read() || !this.d.connects()) return false;
    if (provider === 'antigravity') return this.agStatus().installed;
    return true;
  }

  private make(win: WinId): Pane {
    // Not slowed down while hidden: Claude goes on there, and its output is held back until the page has drawn it.
    const view = new WebContentsView({
      webPreferences: { preload: this.d.preload, contextIsolation: true, sandbox: true, nodeIntegration: false, backgroundThrottling: false, spellcheck: false },
    });
    view.setBackgroundColor(APP_BACKGROUND);
    const installed = detectInstalledAgents(this.findDeps());
    const provider = this.initialProvider(installed);
    // With the connection turned off since, or Antigravity plugin not installed, show the intro again.
    const ready = this.isReady(provider);
    const p: Pane = {
      win,
      view,
      kept: new KeptOutput(),
      told: new Map(),
      shown: false,
      aside: false,
      keys: false,
      height: this.d.height.read(),
      provider,
      installed,
      state: ready ? { is: 'starting' } : { is: 'intro' },
      loaded: false,
      startAtSize: ready,
      mayConnect: false,
      cols: 80,
      rows: 24,
      pty: null,
      session: null,
      folder: homedir(),
      waiting: [],
      flush: null,
      undrawn: 0,
      held: false,
      stops: [],
      bellAt: 0,
      gone: false,
    };
    this.panes.set(win, p);
    // Now, while the page loads, so that no start waits for it.
    void this.tryReader().catch(() => undefined);
    const wc = view.webContents;
    this.d.wire(win, wc);
    wc.on('focus', () => {
      p.keys = true;
    });
    wc.on('did-finish-load', () => {
      p.loaded = true;
      p.undrawn = 0;
      this.sendLook(p);
      this.send(p, CLAUDE_CHANNELS.state, p.state);
      const again = p.kept.again();
      if (again !== '') this.send(p, CLAUDE_CHANNELS.replay, again);
      this.holdOrGoOn(p);
    });
    wc.on('render-process-gone', (_e, details) => {
      if (p.gone || details.reason === 'clean-exit') return;
      this.pageStopped(p, details.reason);
    });
    // A page that hangs is ended, which the listener above then hears.
    wc.on('unresponsive', () => wc.forcefullyCrashRenderer());
    wc.on('context-menu', (_e, at) => {
      const T = TEXT.claudePane;
      Menu.buildFromTemplate([
        { label: T.copy, enabled: at.editFlags.canCopy, click: () => wc.copy() },
        { label: T.paste, enabled: p.pty !== null, click: () => wc.paste() },
      ]).popup();
    });
    this.load(p);
    return p;
  }

  private tryReader(): Promise<void> {
    if ((windowsBuild() ?? 0) < FIRST_BUILD) return Promise.resolve();
    if (this.reader) return this.reader;
    const tried = (this.reader = (async () => readerStarts(this.d.ptyFolder()))());
    tried.catch(() => {
      if (this.reader === tried) this.reader = null;
    });
    return tried;
  }

  private load(p: Pane): void {
    p.loaded = false;
    p.view.webContents.loadFile(this.d.page).catch((e: unknown) => {
      if (!p.gone) this.d.log(`the Claude pane's page couldn't be loaded: ${messageOf(e)}`);
    });
  }

  /** The page's process ended. Claude goes on; the page is loaded again and gets the end of what was printed. */
  private pageStopped(p: Pane, why: string): void {
    p.loaded = false;
    // Nothing will be drawn: what comes now is only kept.
    p.waiting = [];
    p.undrawn = 0;
    this.holdOrGoOn(p);
    const now = Date.now();
    p.stops = [...p.stops.filter((t) => now - t < 60_000), now];
    if (p.stops.length < STOPS_IN_A_MINUTE) {
      this.d.log(`the Claude pane's page stopped (${why}); it is loaded again`);
      return this.load(p);
    }
    this.d.log(`the Claude pane's page stopped ${p.stops.length} times in a minute (${why}); the pane is hidden`);
    // What was printed may be what stops it.
    p.kept.clear();
    this.hide(p);
  }

  private hide(p: Pane): void {
    if (!p.shown) return;
    p.shown = false;
    p.keys = false;
    if (!p.aside) this.d.detach(p.win, p.view);
    p.aside = false;
    this.d.changed(p.win);
    this.d.leave(p.win);
  }

  private send(p: Pane, channel: string, v: unknown): void {
    if (p.loaded && !p.view.webContents.isDestroyed()) p.view.webContents.send(channel, v);
  }

  private say(p: Pane, state: ClaudePaneState): void {
    p.state = state;
    this.send(p, CLAUDE_CHANNELS.state, state);
  }

  private sendLook(p: Pane): void {
    this.send(p, CLAUDE_CHANNELS.look, {
      screenReader: app.accessibilitySupportEnabled,
      windowsBuild: windowsBuild(),
      provider: p.provider,
      installed: p.installed,
    } satisfies PaneLook);
  }

  /** Starts the active assistant in the pane, when none runs and none is being started. */
  private async start(p: Pane): Promise<void> {
    if (p.pty !== null || p.gone || (p.state.is === 'starting' && p.session !== null)) return;
    const provider = p.provider;
    // The session's id also marks that a start is under way.
    const session = randomUUID();
    p.session = session;
    p.kept.clear();
    // What an earlier one printed and nobody will draw doesn't hold this one back.
    p.undrawn = 0;
    this.say(p, { is: 'starting' });
    const fail = (state: ClaudePaneState): void => {
      if (p.session !== session) return;
      p.session = null;
      if (!p.gone) this.say(p, state);
    };
    try {
      const T = TEXT.claudePane;
      const build = windowsBuild();
      if (build !== null && build < FIRST_BUILD) return fail({ is: 'failed', why: T.oldWindows });
      const agent = findAgent(provider, this.findDeps());
      if (agent === null) return fail({ is: 'missing' });
      let lib: typeof import('node-pty');
      try {
        lib = loadPty(this.d.ptyFolder());
      } catch (e) {
        this.d.log(`node-pty couldn't be loaded: ${messageOf(e)}`);
        return fail({ is: 'failed', why: T.noTerminal(messageOf(e)) });
      }
      try {
        await this.d.connect();
        p.mayConnect = false;
      } catch (e) {
        return fail({ is: 'failed', why: T.noConnection(messageOf(e)) });
      }
      if (p.gone || p.session !== session) return;
      if (provider === 'antigravity') {
        try {
          if (!this.d.antigravityPlugin) throw new Error('Antigravity plugin is not configured');
          const st = antigravityPluginStatus(this.d.antigravityPlugin);
          if (!st.installed || !st.upToDate) installAntigravityPlugin(this.d.antigravityPlugin);
        } catch (e) {
          this.d.log(`Antigravity plugin couldn't be installed: ${messageOf(e)}`);
          return fail({ is: 'failed', why: T.noConnection(messageOf(e)) });
        }
      }
      const more = provider === 'claude' ? await this.d.environment(session).catch(() => null) : null;
      try {
        await this.tryReader();
      } catch (e) {
        this.d.log(`node-pty's reading thread doesn't start: ${messageOf(e)}`);
        return fail({ is: 'failed', why: T.noReader });
      }
      if (p.gone || p.session !== session) return;
      const folder = this.d.folder(p.win);
      p.folder = isFolder(folder) ? folder : homedir();
      // For Claude, pass --mcp-config as text (never through a shell). For Antigravity, launch agy with zero extra args
      // since it discovers the toggleable drydock plugin automatically.
      const args =
        provider === 'antigravity'
          ? [...agent.args]
          : [...agent.args, '--mcp-config', JSON.stringify(JSON.parse(this.d.mcpConfig)), '--session-id', session];
      const env =
        provider === 'antigravity'
          ? agyEnv(process.env, process.platform, null)
          : claudeEnv(process.env, process.platform, more);
      const t = lib.spawn(agent.file, args, {
        name: 'xterm-256color',
        cols: p.cols,
        rows: p.rows,
        cwd: p.folder,
        env,
      });
      p.pty = t;
      this.listen(p, t);
      this.say(p, { is: 'running' });
    } catch (e) {
      this.d.log(`${provider === 'antigravity' ? 'Antigravity' : 'Claude Code'} couldn't be started: ${messageOf(e)}`);
      fail({ is: 'failed', why: messageOf(e) });
    }
  }

  private listen(p: Pane, t: IPty): void {
    const T = TEXT.claudePane;
    const insides = t as unknown as PtyInsides;
    // Each of these would end Drydock with nobody listening. A lost pipe shows as the process's end.
    insides.on?.('error', (e) => this.d.log(`the Claude pane's terminal: ${messageOf(e)}`));
    insides._agent?._inSocket?.on('error', () => undefined);
    // The thread that reads the output on Windows: without it nothing would ever show.
    insides._agent?._conoutSocketWorker?._worker?.on('error', (e: unknown) => {
      this.d.log(`the thread that reads Claude's output failed: ${messageOf(e)}`);
      if (p.pty !== t) return;
      this.stop(p);
      this.say(p, { is: 'failed', why: T.noTerminal(messageOf(e)) });
    });
    t.onData((data) => {
      if (p.pty === t) this.printed(p, data);
    });
    t.onExit(({ exitCode }) => {
      if (p.pty !== t) return;
      p.pty = null;
      p.session = null;
      p.held = false;
      letGo(t);
      this.say(p, { is: 'ended', code: typeof exitCode === 'number' ? exitCode : null });
    });
  }

  /** Ends the pane's Claude and everything under it; nothing it still prints is heard. */
  private stop(p: Pane): void {
    const t = p.pty;
    p.pty = null;
    p.session = null;
    p.waiting = [];
    if (t === null) return;
    // Read on, so that the end of its output is found and the pipe closes.
    if (p.held) t.resume();
    p.held = false;
    // On Windows its end is known a second before it is told: by then the number may be another program's.
    const ended = (t as unknown as PtyInsides)._agent?.exitCode !== undefined;
    const wrong = ended ? null : endTree(t.pid);
    if (wrong !== null) this.d.log(`Claude's processes couldn't all be ended: ${wrong}`);
    letGo(t);
  }

  private printed(p: Pane, data: string): void {
    p.kept.add(data);
    if (!p.loaded) return;
    p.waiting.push(data);
    p.undrawn += data.length;
    this.holdOrGoOn(p);
    p.flush ??= setImmediate(() => {
      p.flush = null;
      const all = p.waiting.join('');
      p.waiting = [];
      if (all !== '') this.send(p, CLAUDE_CHANNELS.output, all);
    });
  }

  private holdOrGoOn(p: Pane): void {
    if (p.pty === null) return;
    if (!p.held && p.undrawn > HOLD_AT) {
      p.held = true;
      p.pty.pause();
    } else if (p.held && p.undrawn < GO_ON_AT) {
      p.held = false;
      p.pty.resume();
    }
  }

  private resize(p: Pane, cols: number, rows: number): void {
    const same = cols === p.cols && rows === p.rows;
    p.cols = cols;
    p.rows = rows;
    if (p.pty === null || same) return;
    try {
      p.pty.resize(cols, rows);
    } catch {
      // It has just ended.
    }
  }

  private judge(p: Pane, text: string): Promise<PaneTarget | null> {
    return linkTarget(text, { base: p.folder, home: homedir(), platform: process.platform });
  }

  /** Opens what `text` names, looked up anew: only while that is still what the user was shown for it. */
  private async open(p: Pane, text: string): Promise<void> {
    const t = await this.judge(p, text);
    if (t === null || p.gone || p.told.get(text) !== sameTarget(t)) return;
    if (t.what === 'web') this.d.openWeb(t.target);
    else if (t.what === 'design') this.d.openDesign(p.win, t.target);
    else if (t.what === 'picture') this.d.openPicture(t.target);
    else if (t.what === 'text') this.d.openText(t.target);
    // With its slash at the end it can only be the folder, never a program of that name beside it.
    else if (t.what === 'folder') this.d.openFolder(join(t.target, '/'));
    else this.d.showInFolder(t.target);
  }
}

const sameTarget = (t: PaneTarget): string => `${t.what} ${t.target}`;

/**
 * Ends node-pty's reading thread for a process that is gone. Not by its kill(): that asks a helper which processes the
 * console has, and with Claude gone falls back, five seconds later, on ending Claude's old number, which may be another
 * program's by then.
 */
function letGo(t: IPty): void {
  try {
    (t as unknown as PtyInsides)._agent?._conoutSocketWorker?.dispose?.();
  } catch {
    // It has ended by itself.
  }
}
