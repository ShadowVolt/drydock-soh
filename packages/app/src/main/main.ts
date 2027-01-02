// SPDX-License-Identifier: MIT
// The main process: the app's name and settings folder, one running copy, the windows, the menu and the bridge's
// handlers. Each window is a shell over its tabs, each tab one design page in a view (tab-windows.ts);
// ipc-handlers.ts keeps a tab's file guard and path grants and a window's project, and tabs.ts which tab is in which
// window and which window was used last.
import { copiesIn } from '@drydock-soh/tools';
import { RecoveryTrust } from './recovery-trust';
import { app, BrowserWindow, clipboard, dialog, ipcMain, Menu, net, shell, webContents, WebContentsView, type IpcMainEvent, type IpcMainInvokeEvent } from 'electron';
import { createReadStream, existsSync } from 'node:fs';
import { mkdir, rm, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { MessageChannel, Worker, type MessagePort } from 'node:worker_threads';
import { createToolServer, FileRequests } from '@drydock-soh/mcp';
import { CHANNELS, PREFS_CHANNELS, isMainAction, type AboutLink, type FetchedPicture, type LinkAsk, type LinkAsker, type Settings } from '../shared/ipc';
import { settingsKeymap, withKeys, type ActionId } from '../shared/keys';
import { SHELL_CHANNELS, type KeptCopy } from '../shared/tab-strip';
import { SWITCHES } from '../shared/switches';
import { isUpdateCall, type UpdateCall } from '../shared/update';
import { TEXT } from '../shared/text';
import { GETTING_STARTED, welcomeCallOf, type WelcomeCall } from '../shared/report';
import { BugReport, startErrorLog } from './bug-report';
import { Welcome } from './welcome';
import { APP_ID } from './app-id';
import { fileFromArgv, onSecondLaunch } from './args';
import { DocWorkers, unpackedPath, type WorkerLike } from './doc-workers';
import { startDocWorker } from './doc-worker-memory';
import { FileGuard, writeFileAtomic } from './file-guard';
import { createHandlers, pageReadyOf, registerIpc } from './ipc-handlers';
import { ALLOWED_MUSIC_EXTENSIONS, readSandboxedMediaFull, stageFolderForPreview } from './mod-files-broker';
import { ModStorage } from './mod-storage';
import { DISPLAY_KIND_RE, findMods, ID_RE, MODS_KEY, sanitizeModOptionsForMod, TRUSTED_MOD_KEYS } from './mods';
import {
  applyModEnabled,
  checkBuildSupported,
  detectDefaultClientBinary,
  downloadAndInstallHook,
  ensureBundledHook,
  ensureBundledKitMods,
  hookPluginExists,
  hookPluginFileName,
  installArchive,
  installCatalogEntry,
  listManagedMods,
  managedModsDir,
  managedModsSubdir,
  modsLogPath,
  readBundledSupportedBuilds,
  readClientBuild,
  readHookSha256,
  readInstalledHookVersion,
  readManagedSettings,
  readModsLog,
  removeManagedMod,
  writeManagedSettings,
} from './mods-manager';
import { compareSemver } from '../shared/mods/protocol';
import { readCachedIndex } from './mods-index';
import { launchWithMods } from './play-with-mods';
import { inspectBundledPacks, readModPackChunk } from './soh-mod-packs';
import { MOD_OVERLAYS_CHANNEL, MODS_CHANNELS } from '../preload/mods-bridge';
import { skyPlace } from './sky-place';
import { recentShown, shownFolder } from './recent-files';
import { fetchPictures, requestFetcher, type ClientRequestLike } from './fetch-references';
import { asClaudes, askFileAccess, checkedTarget, claudeNew, claudeOpen, claudeStartIn, type ClaudeOpenDeps } from './claude-open';
import { APP_INSTRUCTIONS, appToolHost, PageCalls, PageRequests } from './mcp-backend';
import { appFiles, choiceOf, clearStaleEndpoint, connectBox, connectQuestion, connectCommand, EndpointSwitch, mcpJsonEntry, otherWaysBox, recordAppLocation, sha256File, startEndpoint, type ConnectChoice } from './mcp-endpoint';
import { emptyWindowKey, windowAction, type EmptyWindowDeps } from './empty-window';
import { keyForMain, menuTemplate, PANE_KEYS } from './menu';
import { ClaudePanes } from './claude-pane';
import { registerGuideIpc } from './guide-ipc';
import { GuideNotesStore } from './guide-notes';
import { installedAs, Updater } from './update';
import { UsageLog } from './usage-log';
import { TokenListener } from './usage-tokens';
import { AppClipboard } from './app-clipboard';
import { coreAgain } from './core-again';
import { MODEL_EXTENSIONS } from './model-files';
import { Preferences, prefsWindowOptions, registerPrefsIpc, type PrefsDeps } from './prefs-window';
import { dropMenus } from './menu-free-windows';
import { AboutWindow, aboutWindowOptions, readAboutInfo, registerAboutIpc } from './about-window';
import { UpdateWindow, registerUpdateIpc, updateWindowOptions } from './update-window';
import { antigravityPluginStatus, installAntigravityPlugin, removeAntigravityPlugin, type AntigravityPluginOpts } from './antigravity-plugin';
import { guardNavigation, onBlank } from './navigation-guard';
import { tabPageLost, type PageLoss } from './page-lost';
import { QuestionOverlays, type OverlayParent } from './question-overlay';
import { crashLoopMessage, RECOVERY_EVERY_MS, RecoveryKeeper } from './recovery';
import { SettingsStore } from './settings';
import { FinalCopies } from './final-copy';
import { LibraryService } from './library/service';
import { statusText } from './library/status';
import { libraryForTools } from './library/tools-wiring';
import { TabWindows } from './tab-windows';
import { asWin, TabModel, type TabId, type WinId } from './tabs';
import { guardPids, isAlive, watchLauncher } from './test-watch';
import { WindowFiles } from './window-files';
import { applyLinuxWaylandSwitches, bringForward } from './window-show';
import { windowTitle, WindowRegistry } from './windows';
import { startPinned, workersIntact, type PinnedWorker } from './worker-pins';

/** What the settings folder is called, which the launcher finds by this name too. No text of the app's: under another name nobody's settings would be found. */
const FOLDER_NAME = 'Drydock';

// The name first, and the settings folder before anything asks for a path or takes the single-instance lock: both
// depend on userData. DRYDOCK_USER_DATA is a test's settings folder (the smoke test sets it); the Claude Code launcher
// (launcher/drydock-mcp-app.cjs) reads it too, to find the endpoint file in that folder.
app.setName(FOLDER_NAME);
// Before any window: without it Windows groups the windows under Electron's id, and the taskbar's right-click shows
// "Electron" and Electron's icon.
if (process.platform === 'win32') app.setAppUserModelId(APP_ID);
applyLinuxWaylandSwitches(process.platform, process.argv, process.env, (name, value) =>
  value === undefined ? app.commandLine.appendSwitch(name) : app.commandLine.appendSwitch(name, value),
);
const testUserData = process.env['DRYDOCK_USER_DATA'];
if (testUserData) app.setPath('userData', testUserData);

// Under the smoke test (unpackaged, with its settings folder): when the test runner that launched the app is gone, the
// app exits at once, with no save question.
const launchers = guardPids(process.env, app.isPackaged);
if (launchers.length) {
  watchLauncher(launchers, {
    alive: (pid) => isAlive(pid),
    exit: () => app.exit(0),
    every: (fn) => {
      const t = setInterval(fn, 1000);
      t.unref();
      return () => clearInterval(t);
    },
  });
}

const at = (p: string): string => fileURLToPath(new URL(p, import.meta.url));
/** Node's file calls without Electron's .asar handling, which reads app.asar as a folder: it is hashed as the file it is. */
const originalFs = createRequire(import.meta.url)('original-fs') as { createReadStream: typeof createReadStream };

/** Each worker's SHA-256, written into this file by the build (vite.main.config.ts), so this file pins the workers. */
declare const __DRYDOCK_WORKER_SHA256__: Partial<Record<PinnedWorker, string>>;
const WORKER_SHA256 = __DRYDOCK_WORKER_SHA256__;
/** The build id Help › About Drydock shows: the commit built and the date (vite-build-id.ts, written in by the build). */
declare const __DRYDOCK_BUILD__: string;

/**
 * A worker's file beside main.js. In the packaged app main.js is inside app.asar, but a worker thread can't start from
 * there: the workers are unpacked to app.asar.unpacked (electron-builder.yml).
 */
const workerFile = (name: PinnedWorker): string => unpackedPath(at(`./${name}`));
/** A worker started from its file only when that is the file the build pinned (worker-pins.ts). */
const pinnedWorker = (name: PinnedWorker, start: (file: string) => WorkerLike) =>
  startPinned(workerFile(name), WORKER_SHA256[name], start, (m) => console.warn(m));

/** The open dialogs' filter; Linux file dialogs match case, so the three spellings the game and people use. */
const DESIGN_FILTER = { name: TEXT.dialogs.designs, extensions: ['SoH', 'soh', 'SOH'] };

/** The window and taskbar icon (build/icon, copied to dist/icon by the build and unpacked from app.asar). */
const ICON = unpackedPath(at(process.platform === 'win32' ? '../icon/icon.ico' : '../icon/icon.png'));

function start(): void {
  // The workers run with full Node: a file that isn't the one built with this main.js stops the start, with a plain
  // message, before any window or record. (Each start of a worker checks again.)
  if (!workersIntact(workerFile, WORKER_SHA256)) {
    dialog.showErrorBox(TEXT.app.name, TEXT.app.changedFiles);
    app.exit(1);
    return;
  }
  const userData = app.getPath('userData');
  const settings = new SettingsStore(userData);
  // The error log, from here on, and the first run's welcome.
  const errors = startErrorLog(userData);
  const welcome = new Welcome(userData);
  // The user's keymap (their overrides on the default): the menu's keys, main's own keys (MAIN_KEYS) and the strip's
  // tooltips. Made again each time the settings change (settingsChanged), so every window, its strip and the menu follow
  // a rebinding at once.
  let keymap = settingsKeymap(settings.read());
  // Where this app is and the hashes of its files, for the launcher's start_drydock (it starts the app while it is
  // closed): the executable, then main.js (from a checkout) or app.asar (packaged), and the workers. Hashed in the
  // background, so the window doesn't wait for it.
  const location = appFiles({ execPath: process.execPath, env: process.env, packaged: app.isPackaged, appPath: app.getAppPath() });
  recordAppLocation(userData, location, (f) => sha256File(f, originalFs.createReadStream)).catch((e: unknown) =>
    console.warn(`the app's location couldn't be recorded: ${e instanceof Error ? e.message : String(e)}`),
  );
  /** The user's documents folder, or their home folder where Windows can't name one (Electron throws then). */
  const documentsDir = (): string => {
    try {
      return app.getPath('documents');
    } catch {
      return app.getPath('home');
    }
  };
  const registry = new WindowRegistry();
  // Which tab is in which window, each window's active tab, and the window used last. Only main changes it.
  const tabs = new TabModel();
  const docs = new DocWorkers({
    // The doc worker loads the script sandbox's .wasm from beside it: that file must be the pinned one too.
    // The document worker gets its heap limit from the machine's memory (doc-worker-memory.ts).
    // Each may read the core's module from beside it too, and checks it again as it does (vite-core.ts).
    spawnDoc: () => pinnedWorker('emscripten-module.wasm', () => pinnedWorker('doc-worker.mjs', (f) => startDocWorker(f, (file, options) => new Worker(file, options)))),
    spawnCheck: (port) => pinnedWorker('check-worker.mjs', (f) => new Worker(f, { workerData: { port }, transferList: [port as MessagePort] })),
    channel: () => {
      const c = new MessageChannel();
      return { a: c.port1, b: c.port2 };
    },
    toPage: (tab, e) => tabWindows.contentsOf(tab)?.send(CHANNELS.docEvent, e),
    // The newest failure alone is kept: it holds the design it happened to and what was asked of it, up to 32 MB of files.
    fault: (text) => errors.add('worker', text),
    coreLost: (_tab, { reason, asked }) => {
      errors.add('core', reason);
      const file = join(userData, 'core-failure.json');
      const text = `{"at":${JSON.stringify(new Date().toISOString())},"reason":${JSON.stringify(reason)},"asked":${asked}}\n`;
      writeFile(file, text).then(
        () => console.warn(`what was asked of the design before that is in ${file}`),
        (e: unknown) => console.warn(`what was asked of the design before that couldn't be written: ${e instanceof Error ? e.message : String(e)}`),
      );
    },
    lost: (tab, reason) => {
      console.warn(`tab ${tab}'s document worker stopped (${reason}); a new one has started`);
      errors.add('worker', `the document worker stopped: ${reason}`);
      tabWindows.contentsOf(tab)?.send(CHANNELS.docLost, reason);
    },
  });

  /**
   * The window the menu shows and acts on: the focused window, else the window used last (as Claude's calls), so a menu
   * built while another program has the focus still matches the tab it will act on.
   */
  const menuWindow = (): WinId | null => tabWindows.focusedWindow() ?? tabs.lastUsedWindow;
  /** The menu's window's active tab: the one the menu shows and its items act on. */
  const menuTab = (): TabId | null => {
    const win = menuWindow();
    return win === null ? null : tabs.activeOf(win);
  };
  /** The Preferences window while it is open: its folder dialog shows over it, and the menu is kept off it. */
  let prefsWin: BrowserWindow | null = null;
  /**
   * False until start has declared everything rebuildMenu reads (the About window, the question overlays, the handlers),
   * which come later in start: a call before then would throw. The first build is at the end of start (final review T0-2).
   */
  let menuReady = false;
  const rebuildMenu = (): void => {
    if (!menuReady) return;
    const id = menuTab();
    const doc = id !== null ? h.documentOf(id) : null;
    Menu.setApplicationMenu(
      Menu.buildFromTemplate(
        menuTemplate({
          platform: process.platform,
          dev: !app.isPackaged,
          devTools: () => tabWindows.contentsOf(menuTab())?.toggleDevTools(),
          ...(doc ? { undoLabel: doc.undoLabel, redoLabel: doc.redoLabel } : {}),
          model: id !== null ? h.modelOf(id) : null,
          command: (a) => command(a),
          keymap,
          clip: appClipboard.has,
          // A window with no tab: everything that needs a design is grayed.
          empty: id === null && menuWindow() !== null,
          questionUp: questionUp(menuWindow()),
          effectsPlay: settings.read().effectsPlay,
          // A question up over the menu's window blocks its menu, as the native box did: the item does nothing, and the
          // menu is built again so a checkbox Electron already flipped shows as it is.
          // View › Animate Effects: saved and sent to every window, whose views follow; under a question, refused by
          // building the menu again, so the checkbox Electron flipped shows the setting as it is (pre-flight F15).
          setEffectsPlay: (on) => (questionUp(menuWindow()) ? rebuildMenu() : void h.updateSettings({ effectsPlay: on }).catch(() => undefined)),
          gameParts: settings.read().gameParts,
          setGameParts: (on) => (questionUp(menuWindow()) ? rebuildMenu() : void h.updateSettings({ gameParts: on }).catch(() => undefined)),
          modOverlays: settings.readModOverlays(),
          setModOverlays: (on) => (questionUp(menuWindow()) ? rebuildMenu() : setModOverlays(on)),
          openModsManager: () => {
            const page = tabWindows.contentsOf(menuTab());
            if (page && !page.isDestroyed()) {
              page.send(MODS_CHANNELS.open);
              return;
            }
            const win = menuWindow();
            const shellPage = win === null ? undefined : tabWindows.shellOf(win)?.webContents;
            if (shellPage && !shellPage.isDestroyed()) shellPage.send(MODS_CHANNELS.open);
          },
          openModGuide: () => report.modGuide(),
        }),
      ),
    );
    // On Windows and Linux setApplicationMenu puts the menu back on every open window, Preferences, About and Updates included.
    dropMenus([prefsWin, about.window as unknown as BrowserWindow | null, updates.window as unknown as BrowserWindow | null]);
  };
  const broadcastModOverlays = (on: boolean): void => {
    for (const win of tabs.windows()) {
      const shellWc = tabWindows.shellOf(win)?.webContents;
      if (shellWc && !shellWc.isDestroyed()) shellWc.send(MOD_OVERLAYS_CHANNEL, on);
      for (const tab of tabs.tabsOf(win)) {
        const wc = tabWindows.contentsOf(tab);
        if (wc && !wc.isDestroyed()) wc.send(MOD_OVERLAYS_CHANNEL, on);
      }
    }
  };
  const setModOverlays = (on: boolean): void => {
    try {
      settings.updateModOverlays(on);
    } catch (e) {
      console.warn(`modOverlays couldn't be saved: ${e instanceof Error ? e.message : String(e)}`);
      rebuildMenu();
      return;
    }
    broadcastModOverlays(on);
    rebuildMenu();
  };
  // The app clipboard (Ctrl+C, Ctrl+V): one for the app, so every window pastes what any window copied. Edit › Paste
  // turns on once it holds a clip.
  const appClipboard = new AppClipboard();
  appClipboard.onChange(() => rebuildMenu());

  // ---------------------------------------------------------------- recovery copies

  const recoveryDir = join(userData, 'recovery');
  // The recovery companions Drydock wrote, by hash: only those may carry unsaved images (review I6).
  const recoveryTrust = new RecoveryTrust(join(userData, 'recovery-trust.json'));
  const keepers = new Map<TabId, RecoveryKeeper>();
  // The copy names every tab has chosen, so two tabs never take one.
  const claims = new Set<string>();
  const newKeeper = (id: TabId): RecoveryKeeper => {
    const k = new RecoveryKeeper({
      claims,
      snapshot: () => docs.snapshot(id),
      write: async (p, bytes) => {
        if (resolve(dirname(p)) === resolve(recoveryDir)) await mkdir(recoveryDir, { recursive: true });
        await writeFileAtomic(p, bytes);
      },
      remove: (p) => rm(p, { force: true }),
      exists: (p) => existsSync(p),
      fallbackDir: recoveryDir,
      trust: recoveryTrust,
      say: (text) => tabWindows.contentsOf(id)?.send(CHANNELS.notice, text),
    });
    keepers.set(id, k);
    return k;
  };
  // Every dirty window's copy is brought up to date; a design that hasn't changed since its last copy writes nothing.
  setInterval(() => {
    for (const k of keepers.values()) void k.tick();
  }, RECOVERY_EVERY_MS).unref();
  // The app's own errors: every dirty window's copy first, then the error box Electron shows when no one listens.
  const onMainError = (kind: string) => (e: unknown): void => {
    console.error(`${kind} in the main process:`, e);
    void h.flushAll().finally(() => {
      const text = e instanceof Error ? (e.stack ?? e.message) : String(e);
      dialog.showErrorBox('A JavaScript error occurred in the main process', `${kind}: ${text}`);
    });
  };
  process.on('uncaughtException', onMainError('Uncaught Exception'));
  process.on('unhandledRejection', onMainError('Unhandled Rejection'));
  coreAgain((m) => console.error(m));

  // ---------------------------------------------------------------- pictures from links
  // The approval shows in the window the links are for, and Claude's pictures are added by its page; each answer comes
  // back by token. A window that closes answers no, and its batches stop: nothing more is downloaded for it.
  const sendTo = (channel: string, id: TabId, payload: object): void => {
    const wc = tabWindows.contentsOf(id);
    if (!wc) throw new Error(TEXT.claude.windowClosed);
    wc.send(channel, payload);
  };
  const linkAsks = new PageRequests<LinkAsk, boolean[] | null>((id, token, ask) => sendTo(CHANNELS.askLinks, id, { token, ...ask }));
  const pictureCalls = new PageRequests<{ pictures: FetchedPicture[]; view: string; batch: number }, string[]>((id, token, q) => sendTo(CHANNELS.claudePictures, id, { token, ...q }));
  // net.request, looked up at each request (the smoke test puts a stub in its place): the app's own network settings.
  // ClientRequest's many overloads of on() don't match the three requestFetcher listens to, though each of them does.
  const fetcher = requestFetcher((o) => net.request(o) as unknown as ClientRequestLike);
  // Claude's links are checked against local networks with Chromium's own resolver (the one its requests use), looked
  // up at each call too, so the smoke test can stub it.
  const lookup = async (host: string): Promise<string[]> => (await net.resolveHost(host)).endpoints.map((e) => e.address);
  // Each window's batches under way, stopped as it closes or its page goes.
  const batches = new Map<TabId, Set<AbortController>>();
  const stopBatches = (id: TabId): void => {
    for (const c of batches.get(id) ?? []) c.abort();
    batches.delete(id);
  };
  let batchCount = 0;
  const fetchLinks = async (id: TabId, urls: string[], from: LinkAsker, batch?: number): Promise<FetchedPicture[]> => {
    const c = new AbortController();
    const mine = batches.get(id) ?? new Set<AbortController>();
    batches.set(id, mine.add(c));
    try {
      const ask = { from, ...(batch === undefined ? {} : { batch }) };
      // Claude's approval waiting in a tab puts a dot on that tab in the strip until it is answered or the tab goes;
      // the user's own lights nothing.
      const asked = (list: LinkAsk['list'], refused: LinkAsk['refused']): Promise<boolean[] | null> => {
        if (from !== 'claude') return linkAsks.ask(id, { ...ask, list, refused }).catch(() => null);
        tabWindows.setWaiting(id, true);
        return linkAsks
          .ask(id, { ...ask, list, refused })
          .catch(() => null)
          .finally(() => tabWindows.setWaiting(id, false));
      };
      return await fetchPictures(urls, { get: fetcher, from, lookup, signal: c.signal, ask: asked });
    } finally {
      mine.delete(c);
    }
  };

  // ---------------------------------------------------------------- dialogs

  /** The window a dialog shows over: a design window's shell, or the Preferences window; none for null or any other id. */
  const parentOf = (win: WinId | null): BrowserWindow | undefined => {
    if (win === null) return undefined;
    const shell = tabWindows.shellOf(win);
    if (shell) return shell;
    return prefsWin && !prefsWin.isDestroyed() && prefsWin.id === win ? prefsWin : undefined;
  };
  /** Shows a dialog over `win`'s window, then gives the keys back to its shown tab (the dialog took them). */
  const over = async <T>(win: WinId | null, show: (parent: BrowserWindow | undefined) => Promise<T>): Promise<T> => {
    const parent = parentOf(win);
    // One Claude raised may come while the user is in another program: the taskbar button says so until they look.
    if (parent && !parent.isFocused()) {
      parent.flashFrame(true);
      parent.once('focus', () => parent.flashFrame(false));
    }
    try {
      return await show(parent);
    } finally {
      if (win !== null) tabWindows.refocus(win);
    }
  };
  const openDialog = (win: WinId | null, opts: Electron.OpenDialogOptions) => over(win, (p) => (p ? dialog.showOpenDialog(p, opts) : dialog.showOpenDialog(opts)));
  const saveDialog = (win: WinId | null, opts: Electron.SaveDialogOptions) => over(win, (p) => (p ? dialog.showSaveDialog(p, opts) : dialog.showSaveDialog(opts)));
  /**
   * The app's questions, drawn in its own colors over the window they belong to, which they block as the native box did
   * (question-overlay.ts). A question with no window, or one no page can show, gets the native box.
   */
  const questions = new QuestionOverlays({
    page: at('../renderer/question.html'),
    makeView: () => new WebContentsView({ webPreferences: { contextIsolation: true, sandbox: true, nodeIntegration: false } }),
    native: (p, opts) => (p ? dialog.showMessageBox(p as unknown as BrowserWindow, opts) : dialog.showMessageBox(opts)),
    focused: () => webContents.getFocusedWebContents(),
    log: (m) => console.warn(m),
    // Quit and File › Close are grayed while a question is up over the menu's window (menu.ts questionUp).
    changed: () => rebuildMenu(),
  });
  const asParent = (w: BrowserWindow): OverlayParent => w as unknown as OverlayParent;
  /** Whether a question is up over window `win` (a design window's shell, or the Preferences window). */
  const questionUp = (win: WinId | null): boolean => {
    const p = parentOf(win);
    return p !== undefined && questions.isUp(asParent(p));
  };
  const messageBox = (win: WinId | null, opts: Electron.MessageBoxOptions) => over(win, (p) => (p ? questions.ask(asParent(p), opts) : dialog.showMessageBox(opts)));

  // Finalize's copies beside the designs, and the game library through the hook (Systems S1 Task 7). Both call the
  // handlers made just below, only once the app runs.
  const finalCopies = new FinalCopies({
    file: join(userData, 'final-copies.json'),
    ask: (tab, q) => h.ask(tab, q),
    mayWrite: (tab, path) => h.grantsOf(tab).mayWrite(path),
  });
  const library = new LibraryService({
    platform: process.platform,
    settings,
    every: (ms, fn) => {
      const t = setInterval(fn, ms);
      return () => clearInterval(t);
    },
    now: () => performance.now(),
    thumbDir: join(userData, 'library'),
    pathOf: (tab) => registry.pathOf(tab),
    dirty: (tab) => h.documentOf(tab)?.dirty ?? true,
    finalCopy: (design) => finalCopies.recorded(design),
    thumbnail: (tab, camera) => docs.thumbnail(tab, camera),
    pickExport: (tab) => h.pickLibraryExport(tab),
    openTab: (path, from) => h.openFromLibraryFile(from, path),
    statusChanged: (status) => {
      const text = statusText(status);
      for (const win of tabs.windows()) for (const tab of tabs.tabsOf(win)) tabWindows.contentsOf(tab)?.send(CHANNELS.libraryStatusChanged, { status, text });
    },
    said: (tab, text) => tabWindows.contentsOf(tab)?.send(CHANNELS.librarySaid, text),
  });
  app.on('will-quit', () => library.quit());
  const modStorage = new ModStorage(join(userData, 'mod-storage'));
  app.on('will-quit', () => void modStorage.flushAll().catch(() => undefined));

  const h = createHandlers({
    modStorage,
    mods: async () => {
      const dir = managedModsDir();
      const ms = await readManagedSettings(dir);
      return findMods(
        {
          kit: unpackedPath(at('../mods')),
          managed: managedModsSubdir(dir),
          devFolders: ms.devFolders,
          own: process.env.DRYDOCK_MODS_DIR || null,
          off: ms.off,
          ...(ms.on ? { on: ms.on } : {}),
          options: ms.options,
          ...(ms.displayOwners ? { displayOwners: ms.displayOwners } : {}),
          ...(ms.hideUnnamedSystems ? { hideUnnamedSystems: true } : {}),
        },
        TRUSTED_MOD_KEYS,
      );
    },
    kitModsDir: () => unpackedPath(at('../mods')),
    flatModsDir: () => process.env.DRYDOCK_MODS_DIR || null,
    resolveWindow: (id, e) => {
      if (id !== null) {
        const win = tabs.windowOf(id);
        if (win !== null) return win;
      }
      if (e) {
        const shellWin = tabWindows.winOfShell(e.sender);
        if (shellWin !== null) return shellWin;
      }
      return menuWindow();
    },
    pickDevFolder: async (win, defaultPath) => {
      const r = await openDialog(win, {
        title: 'Select Mod Folder',
        properties: ['openDirectory', 'createDirectory'],
        ...(defaultPath ? { defaultPath } : {}),
      });
      return r.canceled ? null : (r.filePaths[0] ?? null);
    },
    pickPackSource: async (win, defaultPath) => {
      if (process.platform === 'darwin') {
        const r = await openDialog(win, {
          title: 'Open Existing Pack',
          properties: ['openFile', 'openDirectory'],
          filters: [{ name: 'Pack Archives', extensions: ['zip', 'ZIP'] }],
          ...(defaultPath ? { defaultPath } : {}),
        });
        return r.canceled ? null : (r.filePaths[0] ?? null);
      }
      const choice = await messageBox(win, {
        type: 'question',
        title: 'Open Existing Pack',
        message: 'Open an asset pack',
        detail: 'Choose whether to open a pack folder or a .zip archive.',
        buttons: ['Pack Folder…', '.zip Archive…', TEXT.buttons.cancel],
        cancelId: 2,
        defaultId: 0,
        noLink: true,
      });
      if (choice.response === 0) {
        const r = await openDialog(win, {
          title: 'Open Pack Folder',
          properties: ['openDirectory'],
          ...(defaultPath ? { defaultPath } : {}),
        });
        return r.canceled ? null : (r.filePaths[0] ?? null);
      }
      if (choice.response === 1) {
        const r = await openDialog(win, {
          title: 'Open Pack Archive',
          properties: ['openFile'],
          filters: [{ name: 'Pack Archives', extensions: ['zip', 'ZIP'] }],
          ...(defaultPath ? { defaultPath } : {}),
        });
        return r.canceled ? null : (r.filePaths[0] ?? null);
      }
      return null;
    },
    savePackZip: async (win, defaultPath) => {
      const r = await saveDialog(win, {
        title: 'Export Pack Archive',
        defaultPath,
        filters: [{ name: 'Zip Archive', extensions: ['zip'] }],
        properties: ['showOverwriteConfirmation', 'createDirectory'],
      });
      return r.canceled || !r.filePath ? null : r.filePath;
    },
    finalCopies,
    library,
    pickHookFolder: async (win, defaultPath) => {
      const r = await openDialog(win, { title: TEXT.library.folderTitle, properties: ['openDirectory', 'createDirectory'], ...(defaultPath ? { defaultPath } : {}) });
      return r.canceled ? null : (r.filePaths[0] ?? null);
    },
    pickCharacter: async (win) => {
      const r = await openDialog(win, { title: TEXT.dialogs.characterTitle, properties: ['openFile'], filters: [{ name: TEXT.dialogs.characters, extensions: ['chr'] }] });
      return r.canceled ? null : (r.filePaths[0] ?? null);
    },
    clipboard: appClipboard,
    systemClip: () => clipboard.read(),
    fetchLinks,
    keeper: newKeeper,
    recoveryDir,
    recoveryTrust,
    copies: copiesIn(userData),
    fontsDir: join(userData, 'fonts'),
    settings,
    registry,
    tabs,
    platform: process.platform,
    documentsDir,
    newGuard: () => new FileGuard(),
    dialogs: {
      open: async (id, defaultDir) => {
        const opts: Electron.OpenDialogOptions = {
          title: TEXT.dialogs.openTitle,
          properties: ['openFile'],
          filters: [DESIGN_FILTER],
          ...(defaultDir ? { defaultPath: defaultDir } : {}),
        };
        const r = await openDialog(id, opts);
        return r.canceled ? null : (r.filePaths[0] ?? null);
      },
      openFolder: async (id) => {
        const opts: Electron.OpenDialogOptions = {
          title: TEXT.dialogs.openFolderTitle,
          properties: ['openDirectory', 'createDirectory'],
        };
        const r = await openDialog(id, opts);
        return r.canceled ? null : (r.filePaths[0] ?? null);
      },
      saveAs: async (id, defaultPath, o) => {
        const opts: Electron.SaveDialogOptions = {
          title: o?.byClaude ? TEXT.claude.saveDialog : o?.copy ? TEXT.dialogs.saveCopyTitle : TEXT.dialogs.saveAsTitle,
          defaultPath,
          filters: [DESIGN_FILTER],
          properties: ['showOverwriteConfirmation', 'createDirectory'],
        };
        const r = await saveDialog(id, opts);
        return r.canceled || !r.filePath ? null : r.filePath;
      },
      pickImage: async (id, defaultDir) => {
        const opts: Electron.OpenDialogOptions = {
          title: TEXT.dialogs.pictureTitle,
          properties: ['openFile'],
          filters: [{ name: TEXT.dialogs.pictures, extensions: ['png', 'jpg', 'jpeg', 'webp', 'PNG', 'JPG', 'JPEG', 'WEBP'] }],
          ...(defaultDir ? { defaultPath: defaultDir } : {}),
        };
        const r = await openDialog(id, opts);
        return r.canceled ? null : (r.filePaths[0] ?? null);
      },
      pickKit: async (id, defaultDir) => {
        const opts: Electron.OpenDialogOptions = {
          title: TEXT.dialogs.kitTitle,
          properties: ['openFile'],
          filters: [DESIGN_FILTER],
          ...(defaultDir ? { defaultPath: defaultDir } : {}),
        };
        const r = await openDialog(id, opts);
        return r.canceled ? null : (r.filePaths[0] ?? null);
      },
      pickTarget: async (id, defaultDir) => {
        const opts: Electron.OpenDialogOptions = {
          title: TEXT.dialogs.targetTitle,
          properties: ['openFile'],
          filters: [DESIGN_FILTER],
          ...(defaultDir ? { defaultPath: defaultDir } : {}),
        };
        const r = await openDialog(id, opts);
        return r.canceled ? null : (r.filePaths[0] ?? null);
      },
      pickFont: async (id, defaultDir) => {
        const r = await openDialog(id, {
          title: TEXT.surface.fonts.dialog,
          properties: ['openFile'],
          filters: [{ name: TEXT.surface.fonts.filter, extensions: ['ttf', 'otf', 'TTF', 'OTF'] }],
          ...(defaultDir ? { defaultPath: defaultDir } : {}),
        });
        return r.canceled ? null : (r.filePaths[0] ?? null);
      },
      pickModel: async (id, defaultDir) => {
        const opts: Electron.OpenDialogOptions = {
          title: TEXT.dialogs.modelTitle,
          properties: ['openFile'],
          filters: [{ name: TEXT.dialogs.models, extensions: [...MODEL_EXTENSIONS, ...MODEL_EXTENSIONS.map((e) => e.toUpperCase())] }],
          ...(defaultDir ? { defaultPath: defaultDir } : {}),
        };
        const r = await openDialog(id, opts);
        return r.canceled ? null : (r.filePaths[0] ?? null);
      },
      saveExport: async (id, defaultPath, format) => {
        const opts: Electron.SaveDialogOptions = {
          title: TEXT.dialogs.exportTitle,
          defaultPath,
          filters: [{ name: TEXT.dialogs.exportFilters[format], extensions: [format] }],
          properties: ['showOverwriteConfirmation', 'createDirectory'],
        };
        const r = await saveDialog(id, opts);
        return r.canceled || !r.filePath ? null : r.filePath;
      },
      saveImage: async (id, defaultPath) => {
        const opts: Electron.SaveDialogOptions = {
          title: TEXT.dialogs.imageTitle,
          defaultPath,
          filters: [{ name: TEXT.dialogs.imageFilter, extensions: ['png'] }],
          properties: ['showOverwriteConfirmation', 'createDirectory'],
        };
        const r = await saveDialog(id, opts);
        return r.canceled || !r.filePath ? null : r.filePath;
      },
      ask: async (id, q) => {
        const opts: Electron.MessageBoxOptions = {
          type: 'question',
          ...(q.title === undefined ? {} : { title: q.title }),
          message: q.message,
          ...(q.detail === undefined ? {} : { detail: q.detail }),
          buttons: q.buttons,
          cancelId: q.cancelId,
          defaultId: q.defaultId ?? 0,
          noLink: true,
        };
        return (await messageBox(id, opts)).response;
      },
    },
    windows: {
      create: (o) => tabWindows.openWindow(o),
      openTab: (win, file) => tabWindows.openTab(win, file),
      focusTab: (tab) => tabWindows.focusTab(tab),
      closeTab: (tab) => void tabWindows.closeTab(tab).catch((e: unknown) => console.warn(`tab ${tab} couldn't close: ${String(e)}`)),
      show: (tab) => tabWindows.showForDialog(tab),
      canAnswer: (tab) => {
        const wc = tabWindows.contentsOf(tab);
        return wc !== null && !wc.isCrashed() && !wc.isLoading();
      },
      setTitle: (win, title) => tabWindows.shellOf(win)?.setTitle(title),
      send: (tab, channel, payload) => tabWindows.contentsOf(tab)?.send(channel, payload),
    },
    settingsChanged: (s) => {
      keymap = settingsKeymap(s);
      rebuildMenu();
      tabWindows.pushAllStrips(); // the strip's tooltips name the keys
      prefs.send(prefsSettings(s));
      updates.sendDailyCheck(s.checkForUpdates);
    },
    documentChanged: (id) => {
      if (menuTab() === id) rebuildMenu();
      // The strip shows each tab's name and unsaved dot.
      const win = tabs.windowOf(id);
      if (win !== null) tabWindows.pushStrip(win);
    },
    docMeta: (id, path, opened) => {
      docs.send(id, { type: 'meta', path });
      guide?.notes.moved(id, path, opened);
      guide?.usage.moved(id, path, opened);
    },
    claudeAsks: (tab, q) => asClaudes(q, claudeOpening.get(tab) ?? null, pageCalls.of(tab), h.documentOf(tab)?.name ?? TEXT.document.untitled),
    movedOver: (from, to) => guide?.notes.movedOver(from, to),
    saveText: (id, written) => docs.saveText(id, written),
    // Claude's file rule per window: the user's picks and the project reach it, the window's grants and the worker.
    windowFiles: (id, grants) =>
      new WindowFiles({
        tellWorker: (root, allow, hint) => docs.send(id, { type: 'files', root, allow, hint }),
        grant: (f) => grants.grantFile(f),
        design: () => registry.pathOf(id),
      }),
  });

  // ---------------------------------------------------------------- the guide's notes and the usage log

  /** The guide panel's half in main: the notes on this PC, the usage log, and the tokens of Claude in the pane. */
  const guide = SWITCHES.guide
    ? {
        notes: new GuideNotesStore({ dir: userData, pathOf: (tab) => registry.pathOf(tab) }),
        usage: new UsageLog({
          dir: join(userData, 'usage'),
          version: app.getVersion(),
          pathOf: (tab) => registry.pathOf(tab),
          sessionBeside: (tab) => {
            const win = tabs.windowOf(tab);
            return win === null ? null : (panes?.session(win) ?? null);
          },
          paneRuns: () => panes?.running ?? false,
          changed: (tab, s) => tabWindows.contentsOf(tab)?.send(CHANNELS.usageChanged, s),
          mayDelete: async (tab) => (await messageBox(tabs.windowOf(tab), { type: 'question', message: TEXT.usage.deleteAsk, buttons: [TEXT.usage.deleteYes, TEXT.prefs.cancel], cancelId: 1, defaultId: 1, noLink: true })).response === 0,
          showInFolder: (file) => shell.showItemInFolder(file),
        }),
        tokens: new TokenListener({ used: (u) => guide?.usage.tokens(u), log: (m) => console.warn(m), running: () => panes?.running ?? false }),
      }
    : null;
  if (guide) {
    app.on('will-quit', () => {
      guide.usage.close();
      guide.tokens.close();
    });
  }

  // ---------------------------------------------------------------- Claude Code

  const pageCalls = new PageCalls((id, token, cmd) => sendTo(CHANNELS.claudeFile, id, { token, cmd }));
  /** The tabs open_design made whose page hasn't started yet, with the file each opens: what they ask is Claude's doing. */
  const claudeOpening = new Map<TabId, string>();
  const claudeTabs: ClaudeOpenDeps = {
    holder: (path) => h.tabWith(path),
    windowOf: (tab) => tabs.windowOf(tab),
    // Marks the window used last itself: Windows may refuse a background app the focus, so its focus event may not come.
    focusTab: (tab) => tabWindows.focusTab(tab),
    openTab: (win, file) => {
      const made = tabWindows.openTab(win, file);
      if (file !== null) {
        claudeOpening.set(made, file);
        const over = (): void => void claudeOpening.delete(made);
        tabWindows.ready(made).then(over, over);
      }
      return made;
    },
    ready: (tab) => tabWindows.ready(tab),
    closeTab: (tab) => void tabWindows.closeTab(tab).catch((e: unknown) => console.warn(`tab ${tab} couldn't close: ${String(e)}`)),
    page: (tab, cmd) => pageCalls.call(tab, cmd),
  };
  const host = appToolHost({
    ...(guide ? { ended: (c) => guide.usage.called(c) } : {}),
    modCatalog: () => h.catalogFeatures(),
    // The window used last and its active tab; never an older window's tab while it has none.
    target: () => checkedTarget(tabs.claudeTarget(), h),
    nameOf: (id) => h.documentOf(id)?.name ?? TEXT.document.untitled,
    tool: (id, name, args) => docs.tool(id, name, args),
    // open_design and new_design go where the user's own opens go (claude-open.ts, through tab-rules.ts); save to the tab's page.
    page: (id, cmd) => (cmd.kind === 'open' ? claudeOpen(claudeTabs, id, cmd.path) : cmd.kind === 'new' ? claudeNew(claudeTabs, id, cmd.name) : pageCalls.call(id, cmd)),
    files: (id) => h.filesOf(id),
    emptyFiles: (win) => h.windowFilesOf(win),
    // A window with no tab: new_design and open_design make a tab there, as New and Open in its empty pane do.
    startIn: (win, cmd) => claudeStartIn(claudeTabs, (w) => tabs.windows().includes(w), win, cmd),
    // Over the design it is about: a hidden tab is shown and its window brought forward first.
    ask: (id, message) =>
      askFileAccess(
        { windowOf: (t) => tabs.windowOf(t), activeOf: (w) => tabs.activeOf(w), showForDialog: (t) => tabWindows.showForDialog(t), box: async (w, o) => (await messageBox(w, o)).response },
        id,
        message,
      ),
    requests: new FileRequests(),
    // The game library tools: the service answers whether a library action can start, and the one list request.
    library: libraryForTools(library, (id, view) => tabWindows.contentsOf(id)?.send(CHANNELS.libraryListed, view)),
    pictures: async (id, urls, view) => {
      const batch = ++batchCount;
      const got = await fetchLinks(id, urls, 'claude', batch);
      // Nothing to add: the page has nothing to do, and the lines are the refusals.
      if (!got.some((g) => g.ok)) return got.map((g) => (g.ok ? g.url : g.why));
      return pictureCalls.ask(id, { pictures: got, view, batch });
    },
  });
  const endpoint = new EndpointSwitch({
    settings,
    start: () =>
      startEndpoint({
        dir: userData,
        connect: (t) => {
          createToolServer(host, { instructions: APP_INSTRUCTIONS })
            .connect(t)
            .catch((e: unknown) => console.warn(`a Claude Code connection couldn't start: ${String(e)}`));
        },
        log: (m) => console.warn(m),
      }),
    // Also after a switch that failed: Electron ticks a checkbox item itself, so the menu is rebuilt from what is so,
    // and the Preferences switch follows.
    changed: () => {
      rebuildMenu();
      prefs.send(prefsSettings(settings.read()));
    },
    clearStale: () => clearStaleEndpoint(userData),
  });
  const launcher = unpackedPath(at('../launcher/drydock-mcp-app.cjs'));
  /** The Claude desktop extension the build packs (scripts/build-launcher.ts), with the same launcher in it. */
  const extension = unpackedPath(at('../mcpb/Drydock.mcpb'));
  const install = { packaged: app.isPackaged, execPath: process.execPath, launcher };

  const agPluginOpts = (): AntigravityPluginOpts => ({
    home: app.getPath('home'),
    packaged: app.isPackaged,
    execPath: process.execPath,
    launcher,
    logoSource: unpackedPath(at('../icon/drydock-icon.svg')),
    platform: process.platform,
    appImage: process.env['APPIMAGE'] ?? null,
  });

  /**
   * Help › Connect AI Assistant…: switches the endpoint on if it is off, then shows the ways to connect
   * Claude Code and Antigravity (extension, plugin, command, MCP JSON) and the way to turn it off.
   */
  async function connectClaude(): Promise<void> {
    // Over the Preferences window when its switch asked, else over the menu's window.
    const focused = BrowserWindow.getFocusedWindow();
    const boxOver: WinId | null = focused !== null && focused === prefsWin ? asWin(focused.id) : menuWindow();
    if (!endpoint.on) {
      try {
        await endpoint.set(true);
      } catch (e) {
        const opts: Electron.MessageBoxOptions = { type: 'error', message: TEXT.claude.couldNotStart(e instanceof Error ? e.message : String(e)) };
        void messageBox(boxOver, opts);
        return;
      }
    }
    const cmd = connectCommand(install);
    const json = mcpJsonEntry(install);
    const agOpts = agPluginOpts();
    const agStatus = antigravityPluginStatus(agOpts);
    // Preferences closing while its box is up answers Close (connectQuestion says why that is kept).
    const ask = async (box: { detail: string; buttons: string[]; choices: ConnectChoice[] }, title: string, message: string): Promise<ConnectChoice> =>
      choiceOf(box, (await messageBox(boxOver, connectQuestion(box, title, message))).response);
    let choice = await ask(connectBox({ command: cmd, platform: process.platform, agStatus }), TEXT.aiAssistant.menuConnect, TEXT.claude.isOn);
    if (choice === 'others') choice = await ask(otherWaysBox({ command: cmd, json }), TEXT.claude.otherTitle, TEXT.claude.otherTitle);
    if (choice === 'show') {
      if (!existsSync(extension)) {
        const missing: Electron.MessageBoxOptions = { type: 'error', message: TEXT.claude.noExtension };
        void messageBox(boxOver, missing);
        return;
      }
      // Shown, not opened: opening hands the file to the desktop app as a chat attachment. It is installed from the app's settings.
      shell.showItemInFolder(extension);
    }
    if (choice === 'agInstall' || choice === 'agUpdate') {
      try {
        installAntigravityPlugin(agOpts);
      } catch (e) {
        void messageBox(boxOver, { type: 'error', message: e instanceof Error ? e.message : String(e) });
      }
    }
    if (choice === 'agRemove') {
      try {
        removeAntigravityPlugin({ home: agOpts.home });
      } catch (e) {
        void messageBox(boxOver, { type: 'error', message: e instanceof Error ? e.message : String(e) });
      }
    }
    if (choice === 'copyCommand') clipboard.writeText(cmd);
    if (choice === 'copyJson') clipboard.writeText(json);
    if (choice === 'turnOff') await endpoint.set(false);
  }
  // On quit the endpoint closes and its file goes; the setting stays, so it is on again at the next start.
  app.on('will-quit', () => void endpoint.close().catch(() => undefined));

  // ---------------------------------------------------------------- the Claude pane

  /** Each window's Claude pane (claude-pane.ts); null while its switch is off. */
  const panes: ClaudePanes | null = SWITCHES.claudePane
    ? new ClaudePanes({
        page: at('../renderer/claude.html'),
        preload: at('../preload/claude-preload.cjs'),
        ptyFolder: () => dirname(unpackedPath(createRequire(import.meta.url).resolve('node-pty/package.json'))),
        attach: (win, view) => tabWindows.addPane(win, view),
        detach: (win, view) => tabWindows.removePane(win, view),
        changed: (win) => tabWindows.layout(win),
        leave: (win) => tabWindows.refocus(win),
        wire: (win, wc) => {
          wc.on('focus', () => tabWindows.paneHasKeys(win));
          wc.on('before-input-event', (e, input) => {
            const a = keyForMain(input, process.platform, keymap, PANE_KEYS);
            if (a === null) return;
            e.preventDefault();
            command(a);
          });
        },
        height: { read: () => settings.read().claudePaneHeight, save: (px) => void settings.update({ claudePaneHeight: px }) },
        told: { read: () => settings.read().claudePaneTold, save: () => void settings.update({ claudePaneTold: true }) },
        aiProvider: { read: () => settings.read().aiProvider, save: (provider) => void settings.update({ aiProvider: provider }) },
        antigravityPlugin: agPluginOpts(),
        connects: () => endpoint.on || settings.read().claudeEndpoint,
        connect: async () => {
          if (!endpoint.on) await endpoint.set(true);
        },
        mcpConfig: mcpJsonEntry(install),
        folder: (win) => h.windowFilesOf(win).base ?? documentsDir(),
        environment: async (session) => (guide ? guide.tokens.environment(session, process.env) : null),
        // As a design from a second launch: its tab comes forward, or it opens anew.
        openDesign: (_win, path) => h.openFromLaunch(path),
        openPicture: (path) => void shell.openPath(path),
        openText: (path) => void shell.openPath(path),
        openFolder: (path) => void shell.openPath(path),
        showInFolder: (path) => shell.showItemInFolder(path),
        openWeb: (url) => void shell.openExternal(url),
        log: (m) => console.warn(m),
      })
    : null;
  panes?.register(ipcMain);

  // ---------------------------------------------------------------- a newer version

  const installed = installedAs({ packaged: app.isPackaged, execPath: process.execPath, env: process.env, platform: process.platform });
  /** Looks for a newer Drydock and puts it in (update.ts); null while its switch is off. */
  const updater: Updater | null = SWITCHES.updates
    ? new Updater({
        version: app.getVersion(),
        platform: process.platform,
        installed,
        dir: join(userData, 'update'),
        settings: {
          daily: () => settings.read().checkForUpdates,
          askedAt: () => settings.read().updateAskedAt,
          saveAskedAt: (ms) => void settings.update({ updateAskedAt: ms }),
        },
        fetch: fetcher,
        openPage: (url) => void shell.openExternal(url),
        quit: () => app.quit(),
        log: (m) => console.warn(m),
      })
    : null;
  // The installer can't give its Start menu entry the app's id without another plug-in; pinned without it, Drydock would
  // have two taskbar buttons. Only an entry that is there: one the user deleted stays away.
  if (installed?.how === 'nsis') {
    try {
      shell.writeShortcutLink(join(app.getPath('appData'), 'Microsoft', 'Windows', 'Start Menu', 'Programs', 'Drydock.lnk'), 'update', { target: process.execPath, appUserModelId: APP_ID });
    } catch {
      // The entry works as it is.
    }
  }
  const updates = new UpdateWindow({
    create: () => {
      const win = new BrowserWindow(updateWindowOptions(at('../preload/update-preload.cjs'), ICON));
      win.removeMenu();
      win.on('page-title-updated', (e) => e.preventDefault());
      void win.loadFile(at('../renderer/update.html'));
      return win;
    },
  });
  updater?.onStatus((s) => {
    tabWindows.pushAllStrips();
    updates.sendStatus(s);
  });
  const updateCall = (c: UpdateCall): void => {
    if (c === 'check') updater?.check();
    else if (c === 'get') updater?.get();
    else updater?.restart();
  };
  registerUpdateIpc(ipcMain, updates, {
    info: () => ({
      version: app.getVersion(),
      build: __DRYDOCK_BUILD__,
      checkForUpdates: settings.read().checkForUpdates,
      status: updater?.status ?? { is: 'noAddress' },
    }),
    call: updateCall,
    setDailyCheck: (on) => {
      void h.updateSettings({ checkForUpdates: on }).catch((e: unknown) => console.warn(`daily update check couldn't be saved: ${String(e)}`));
    },
  });
  /** Help › Check for Updates…: opens the dedicated Updates window and checks now. */
  const checkUpdates = (): void => {
    if (!updater) return;
    updates.open();
    updater.check();
  };

  // ---------------------------------------------------------------- Preferences

  // The settings as the Preferences page shows them: the Claude switch as the endpoint is now (a start that failed
  // leaves it off, whatever the file says).
  function prefsSettings(s: Settings): Settings {
    return { ...s, claudeEndpoint: endpoint.on };
  }
  const prefsDeps: PrefsDeps = {
    create: () => {
      const win = new BrowserWindow(prefsWindowOptions(at('../preload/prefs-preload.cjs'), ICON));
      prefsWin = win;
      win.on('closed', () => {
        if (prefsWin === win) prefsWin = null;
      });
      // No menu bar: the app menu's keys belong to the design windows. No key listener of main's either (New, Close):
      // a key pressed while the page captures a new one must reach the page.
      win.removeMenu();
      win.on('page-title-updated', (e) => e.preventDefault());
      void win.loadFile(at('../renderer/prefs.html'));
      return win;
    },
    settings: () => prefsSettings(settings.read()),
    updates: updater?.hasAddress ?? false,
    update: (patch) => h.updateSettings(patch),
    pickDefaultProject: async (parent) => prefsSettings(await h.pickDefaultProject(asWin(parent.id))),
    pickHookFolder: async (parent) => {
      const r = await h.pickHookFolder(asWin(parent.id));
      return { settings: prefsSettings(r.settings), text: r.text };
    },
    pickCharacter: async (parent) => {
      const r = await h.pickCharacter(asWin(parent.id));
      return { settings: prefsSettings(r.settings), text: r.text };
    },
    // Quiet toggle in Preferences: enables or disables the endpoint without popping the Connect modal over Preferences.
    setClaude: async (on) => {
      await endpoint.set(on);
    },
  };
  const prefs = new Preferences(prefsDeps);
  const requirePrefsOwner = (e: IpcMainInvokeEvent): void => {
    if (!prefs.owns(e)) throw new Error('Not the Preferences window.');
  };
  ipcMain.handle(PREFS_CHANNELS.agStatus, (e) => {
    requirePrefsOwner(e);
    const s = antigravityPluginStatus(agPluginOpts());
    return { installed: s.installed, version: s.installed ? app.getVersion() : null, dir: s.dir, stale: s.installed && !s.upToDate };
  });
  ipcMain.handle(PREFS_CHANNELS.agInstall, (e) => {
    requirePrefsOwner(e);
    try {
      const r = installAntigravityPlugin(agPluginOpts());
      return { ok: true as const, dir: r.dir };
    } catch (err) {
      return { ok: false as const, message: err instanceof Error ? err.message : String(err) };
    }
  });
  ipcMain.handle(PREFS_CHANNELS.agRemove, (e) => {
    requirePrefsOwner(e);
    try {
      const ok = removeAntigravityPlugin({ home: app.getPath('home') });
      return ok ? { ok: true as const } : { ok: false as const, message: TEXT.aiAssistant.removePluginFailed };
    } catch (err) {
      return { ok: false as const, message: err instanceof Error ? err.message : String(err) };
    }
  });
  ipcMain.handle(PREFS_CHANNELS.connectAi, async (e) => {
    requirePrefsOwner(e);
    await connectClaude();
  });

  // ---------------------------------------------------------------- About

  // Help › About Drydock. Its texts are read from dist/about (unpacked from app.asar) by fixed names; its one link is
  // a fixed path, opened by the system: Chromium's licenses beside the executable.
  const aboutInfo = () =>
    readAboutInfo({ version: app.getVersion(), build: __DRYDOCK_BUILD__, aboutDir: unpackedPath(at('../about')) });
  const ABOUT_TARGETS: Readonly<Record<AboutLink, string>> = {
    chromiumLicenses: join(dirname(process.execPath), 'LICENSES.chromium.html'),
  };
  const about = new AboutWindow({
    create: () => {
      const win = new BrowserWindow(aboutWindowOptions(at('../preload/about-preload.cjs'), ICON));
      // No menu bar and no key listener of main's: Esc and Tab are the page's.
      win.removeMenu();
      win.on('page-title-updated', (e) => e.preventDefault());
      // The page never stays off about.html: the app-wide guard stops every move it asks for and loads it again after
      // one to about:blank (navigation-guard.ts).
      void win.loadFile(at('../renderer/about.html'));
      return win;
    },
    info: aboutInfo,
  });
  registerAboutIpc(ipcMain, about, {
    info: aboutInfo,
    openLink: (link) => {
      const target = ABOUT_TARGETS[link];
      if (!existsSync(target)) return console.warn(`About: ${target} isn't there`);
      void shell.openPath(target).then((err) => {
        if (err) console.warn(`About: ${target} couldn't be opened: ${err}`);
      });
    },
  });

  // ---------------------------------------------------------------- bug reports and the welcome

  const report = new BugReport({
    log: errors,
    build: __DRYDOCK_BUILD__,
    preload: at('../preload/reader-preload.cjs'),
    page: at('../renderer/reader.html'),
    aboutDir: unpackedPath(at('../about')),
    icon: ICON,
    settings: () => prefsSettings(settings.read()),
    zoom: { read: () => settings.read().readerZoom, save: (percent) => void settings.update({ readerZoom: percent }) },
    shape: () => {
      const id = menuTab();
      return id === null ? Promise.resolve(null) : docs.shape(id);
    },
    names: () => {
      const s = settings.read();
      const open = tabs.windows().flatMap((w) => tabs.tabsOf(w).flatMap((t) => h.documentOf(t)?.name ?? []));
      return [...open, ...s.recentFiles, ...s.recentProjects];
    },
  });

  /** The Help actions of this part, from any window: true when `a` is one. */
  function helpAction(a: ActionId): boolean {
    if (a === 'help.diagnostics') void report.diagnostics().catch((e: unknown) => console.error('the diagnostics failed', e));
    else if (a === 'help.logFolder') void report.showLogFolder().catch((e: unknown) => console.warn(`the log's folder couldn't be opened: ${String(e)}`));
    else if (a === 'help.guide') report.guide(GETTING_STARTED);
    else if (a === 'help.wiki') report.guide();
    else if (a === 'help.welcome') {
      welcome.askAgain();
      const win = menuWindow();
      if (win !== null && tabs.activeOf(win) === null) tabWindows.pushStrip(win);
      else tabWindows.openWindow({ file: null, from: null });
    } else return false;
    return true;
  }

  /** A button or choice of the welcome in window `win`. */
  async function welcomeCall(win: WinId, call: WelcomeCall): Promise<void> {
    if (call.do === 'guide') report.guide(GETTING_STARTED);
    else if (call.do === 'claude') await connectClaude();
    else if (call.do === 'preferences') prefs.openPreferences();
    else {
      const { do: _, ...patch } = call;
      await h.updateSettings(patch);
    }
    tabWindows.pushStrip(win);
  }

  /**
   * Main's own actions (MAIN_ACTIONS) for tab `id`: New (a new tab), Open in New Window, Close Tab, Next and
   * Previous Tab, Connect Claude Code and About. True when `a` is one and main took it.
   */
  function mainAction(id: TabId | null, a: ActionId): boolean {
    if (helpAction(a)) return true;
    if (a === 'app.preferences') prefs.openPreferences();
    else if (a === 'help.about') about.open();
    else if (a === 'help.checkUpdates') checkUpdates();
    else if (a === 'help.claudePane') {
      const win = id === null ? menuWindow() : tabs.windowOf(id);
      if (win !== null) panes?.toggle(win);
    }
    else if (a === 'file.openInNewWindow') void h.openInNewWindowDialog(id).catch(() => undefined);
    else if (a === 'help.connectClaude') void connectClaude().catch((e: unknown) => console.warn(`Connect Claude Code failed: ${String(e)}`));
    else if (a === 'tab.next' || a === 'tab.previous') {
      const win = id === null ? null : tabs.windowOf(id);
      const to = win === null ? null : tabs.step(win, a === 'tab.next' ? 1 : -1);
      if (to !== null) tabWindows.activate(to);
    } else return id !== null && h.runAction(id, a);
    return true;
  }

  /** What a window with no tab does its own actions with (New, Open, Preferences: empty-window.ts). */
  const emptyDeps: EmptyWindowDeps = {
    openTab: (win) => tabWindows.openTab(win, null),
    openDialogIn: (win) => h.openDialogIn(win),
    preferences: () => prefs.openPreferences(),
    about: () => about.open(),
    claudePane: (win) => panes?.toggle(win),
    checkUpdates,
    openInNewWindowIn: (win) => h.openInNewWindowDialogIn(win),
  };

  /**
   * A menu click: main does its own actions itself, and New, Open and Preferences for a menu's window with no tab; the
   * rest go to the page of the menu's tab (menuTab).
   */
  function command(a: ActionId): void {
    const id = menuTab();
    const win = menuWindow();
    // A question up over the menu's window blocks it, menu and all, as the native box did.
    if (questionUp(win)) return;
    if (helpAction(a)) return;
    if (id === null && win !== null && windowAction(emptyDeps, win, a)) return;
    if (mainAction(id, a)) return;
    tabWindows.contentsOf(id)?.send(CHANNELS.command, a);
  }

  /** The tabs whose Preview runs: its page has every key, Ctrl+W among them, as one holds Ctrl there to free the cursor and W to walk. */
  const previewing = new Set<TabId>();
  const plays = (win: WinId): boolean => {
    const tab = tabs.activeOf(win);
    return tab !== null && previewing.has(tab);
  };
  /** The windows laid out with the ship over all of them. */
  const playing = new Set<WinId>();
  /** Window `win`'s shown tab may have begun to play its ship, or be done with it: the strip and the Claude pane make room, or have theirs again. */
  const playsNow = (win: WinId): void => {
    const on = plays(win);
    if (on === playing.has(win)) return;
    if (on) playing.add(win);
    else playing.delete(win);
    panes?.setAside(win, on);
    tabWindows.layout(win);
  };

  /** Main's keys (keyForMain) from a tab's page (done for that tab, the shown one: only it holds the keys) or a window's strip (for its active tab). */
  const mainKeys = (id: () => TabId | null) => (e: Electron.Event, input: Electron.Input): void => {
    const tab = id();
    const a = keyForMain(input, process.platform, keymap);
    // The ship that plays has every key but the one that calls the Claude pane.
    if (tab !== null && previewing.has(tab) && a !== 'help.claudePane') return;
    if (a === null) return;
    e.preventDefault();
    mainAction(tab, a);
  };

  /** Tab `id`'s own state in main, dropped as it closes or its page is gone: Claude's waiting calls and downloads. */
  const dropCalls = (id: TabId): void => {
    const played = previewing.delete(id);
    const win = tabs.windowOf(id);
    if (played && win !== null) playsNow(win);
    pageCalls.dropWindow(id);
    linkAsks.dropWindow(id);
    pictureCalls.dropWindow(id);
    stopBatches(id);
  };

  /**
   * A tab's page: its crash flow and main's keys. A page that is gone (it crashed, or its own script moved it to
   * about:blank) can't end a drag it started: the document worker lets go of busy, so Claude's calls go on. Nor can it
   * answer a file command. Its unsaved work is written to the recovery copy, and the page is loaded again on the file
   * it had, which offers the copy back (page-lost.ts). A second loss within a minute is not reloaded: a design that
   * stops the page as it loads would loop.
   */
  const wireTab = (id: TabId, wc: Electron.WebContents): void => {
    // The tab's losses, crashes and moves to about:blank together, for the loop guard (page-lost.ts).
    const losses: number[] = [];
    const lost = (loss: PageLoss): void => {
      void tabPageLost(
        {
          pageReset: () => docs.pageReset(id),
          dropCalls: () => dropCalls(id),
          hasTab: () => h.hasTab(id),
          pageGone: () => h.pageGone(id),
          reload: (url) => {
            const page = tabWindows.contentsOf(id);
            if (!page) return false;
            if (url === null) page.reload();
            else void page.loadURL(url).catch((e: unknown) => console.warn(`tab ${id}'s page couldn't be loaded again: ${String(e)}`));
            return true;
          },
          // The page's notice goes once the reloaded page is listening; one sent later (a copy still being written)
          // goes at once, or at its load if it is loading.
          tell: (text) => {
            const page = tabWindows.contentsOf(id);
            if (!page) return;
            if (page.isLoading()) {
              page.once('did-finish-load', () => {
                if (!page.isDestroyed()) page.send(CHANNELS.notice, text);
              });
            } else {
              page.send(CHANNELS.notice, text);
            }
          },
          loopBox: ({ dirty, copy, lost, notice }) => {
            if (!tabWindows.shellOfTab(id)) return;
            const opts: Electron.MessageBoxOptions = {
              type: 'warning',
              // An earlier copy is named, and the detail says the latest changes weren't in it.
              // Named: the tab that stopped may not be the one shown.
              message: crashLoopMessage({ name: h.documentOf(id)?.name ?? TEXT.document.untitled, dirty, copy }),
              ...(lost && notice !== null ? { detail: notice } : {}),
              buttons: [TEXT.claude.close],
              noLink: true,
            };
            void messageBox(tabs.windowOf(id), opts);
          },
          dirty: () => h.documentOf(id)?.dirty ?? false,
          warn: (m) => console.warn(`tab ${id}: ${m}`),
        },
        losses,
        loss,
        Date.now(),
      );
    };
    wc.on('render-process-gone', (_e, details) => {
      // The page's Library panel and box went with it: they want no status until a page opens them again.
      library.pageGone(id);
      if (details.reason === 'clean-exit') {
        docs.pageReset(id);
        dropCalls(id);
        return;
      }
      lost({ how: 'crashed' });
    });
    // A page that moved itself to about:blank is reloaded as a crashed one is, not by the guard's plain reload.
    onBlank(wc, (home) => {
      // The page's Library panel and box went with it, as for a crash.
      library.pageGone(id);
      lost({ how: 'moved', home });
    });
    // New, Close Tab and the tab switches are main's to do, so main takes their keys, as the user's keymap
    // has them, before the page sees them.
    // Real key presses and webContents.sendInputEvent reach here; Playwright's (sent through the debugger) don't.
    wc.on('before-input-event', mainKeys(() => id));
  };

  /**
   * Asks window `win` about its unsaved tabs (h.closeWindowAttempt: one question for one tab, one listing question for
   * several), each tab shown while it is asked about or saved. True when the window may close.
   */
  /** A quit's state (before-quit, below): its loop is asking; every window said close, so the next quit goes ahead. */
  let quitting = false;
  let quitAsked = false;
  const askToClose = async (win: WinId): Promise<boolean> =>
    (await h.closeWindowAttempt(win, (tab) => tabWindows.activate(tab))) === 'close';
  /**
   * The windows main is closing itself, after their close question or a quit's: such a close goes ahead even while
   * another question is up over the window, which then answers Cancel (question-overlay.ts), as a native box did when
   * its window closed. The user's own close waits for the question (wireWindow).
   */
  const closingByMain = new Set<WinId>();
  const closeByMain = (win: WinId): void => {
    const shell = tabWindows.shellOf(win);
    if (!shell) return;
    closingByMain.add(win);
    shell.close();
  };

  /**
   * A window's shell: the menu and the keys follow its focus, its close asks about its unsaved tabs, and its strip page
   * reloads if it stops.
   */
  /** Each empty window's kept copies, as last read: the strip is drawn without a look at the disk. */
  const keptOf = new Map<WinId, KeptCopy[]>();
  const refreshKept = (win: WinId): void => {
    void h
      .keptForWindow(win)
      .then((list) => {
        keptOf.set(win, list);
        tabWindows.pushStrip(win);
      })
      .catch((e: unknown) => console.warn(`the kept copies couldn't be listed: ${String(e)}`));
  };

  const wireWindow = (win: WinId, shellWin: BrowserWindow): void => {
    shellWin.on('focus', () => {
      // Another window may have opened or discarded one since.
      if (tabs.activeOf(win) === null) refreshKept(win);
      tabWindows.refocus(win); // the keys go to the shown tab, not the strip
      rebuildMenu(); // the menu shows this window's undo, redo and Object or Mesh menu
    });
    shellWin.on('close', (e) => {
      const byMain = closingByMain.delete(win);
      // A question is up over the window: the user's close does nothing, as with the native box, which kept the window
      // from taking clicks; it is answered first.
      if (!byMain && questions.isUp(asParent(shellWin))) {
        e.preventDefault();
        return;
      }
      // Nothing to ask, or every tab already answered for (this close follows the question, or a quit's): it goes.
      if (h.mayCloseWindowNow(win)) return;
      e.preventDefault();
      // A window with something to ask holds up a quit that was going ahead (a window opened after the quit asked):
      // the next quit asks again.
      quitAsked = false;
      // A second close while the question shows asks nothing (closeWindowAttempt keeps).
      void askToClose(win)
        .then((goes) => {
          if (goes) closeByMain(win);
          else updater?.quitStopped(); // it held up a quit that was going ahead
        })
        .catch((err: unknown) => console.warn(`window ${win} couldn't ask about its unsaved tabs: ${String(err)}`));
    });
    // After TabWindows has taken the window's tabs down.
    shellWin.on('closed', () => {
      closingByMain.delete(win);
      panes?.drop(win);
      playing.delete(win);
      // The Preferences, About and Updates windows don't keep the app running on their own: they close with the last design window.
      if (tabs.windows().length === 0) {
        prefs.close();
        about.close();
        updates.close();
      }
      rebuildMenu(); // the menu goes to the window used last
    });
    // The title is main's (windowTitle); the strip page's <title> never replaces it.
    shellWin.on('page-title-updated', (e) => e.preventDefault());
    // Main's keys also while the strip has the focus. With no tab, the shell page holds the keys (TabWindows gives it
    // the focus) and main takes only New, Open and Preferences there; every other key does nothing.
    const tabKeys = mainKeys(() => tabs.activeOf(win));
    shellWin.webContents.on('before-input-event', (e, input) => {
      if (tabs.activeOf(win) !== null) return tabKeys(e, input);
      const a = emptyWindowKey(input, process.platform, keymap);
      if (a === null) return;
      e.preventDefault();
      windowAction(emptyDeps, win, a);
    });
    // A strip page that stops is loaded again; the tabs' pages under it go on.
    shellWin.webContents.on('render-process-gone', (_e, details) => {
      if (details.reason === 'clean-exit' || shellWin.isDestroyed()) return;
      console.warn(`window ${win}'s tab strip stopped (${details.reason}); it is loaded again`);
      shellWin.webContents.reload();
    });
  };

  const tabWindows = new TabWindows({
    tabs,
    h,
    docs,
    files: {
      shellPage: at('../renderer/shell.html'),
      shellPreload: at('../preload/shell-preload.cjs'),
      tabPage: at('../renderer/index.html'),
      tabPreload: at('../preload/preload.cjs'),
      icon: ICON,
    },
    wireTab,
    wireWindow,
    plays,
    version: () => app.getVersion(),
    ...(panes ? { pane: (win) => panes.shown(win), keysToPane: (win) => panes.takeKeys(win), tabHasKeys: (win) => panes.tabHasKeys(win) } : {}),
    // The strip tells of a version that is there, not of the asking.
    ...(updater
      ? {
          update: () => {
            const s = updater.status;
            return s.is === 'available' || s.is === 'fetching' || s.is === 'ready' ? s : null;
          },
        }
      : {}),
    welcome: (win, empty) => {
      if (!welcome.shows(win, empty)) return null;
      const s = settings.read();
      return { units: s.units, previewKeys: s.previewKeys, emulate3Button: s.emulate3Button, ...(updater?.hasAddress ? { checkForUpdates: s.checkForUpdates } : {}) };
    },
    // A question up over a window keeps the keys there, and stays over a tab opened under it.
    keysToQuestion: (win, raise) => {
      const shell = tabWindows.shellOf(win);
      if (!shell) return false;
      return raise ? questions.raise(asParent(shell)) : questions.focus(asParent(shell));
    },
    dropTab: (id) => {
      keepers.delete(id);
      guide?.usage.dropTab(id);
      guide?.notes.dropTab(id);
      dropCalls(id);
      // Its library action is withdrawn (or left to the game when taken) and the action slot freed; its status asking stops.
      library.dropTab(id);
    },
    tips: () => ({
      add: withKeys(TEXT.tabs.add, keymap),
      close: withKeys(TEXT.tabs.close, keymap),
      closeOther: TEXT.tabs.closeOther,
      unsaved: TEXT.tabs.unsaved,
      waiting: TEXT.tabs.waiting,
      newDesign: withKeys(TEXT.empty.newTip, keymap),
      open: withKeys(TEXT.empty.openTip, keymap),
    }),
    shown: (win, tab) => {
      // The window's title is its shown tab's design; the menu acts on that tab.
      const doc = h.documentOf(tab);
      tabWindows.shellOf(win)?.setTitle(doc ? windowTitle(doc.name, doc.dirty) : TEXT.app.name);
      rebuildMenu();
      playsNow(win);
    },
    // No tab: the window is the app's, and the menu grays what needs a design.
    kept: (win) => keptOf.get(win) ?? [],
    shownEmpty: (win) => {
      refreshKept(win);
      playsNow(win);
      tabWindows.shellOf(win)?.setTitle(TEXT.app.name);
      rebuildMenu();
    },
    // The list as main holds it, with no look at the disk: a file on an offline share could block this thread for
    // seconds at every strip push. A file gone since is found on its click, which drops it and says so (openRecent).
    recent: () => recentShown(settings.read().recentFiles, () => true, app.getPath('home'), process.platform).shown,
    shownPath: (p) => shownFolder(p, app.getPath('home'), process.platform),
  });

  /** Which tab sent a call: only an app page's main frame counts. */
  const idOf = (e: IpcMainEvent | IpcMainInvokeEvent): TabId | null => {
    if (e.senderFrame === null || e.senderFrame !== e.sender.mainFrame) return null;
    return tabWindows.tabOfContents(e.sender);
  };
  const allowAppOrShell = (e: IpcMainInvokeEvent): boolean => {
    if (e.senderFrame === null || e.senderFrame !== e.sender.mainFrame) return false;
    const id = idOf(e);
    if (id !== null && h.hasTab(id)) return true;
    return tabWindows.winOfShell(e.sender) !== null;
  };
  registerIpc(ipcMain, h, idOf, skyPlace(process.env), allowAppOrShell);
  registerPrefsIpc(ipcMain, prefs, prefsDeps);

  // Mod Manager (Tools > Mods...) and .SoH DRMODPK\x1a pack IPC handlers.
  const modsExtraDirs = () => ({ kit: unpackedPath(at('../mods')), flat: process.env.DRYDOCK_MODS_DIR || null });
  const bundledModLoaderDir = () => unpackedPath(at('../mod-loader'));
  const requireAppOrShell = (e: IpcMainInvokeEvent): void => {
    if (e.senderFrame === null || e.senderFrame !== e.sender.mainFrame) {
      throw new Error('Not a Drydock window.');
    }
    const id = idOf(e);
    if (id !== null && h.hasTab(id)) return;
    if (tabWindows.winOfShell(e.sender) !== null) return;
    throw new Error('Not a Drydock design tab or start window.');
  };
  ipcMain.handle(MODS_CHANNELS.status, async (e, clientBinaryPath?: unknown) => {
    requireAppOrShell(e);
    const dir = managedModsDir();
    await ensureBundledHook(dir, bundledModLoaderDir());
    await ensureBundledKitMods(dir, modsExtraDirs().kit, TRUSTED_MOD_KEYS);
    const [hookInstalled, hookSha256, hookVersion, installed, ms, logLines, cached] = await Promise.all([
      hookPluginExists(dir),
      readHookSha256(dir),
      readInstalledHookVersion(dir),
      listManagedMods(dir, TRUSTED_MOD_KEYS, modsExtraDirs()),
      readManagedSettings(dir),
      readModsLog(dir, 200),
      readCachedIndex(dir, MODS_KEY),
    ]);
    const hookRelease = process.platform === 'win32' ? cached?.hooks.win32 : cached?.hooks.linux;
    const hookUpdateVersion =
      hookRelease &&
      hookRelease.sha256.toLowerCase() !== hookSha256 &&
      (!hookVersion || compareSemver(hookRelease.version, hookVersion) >= 0)
        ? hookRelease.version
        : null;
    const explicitClient = typeof clientBinaryPath === 'string' && clientBinaryPath.trim() !== '' ? clientBinaryPath.trim() : undefined;
    let effectiveClientPath: string | null = explicitClient ?? null;
    if (!effectiveClientPath && ms.clientBinaryPath && existsSync(ms.clientBinaryPath)) {
      effectiveClientPath = ms.clientBinaryPath;
    }
    if (!effectiveClientPath) {
      effectiveClientPath = await detectDefaultClientBinary();
    }
    let clientBuild: { readonly platform: 'win32' | 'linux'; readonly md5: string; readonly stampOrBuildId: string } | null = null;
    let buildSupported: boolean | null = null;
    if (effectiveClientPath) {
      try {
        clientBuild = await readClientBuild(effectiveClientPath);
        const cachedSupported =
          process.platform === 'win32' ? cached?.hooks.win32?.supported_builds : cached?.hooks.linux?.supported_builds;
        const supported =
          cachedSupported && cachedSupported.length > 0
            ? cachedSupported
            : await readBundledSupportedBuilds(unpackedPath(at('../mod-loader')));
        buildSupported = supported.length > 0 ? checkBuildSupported(clientBuild, supported) : null;
      } catch {
        clientBuild = null;
        buildSupported = false;
      }
    }
    return {
      managedDir: dir,
      hookInstalled,
      hookFile: hookPluginFileName(),
      ...(hookVersion ? { hookVersion } : {}),
      hookSha256,
      hookUpdateVersion,
      clientBinaryPath: effectiveClientPath,
      clientBuild,
      buildSupported,
      installed: installed.map(({ id, manifest, signed, signer, broken, enabled, options, source }) => ({
        id,
        manifest,
        signed,
        ...(signer ? { signer } : {}),
        broken,
        enabled,
        options: manifest ? (sanitizeModOptionsForMod(manifest, options) ?? {}) : {},
        ...(source !== undefined ? { source } : {}),
      })),
      servers: ms.servers,
      ...(ms.displayOwners && Object.keys(ms.displayOwners).length > 0 ? { displayOwners: ms.displayOwners } : {}),
      ...(ms.hideUnnamedSystems ? { hideUnnamedSystems: true } : {}),
      platform: process.platform,
      ...(ms.useXwayland ? { useXwayland: true } : {}),
      logLines,
    };
  });
  ipcMain.handle(MODS_CHANNELS.catalog, async (e) => {
    requireAppOrShell(e);
    const cached = await readCachedIndex(managedModsDir(), MODS_KEY);
    if (!cached) {
      return { updated: null, hookVersion: null, supportedBuilds: [], entries: [] };
    }
    const hook = process.platform === 'win32' ? cached.hooks.win32 : cached.hooks.linux;
    return {
      updated: cached.updated,
      hookVersion: hook?.version ?? null,
      supportedBuilds: hook?.supported_builds ?? [],
      entries: cached.entries.map(({ id, name, description, kind, pack_type, category, version, sha256, size, url, uses, preview }) => ({
        id,
        name,
        description,
        kind,
        ...(pack_type !== undefined ? { pack_type } : {}),
        ...(category !== undefined ? { category } : {}),
        version,
        sha256,
        size,
        url,
        uses,
        preview,
      })),
    };
  });
  ipcMain.handle(MODS_CHANNELS.install, async (e, zipBytes: unknown, expectedSha256: unknown) => {
    requireAppOrShell(e);
    if (!(zipBytes instanceof Uint8Array)) return { ok: false, reason: 'Archive bytes are required.' };
    if (expectedSha256 !== null && typeof expectedSha256 !== 'string') return { ok: false, reason: 'Expected SHA-256 must be a string or null.' };
    try {
      const id = await installArchive(zipBytes, expectedSha256 as string | null, { managedDir: managedModsDir(), publicKey: TRUSTED_MOD_KEYS });
      return { ok: true, id };
    } catch (err) {
      return { ok: false, reason: err instanceof Error ? err.message : String(err) };
    }
  });
  ipcMain.handle(MODS_CHANNELS.installCatalogEntry, async (e, id: unknown) => {
    requireAppOrShell(e);
    if (typeof id !== 'string' || !ID_RE.test(id)) {
      return { ok: false, reason: 'Invalid catalog mod ID.' };
    }
    const dir = managedModsDir();
    const cached = await readCachedIndex(dir, MODS_KEY);
    if (!cached) {
      return { ok: false, reason: 'No verified mod catalog is cached.' };
    }
    const entry = cached.entries.find((item) => item.id === id);
    if (!entry) {
      return { ok: false, reason: `Mod "${id}" was not found in the cached catalog.` };
    }
    return installCatalogEntry(entry, { managedDir: dir, publicKey: TRUSTED_MOD_KEYS });
  });
  ipcMain.handle(MODS_CHANNELS.remove, async (e, modId: unknown) => {
    requireAppOrShell(e);
    if (typeof modId !== 'string') return { ok: false, reason: 'Mod ID is required.' };
    try {
      await removeManagedMod(modId, managedModsDir());
      return { ok: true };
    } catch (err) {
      return { ok: false, reason: err instanceof Error ? err.message : String(err) };
    }
  });
  ipcMain.handle(MODS_CHANNELS.setEnabled, async (e, modId: unknown, enabled: unknown) => {
    requireAppOrShell(e);
    if (typeof modId !== 'string' || typeof enabled !== 'boolean') return { ok: false, reason: 'Invalid enable request.' };
    try {
      const dir = managedModsDir();
      const [cur, listed] = await Promise.all([
        readManagedSettings(dir),
        listManagedMods(dir, TRUSTED_MOD_KEYS, modsExtraDirs()),
      ]);
      const target = listed.find((m) => m.id === modId);
      await writeManagedSettings(applyModEnabled(cur, modId, enabled, target?.manifest), dir);
      return { ok: true };
    } catch (err) {
      return { ok: false, reason: err instanceof Error ? err.message : String(err) };
    }
  });
  ipcMain.handle(MODS_CHANNELS.setOption, async (e, modId: unknown, optionId: unknown, value: unknown) => {
    requireAppOrShell(e);
    if (typeof modId !== 'string' || typeof optionId !== 'string' || typeof value !== 'string') {
      return { ok: false, reason: 'Invalid option request.' };
    }
    try {
      const dir = managedModsDir();
      const cur = await readManagedSettings(dir);
      const nextModOpts = { ...(cur.options[modId] ?? {}) };
      if (value === '') delete nextModOpts[optionId];
      else nextModOpts[optionId] = value;
      const nextOptions = { ...cur.options };
      if (Object.keys(nextModOpts).length > 0) nextOptions[modId] = nextModOpts;
      else delete nextOptions[modId];
      await writeManagedSettings({ ...cur, options: nextOptions }, dir);
      return { ok: true };
    } catch (err) {
      return { ok: false, reason: err instanceof Error ? err.message : String(err) };
    }
  });
  ipcMain.handle(MODS_CHANNELS.setServers, async (e, servers: unknown) => {
    requireAppOrShell(e);
    if (!Array.isArray(servers) || !servers.every((s) => typeof s === 'string')) {
      return { ok: false, reason: 'Server list must be an array of IPv4 strings.' };
    }
    try {
      const dir = managedModsDir();
      const cur = await readManagedSettings(dir);
      await writeManagedSettings({ ...cur, servers: servers as string[] }, dir);
      return { ok: true };
    } catch (err) {
      return { ok: false, reason: err instanceof Error ? err.message : String(err) };
    }
  });
  ipcMain.handle(MODS_CHANNELS.pickClient, async (e) => {
    requireAppOrShell(e);
    const dir = managedModsDir();
    const cur = await readManagedSettings(dir);
    const id = idOf(e);
    const win = id !== null ? tabs.windowOf(id) : (tabWindows.winOfShell(e.sender) ?? menuWindow());
    const seed = cur.clientBinaryPath && existsSync(cur.clientBinaryPath)
      ? cur.clientBinaryPath
      : await detectDefaultClientBinary();
    const r = await openDialog(win, {
      title: 'Choose OpenShores Executable',
      properties: ['openFile'],
      ...(seed ? { defaultPath: dirname(seed) } : {}),
      ...(process.platform === 'win32'
        ? { filters: [{ name: 'Executable', extensions: ['exe', 'EXE'] }] }
        : {}),
    });
    if (r.canceled || !r.filePaths[0]) return { ok: false, cancelled: true };
    const chosen = r.filePaths[0];
    try {
      await writeManagedSettings({ ...cur, clientBinaryPath: chosen }, dir);
      return { ok: true, path: chosen };
    } catch (err) {
      return { ok: false, reason: err instanceof Error ? err.message : String(err) };
    }
  });
  ipcMain.handle(MODS_CHANNELS.launch, async (e, rawOpts?: unknown) => {
    requireAppOrShell(e);
    const dir = managedModsDir();
    const cur = await readManagedSettings(dir);
    const opts = rawOpts && typeof rawOpts === 'object' ? (rawOpts as { clientBinaryPath?: unknown; allowWithoutMods?: unknown }) : {};
    const explicit = typeof opts.clientBinaryPath === 'string' && opts.clientBinaryPath.trim() !== '' ? opts.clientBinaryPath.trim() : undefined;
    const effectiveClient = explicit ?? (cur.clientBinaryPath && existsSync(cur.clientBinaryPath) ? cur.clientBinaryPath : await detectDefaultClientBinary()) ?? undefined;
    if (explicit && explicit !== cur.clientBinaryPath) {
      await writeManagedSettings({ ...cur, clientBinaryPath: explicit }, dir).catch(() => undefined);
    }
    const allowWithoutMods = opts.allowWithoutMods === true;
    const result = await launchWithMods({
      ...(effectiveClient !== undefined ? { clientBinaryPath: effectiveClient } : {}),
      managedDir: dir,
      bundledHookDir: bundledModLoaderDir(),
      bundledKitDir: modsExtraDirs().kit,
      libraryHookDir: settings.read().libraryHookDir,
      allowWithoutMods,
      useXwayland: cur.useXwayland === true,
    });
    return {
      launched: result.launched,
      ...(result.withMods !== undefined ? { withMods: result.withMods } : {}),
      ...(result.unsupportedBuild !== undefined ? { unsupportedBuild: result.unsupportedBuild } : {}),
      ...(result.reason !== undefined ? { reason: result.reason } : {}),
    };
  });
  ipcMain.handle(MODS_CHANNELS.inspectSoh, async (e, fileBytes: unknown) => {
    requireAppOrShell(e);
    if (!(fileBytes instanceof Uint8Array)) return [];
    const list = await listManagedMods(managedModsDir(), MODS_KEY, modsExtraDirs());
    const installed = new Map<string, string>();
    for (const item of list) {
      if (item.manifest && item.broken === null) installed.set(item.id, item.manifest.version);
    }
    return inspectBundledPacks(fileBytes, installed, MODS_KEY);
  });
  ipcMain.handle(MODS_CHANNELS.installSohPacks, async (e, fileBytes: unknown, packIds: unknown) => {
    requireAppOrShell(e);
    if (!(fileBytes instanceof Uint8Array) || !Array.isArray(packIds) || !packIds.every((id) => typeof id === 'string')) {
      return { ok: false, installed: [], reason: 'Invalid bundled pack install request.' };
    }
    const wanted = new Set(packIds as string[]);
    const dir = managedModsDir();
    const list = await listManagedMods(dir, MODS_KEY, modsExtraDirs());
    const existing = new Map<string, string>();
    for (const item of list) {
      if (item.manifest && item.broken === null) existing.set(item.id, item.manifest.version);
    }
    const inspected = inspectBundledPacks(fileBytes, existing, MODS_KEY);
    let entries;
    try {
      entries = readModPackChunk(fileBytes);
    } catch (err) {
      return { ok: false, installed: [], reason: err instanceof Error ? err.message : String(err) };
    }
    if (!entries) return { ok: true, installed: [] };
    const installedIds: string[] = [];
    for (const entry of entries) {
      if (!wanted.has(entry.id)) continue;
      const check = inspected.find((r) => r.id === entry.id);
      if (!check || check.status === 'invalid') {
        return { ok: false, installed: installedIds, reason: check?.why ?? `Pack "${entry.id}" is invalid.` };
      }
      try {
        const id = await installArchive(entry.bytes, entry.sha256, { managedDir: dir, publicKey: MODS_KEY });
        installedIds.push(id);
      } catch (err) {
        return { ok: false, installed: installedIds, reason: err instanceof Error ? err.message : String(err) };
      }
    }
    return { ok: true, installed: installedIds };
  });
  ipcMain.handle(MODS_CHANNELS.installHook, async (e) => {
    requireAppOrShell(e);
    return downloadAndInstallHook(managedModsDir());
  });
  ipcMain.handle(MODS_CHANNELS.pickOptionFolder, async (e, modId: unknown, optionId: unknown) => {
    requireAppOrShell(e);
    if (typeof modId !== 'string' || !ID_RE.test(modId) || typeof optionId !== 'string' || !ID_RE.test(optionId)) {
      return { ok: false, reason: 'Invalid folder option request.' };
    }
    const dir = managedModsDir();
    const [listed, cur] = await Promise.all([
      listManagedMods(dir, TRUSTED_MOD_KEYS, modsExtraDirs()),
      readManagedSettings(dir),
    ]);
    const item = listed.find((m) => m.id === modId && m.manifest && m.broken === null);
    const opt = item?.manifest?.options.find((o) => o.id === optionId);
    if (!opt || opt.type !== 'folder') {
      return { ok: false, reason: 'Folder option not found on installed mod.' };
    }
    const id = idOf(e);
    const win = id !== null ? tabs.windowOf(id) : (tabWindows.winOfShell(e.sender) ?? menuWindow());
    const existing = cur.options[modId]?.[optionId];
    const r = await openDialog(win, {
      title: `Choose folder for ${opt.name}`,
      properties: ['openDirectory'],
      ...(existing && existsSync(existing) ? { defaultPath: existing } : {}),
    });
    if (r.canceled || !r.filePaths[0]) return { ok: false, cancelled: true };
    const chosen = r.filePaths[0];
    try {
      const modOpts = { ...(cur.options[modId] ?? {}), [optionId]: chosen };
      await writeManagedSettings({ ...cur, options: { ...cur.options, [modId]: modOpts } }, dir);
      return { ok: true, configured: true };
    } catch (err) {
      return { ok: false, reason: err instanceof Error ? err.message : String(err) };
    }
  });
  ipcMain.handle(MODS_CHANNELS.stageOptionFolder, async (e, modId: unknown, optionId: unknown) => {
    requireAppOrShell(e);
    if (typeof modId !== 'string' || !ID_RE.test(modId) || typeof optionId !== 'string' || !ID_RE.test(optionId)) {
      return null;
    }
    const dir = managedModsDir();
    const [listed, cur] = await Promise.all([
      listManagedMods(dir, TRUSTED_MOD_KEYS, modsExtraDirs()),
      readManagedSettings(dir),
    ]);
    const item = listed.find((m) => m.id === modId && m.manifest && m.broken === null);
    const opt = item?.manifest?.options.find((o) => o.id === optionId);
    const uses = item?.manifest?.uses ?? [];
    if (!opt || opt.type !== 'folder' || (!uses.includes('files') && !uses.includes('music'))) {
      return null;
    }
    const rootDir = cur.options[modId]?.[optionId];
    if (!rootDir || rootDir.trim() === '') return null;
    try {
      return await stageFolderForPreview(rootDir);
    } catch {
      return null;
    }
  });
  ipcMain.handle(MODS_CHANNELS.readStagedMusic, async (e, modId: unknown, optionId: unknown, relName: unknown) => {
    requireAppOrShell(e);
    if (
      typeof modId !== 'string' || !ID_RE.test(modId) ||
      typeof optionId !== 'string' || !ID_RE.test(optionId) ||
      typeof relName !== 'string'
    ) {
      return null;
    }
    const dir = managedModsDir();
    const [listed, cur] = await Promise.all([
      listManagedMods(dir, TRUSTED_MOD_KEYS, modsExtraDirs()),
      readManagedSettings(dir),
    ]);
    const item = listed.find((m) => m.id === modId && m.manifest && m.broken === null);
    const opt = item?.manifest?.options.find((o) => o.id === optionId);
    const uses = item?.manifest?.uses ?? [];
    if (!opt || opt.type !== 'folder' || !uses.includes('music')) {
      return null;
    }
    const rootDir = cur.options[modId]?.[optionId];
    if (!rootDir || rootDir.trim() === '') return null;
    return readSandboxedMediaFull(rootDir, relName, ALLOWED_MUSIC_EXTENSIONS);
  });
  ipcMain.handle(MODS_CHANNELS.setDisplayOwner, async (e, kind: unknown, modId: unknown) => {
    requireAppOrShell(e);
    if (typeof kind !== 'string' || !DISPLAY_KIND_RE.test(kind)) {
      return { ok: false, reason: 'Invalid display kind.' };
    }
    if (modId !== null && (typeof modId !== 'string' || (modId !== '' && !ID_RE.test(modId)))) {
      return { ok: false, reason: 'Invalid display owner mod ID.' };
    }
    try {
      const dir = managedModsDir();
      const cur = await readManagedSettings(dir);
      const nextOwners: Record<string, string> = { ...(cur.displayOwners ?? {}) };
      if (modId === null || modId === '') delete nextOwners[kind];
      else nextOwners[kind] = modId;
      const { displayOwners: _dropOwners, ...restCur } = cur;
      await writeManagedSettings(
        {
          ...restCur,
          ...(Object.keys(nextOwners).length > 0 ? { displayOwners: nextOwners } : {}),
        },
        dir,
      );
      return { ok: true };
    } catch (err) {
      return { ok: false, reason: err instanceof Error ? err.message : String(err) };
    }
  });
  ipcMain.handle(MODS_CHANNELS.setHideUnnamedSystems, async (e, hide: unknown) => {
    requireAppOrShell(e);
    if (typeof hide !== 'boolean') {
      return { ok: false, reason: 'Expected boolean.' };
    }
    try {
      const dir = managedModsDir();
      const cur = await readManagedSettings(dir);
      const { hideUnnamedSystems: _dropHide, ...restCur } = cur;
      await writeManagedSettings(
        {
          ...restCur,
          ...(hide ? { hideUnnamedSystems: true } : {}),
        },
        dir,
      );
      return { ok: true };
    } catch (err) {
      return { ok: false, reason: err instanceof Error ? err.message : String(err) };
    }
  });
  ipcMain.handle(MODS_CHANNELS.setUseXwayland, async (e, useXwayland: unknown) => {
    requireAppOrShell(e);
    if (typeof useXwayland !== 'boolean') {
      return { ok: false, reason: 'Expected boolean.' };
    }
    try {
      const dir = managedModsDir();
      const cur = await readManagedSettings(dir);
      const { useXwayland: _dropXwayland, ...restCur } = cur;
      await writeManagedSettings(
        {
          ...restCur,
          ...(useXwayland ? { useXwayland: true } : {}),
        },
        dir,
      );
      return { ok: true };
    } catch (err) {
      return { ok: false, reason: err instanceof Error ? err.message : String(err) };
    }
  });
  ipcMain.handle(MODS_CHANNELS.openLog, async (e) => {
    requireAppOrShell(e);
    const path = modsLogPath(managedModsDir());
    if (!existsSync(path)) return { ok: false, reason: 'No mod log file exists yet.' };
    const err = await shell.openPath(path);
    return err ? { ok: false, reason: err } : { ok: true };
  });
  ipcMain.on(MOD_OVERLAYS_CHANNEL, (e, on: unknown) => {
    if (e.senderFrame === null || e.senderFrame !== e.sender.mainFrame) return;
    const id = idOf(e);
    const allowed = (id !== null && h.hasTab(id)) || tabWindows.winOfShell(e.sender) !== null;
    if (!allowed || typeof on !== 'boolean') return;
    setModOverlays(on);
  });
  if (guide) registerGuideIpc<IpcMainEvent | IpcMainInvokeEvent>(ipcMain, idOf, guide.notes, guide.usage);
  // A design window asks for the Preferences window (Edit › Preferences…'s key, F3).
  ipcMain.on(CHANNELS.openPreferences, (e) => {
    const id = idOf(e);
    if (id !== null && h.hasTab(id)) prefs.openPreferences();
  });
  // The page asks for one of main's own actions by id (a key it took, F3, a rebinding).
  ipcMain.on(CHANNELS.mainAction, (e, a: unknown) => {
    const id = idOf(e);
    if (id !== null && h.hasTab(id) && isMainAction(a)) mainAction(id, a);
  });
  // A tab's page has started: what it opened, for whoever waits on the tab (TabWindows.ready).
  ipcMain.on(CHANNELS.pageReady, (e, r: unknown) => {
    const id = idOf(e);
    const ready = pageReadyOf(r);
    if (id !== null && h.hasTab(id) && ready !== null) tabWindows.pageReady(id, ready);
  });
  ipcMain.on(CHANNELS.previewHasKeys, (e, on: unknown) => {
    const id = idOf(e);
    if (id === null || !h.hasTab(id)) return;
    if (on === true) previewing.add(id);
    else previewing.delete(id);
    const win = tabs.windowOf(id);
    if (win !== null) playsNow(win);
  });
  ipcMain.on(CHANNELS.docPost, (e, m: unknown) => {
    const id = idOf(e);
    if (id === null || !h.hasTab(id)) return;
    guide?.usage.sent(id, m);
    docs.fromPage(id, m);
  });
  ipcMain.on(CHANNELS.claudeFileDone, (e, token: unknown, ok: unknown, text: unknown) => {
    const id = idOf(e);
    if (id !== null && h.hasTab(id)) pageCalls.done(id, token, ok, text);
  });
  ipcMain.on(CHANNELS.linksChosen, (e, token: unknown, ticks: unknown) => {
    const id = idOf(e);
    // Anything but a list of ticks counts as no.
    const chosen = Array.isArray(ticks) && ticks.every((t) => typeof t === 'boolean') ? (ticks as boolean[]) : null;
    if (id !== null && h.hasTab(id)) linkAsks.answer(id, token, chosen);
  });
  ipcMain.on(CHANNELS.claudePicturesDone, (e, token: unknown, lines: unknown) => {
    const id = idOf(e);
    const said = Array.isArray(lines) && lines.every((l) => typeof l === 'string') ? (lines as string[]).slice(0, 20).map((l) => l.slice(0, 2000)) : [TEXT.reference.badCall];
    if (id !== null && h.hasTab(id)) pictureCalls.answer(id, token, said);
  });

  // The tab strip's calls: only from a shell's main frame, only for tabs of that shell's window. After each the keys go
  // back to the shown tab (a dialog the call raised may have taken them); any other click on the strip gives them back
  // through the strip page's focus (keysBackFromStrip).
  const stripCall = (e: IpcMainEvent, raw: unknown, act: (win: WinId, tab: TabId | null) => unknown): void => {
    if (e.senderFrame === null || e.senderFrame !== e.sender.mainFrame) return;
    const win = tabWindows.winOfShell(e.sender);
    if (win === null) return;
    const tab = tabs.tabsOf(win).find((t) => t === raw) ?? null;
    void Promise.resolve(act(win, tab))
      .catch((err: unknown) => console.warn(`a tab strip call failed: ${String(err)}`))
      .finally(() => tabWindows.refocus(win));
  };
  ipcMain.on(SHELL_CHANNELS.activate, (e, raw: unknown) => stripCall(e, raw, (_w, tab) => tab !== null && tabWindows.activate(tab)));
  ipcMain.on(SHELL_CHANNELS.close, (e, raw: unknown) => stripCall(e, raw, (_w, tab) => tab !== null && tabWindows.closeTab(tab)));
  ipcMain.on(SHELL_CHANNELS.move, (e, raw: unknown, index: unknown) =>
    stripCall(e, raw, (_w, tab) => tab !== null && typeof index === 'number' && Number.isSafeInteger(index) && tabWindows.move(tab, index)),
  );
  // "+" runs File › New for the window: a new design in a new tab, as a browser's or an editor's + does.
  ipcMain.on(SHELL_CHANNELS.add, (e) =>
    stripCall(e, null, (win) => {
      const tab = tabs.activeOf(win);
      return tab === null ? windowAction(emptyDeps, win, 'file.new') : h.runAction(tab, 'file.new');
    }),
  );
  ipcMain.on(SHELL_CHANNELS.welcome, (e, raw: unknown) => {
    const call = welcomeCallOf(raw);
    if (call) stripCall(e, null, (win) => welcomeCall(win, call));
  });
  ipcMain.on(SHELL_CHANNELS.openKept, (e, file: unknown, place: unknown) => stripCall(e, null, (win) => h.openKept(win, file, place).finally(() => refreshKept(win))));
  ipcMain.on(SHELL_CHANNELS.discardKept, (e, file: unknown, place: unknown) => stripCall(e, null, (win) => h.discardKept(win, file, place).finally(() => refreshKept(win))));
  ipcMain.on(SHELL_CHANNELS.openSample, (e) => stripCall(e, null, (win) => h.openSample(win)));
  ipcMain.on(SHELL_CHANNELS.update, (e, c: unknown) => {
    if (isUpdateCall(c)) stripCall(e, null, () => updateCall(c));
  });
  // The empty pane's buttons, for the shell's own window.
  ipcMain.on(SHELL_CHANNELS.newDesign, (e) => stripCall(e, null, (win) => windowAction(emptyDeps, win, 'file.new')));
  ipcMain.on(SHELL_CHANNELS.open, (e) => stripCall(e, null, (win) => windowAction(emptyDeps, win, 'file.open')));
  // A recent file: main opens it only when its own recent files list holds that path (openRecent in the handlers).
  ipcMain.on(SHELL_CHANNELS.openRecent, (e, path: unknown) => stripCall(e, null, (win) => h.openRecent(win, path)));

  // A quit asks window by window, the window used last first (closeWindowAttempt each). A Cancel in any window stops
  // the quit, and the windows closed before it stay closed. Each window's own close then asks nothing again
  // (mayCloseWindowNow). The test launcher's app.exit(0) doesn't come here.
  /** How long the quit waits for the guide's notes. */
  const NOTES_WAIT_MS = 5000;
  app.on('before-quit', (e) => {
    if (quitAsked) return;
    e.preventDefault();
    // A second quit while the loop asks (window-all-closed's, once the loop closed the last window) waits for it.
    if (quitting) return;
    quitting = true;
    void (async (): Promise<boolean> => {
      for (const win of tabs.windowsByUse()) {
        const shell = tabWindows.shellOf(win);
        if (!shell || shell.isDestroyed()) continue;
        if (!h.mayCloseWindowNow(win)) {
          // The question shows over the window it is about.
          if (shell.isMinimized()) shell.restore();
          shell.focus();
        }
        if (!(await askToClose(win))) return false;
        closeByMain(win);
      }
      // The guide's notes are written after what they belong to: a disk that doesn't answer holds the quit a few seconds.
      let late: NodeJS.Timeout | undefined;
      await Promise.race([guide?.notes.settled(), new Promise<void>((r) => (late = setTimeout(r, NOTES_WAIT_MS)))]);
      clearTimeout(late);
      return true;
    })()
      .catch((err: unknown) => {
        console.warn(`the quit couldn't ask about unsaved tabs: ${String(err)}`);
        return false;
      })
      .then((all) => {
        quitting = false;
        if (!all) {
          updater?.quitStopped();
          return;
        }
        quitAsked = true;
        app.quit();
      });
  });

  // A second launch passes its command line here (the lock stays: two processes would share the Claude endpoint file,
  // the recovery copies and the settings file). A design in it opens in a new window, or its tab comes forward; without
  // one, a new empty window opens, as Chrome and VS Code do. Nothing here waits: a question up in another window doesn't
  // hold it. The new window shows maximized once ready and takes the focus then; Chromium lets the running app come
  // forward for a second launch (AllowSetForegroundWindow), and bringForward asks again once it shows.
  app.on('second-instance', (_e, argv, workingDirectory) =>
    onSecondLaunch(argv, workingDirectory, {
      exists: (p) => existsSync(p),
      openFile: (p) => h.openFromLaunch(p),
      openWindow: () => {
        const shell = tabWindows.shellOf(tabWindows.openWindow({ file: null, from: null }));
        shell?.once('show', () => !shell.isDestroyed() && bringForward(shell));
      },
    }),
  );

  menuReady = true;
  rebuildMenu();
  const first = fileFromArgv(process.argv);
  const firstWin = tabWindows.openWindow({ file: first === null ? null : resolve(first), from: null });
  const firstTab = tabs.activeOf(firstWin);
  // Copies of designs never saved, left in the settings folder when the whole app stopped: the first tab says so
  // once, and its project list offers them. A window started with no file lists them on its start page.
  if (firstTab !== null) void h
    .startNotice()
    .then((text) => {
      const page = tabWindows.contentsOf(firstTab);
      if (text === null || !page) return;
      const send = (): void => {
        if (!page.isDestroyed()) page.send(CHANNELS.notice, text);
      };
      if (page.isLoading()) page.once('did-finish-load', send);
      else send();
    })
    .catch((e: unknown) => console.warn(`the settings folder's recovery copies couldn't be listed: ${String(e)}`));
  // The last thing before the app is gone: an update the user asked for is put in.
  if (updater) {
    app.on('will-quit', () => updater.quitting());
    updater.start();
  }
  // After the first window: the endpoint comes up only if the user switched it on before.
  endpoint.init().catch((e: unknown) => console.warn(`the Claude Code endpoint couldn't start: ${e instanceof Error ? e.message : String(e)}`));
}

if (!app.requestSingleInstanceLock()) {
  app.quit();
} else {
  // No page may navigate away or open windows of its own; one that moves itself to about:blank is loaded again
  // (navigation-guard.ts).
  app.on('web-contents-created', (_e, contents) => guardNavigation(contents, (m) => console.warn(m)));
  app.on('window-all-closed', () => app.quit());
  void app.whenReady().then(start);
}
