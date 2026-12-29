// SPDX-License-Identifier: MIT
// Help with bug reports in Electron's terms: which faults go into the log, what Help › Copy Diagnostics collects, the
// reader windows (the guide's among them), and Help › Show the Log's Folder. Nothing here sends anything anywhere.
import { app, BrowserWindow, clipboard, ipcMain, shell, screen } from 'electron';
import { mkdirSync } from 'node:fs';
import { cpus, homedir, totalmem, type as osType, release, userInfo } from 'node:os';
import { basename, join } from 'node:path';
import type { Settings } from '../shared/ipc';
import { type DesignShape, GUIDE_FRONT } from '../shared/report';
import { TEXT } from '../shared/text';
import { diagnosticsText, FAULTS_SHOWN, graphicsLines } from './diagnostics';
import { ErrorLog } from './error-log';
import { ReaderWindows } from './reader-window';
import { guidePages, MOD_GUIDE_FRONT, modGuidePages } from './guide-pages';
import type { Person } from './redact';

/** How long a worker or the graphics process gets to answer before the diagnostics go without it. */
const ANSWER_MS = 5000;

const within = <T, E>(p: Promise<T>, otherwise: E): Promise<T | E> =>
  new Promise((resolve) => {
    const t = setTimeout(() => resolve(otherwise), ANSWER_MS);
    p.then(resolve, () => resolve(otherwise)).finally(() => clearTimeout(t));
  });

const said = (e: unknown): string => (e instanceof Error ? (e.stack ?? e.message) : String(e));

function person(): Person {
  let user = '';
  try {
    user = userInfo().username;
  } catch {
    // A system with no entry for the user.
  }
  return { home: homedir(), user };
}

/** Starts the log: every fault of main, of each page and of the graphics process from here on. */
export function startErrorLog(userData: string): ErrorLog {
  const log = new ErrorLog(join(userData, 'logs'), person());
  process.on('uncaughtExceptionMonitor', (e) => log.add('main', said(e)));
  process.on('unhandledRejection', (e) => log.add('main', `Unhandled Rejection: ${said(e)}`));
  // A page's uncaught errors, rejections and console.error calls all reach its console as errors, so no page has to send them.
  app.on('web-contents-created', (_e, wc) => {
    wc.on('console-message', (m) => {
      if (m.level === 'error') log.add('page', `${m.message}\n    at ${m.sourceId}:${m.lineNumber}`);
    });
  });
  app.on('render-process-gone', (_e, _wc, d) => {
    if (d.reason !== 'clean-exit') log.add('page', `a page's process is gone: ${d.reason}, exit code ${d.exitCode}`);
  });
  app.on('child-process-gone', (_e, d) => {
    if (d.reason !== 'clean-exit') log.add(d.type === 'GPU' ? 'graphics' : 'main', `the ${d.type} process is gone: ${d.reason}, exit code ${d.exitCode}`);
  });
  return log;
}

export interface BugReportDeps {
  log: ErrorLog;
  build: string;
  preload: string;
  page: string;
  /** dist/about, where the build puts the guide's pages. */
  aboutDir: string;
  icon: string;
  settings(): Settings;
  /** The reader windows' size of text, in percent. */
  zoom: { read(): number; save(percent: number): void };
  /** The numbers of the design the menu acts on; null when its window has none. */
  shape(): Promise<DesignShape | null>;
  /** The names Drydock knows outside that design: the open designs' and the recent files'. */
  names(): string[];
}

export class BugReport {
  private readonly readers: ReaderWindows;

  constructor(private readonly d: BugReportDeps) {
    this.readers = new ReaderWindows({
      create: (title, markdown) => {
        // A guide is read for a while: it gets a taller window, as far as the screen has room.
        const room = markdown ? screen.getPrimaryDisplay().workAreaSize : null;
        const win = new BrowserWindow({
          title,
          icon: d.icon,
          width: room ? Math.min(1060, room.width) : 720,
          height: room ? Math.min(900, room.height) : 640,
          minWidth: 420,
          minHeight: 320,
          webPreferences: { preload: d.preload, contextIsolation: true, sandbox: true, nodeIntegration: false },
        });
        win.removeMenu();
        win.on('page-title-updated', (e) => e.preventDefault());
        void win.loadFile(d.page);
        return win;
      },
      copy: (text) => clipboard.writeText(text),
      open: (url) => void shell.openExternal(url),
      zoom: d.zoom,
    });
    this.readers.register(ipcMain);
  }

  /** Help › Copy Diagnostics: the text in a window, to read before it is copied. */
  async diagnostics(): Promise<void> {
    const design = await within(this.d.shape(), 'no answer' as const);
    const gpu = await within(app.getGPUInfo('complete'), null);
    const names = this.d.names().flatMap((n) => [n, basename(n), basename(n).replace(/\.soh$/i, '')]);
    const text = diagnosticsText({
      version: app.getVersion(),
      build: this.d.build,
      electron: process.versions.electron ?? '',
      chrome: process.versions.chrome ?? '',
      system: `${osType()} ${release()}, ${process.arch}`,
      processor: `${cpus().length} x ${cpus()[0]?.model.trim() ?? 'unknown processor'}`,
      memoryGb: Math.round(totalmem() / 2 ** 30),
      graphics: graphicsLines(gpu),
      settings: this.d.settings(),
      faults: this.d.log.newest(FAULTS_SHOWN),
      design,
      names,
      who: person(),
    });
    this.readers.show({ title: TEXT.report.title, note: TEXT.report.note, text, markdown: false, copy: true });
  }

  /** The guide, open on the page at `at`: its front page, or getting-started. */
  guide(at: string = GUIDE_FRONT): void {
    const pages = guidePages(this.d.aboutDir);
    const there = pages.some((p) => p.path === at);
    this.readers.show({ title: TEXT.wiki.title, note: '', text: there ? '' : TEXT.about.missing(at), markdown: true, copy: false, ...(there ? { pages, at } : {}) });
  }

  /** Help › Mod Authoring Guide: offline handbook bundled from drydock-mods/docs/. */
  modGuide(): void {
    const pages = modGuidePages(join(this.d.aboutDir, 'mod-docs'));
    const there = pages.some((p) => p.path === MOD_GUIDE_FRONT);
    this.readers.show({
      title: 'Mod Authoring Guide',
      note: '',
      text: there ? '' : 'The offline Mod Authoring Guide was not bundled in this build.',
      markdown: true,
      copy: false,
      ...(there ? { pages, at: MOD_GUIDE_FRONT } : {}),
    });
  }

  async showLogFolder(): Promise<void> {
    mkdirSync(this.d.log.dir, { recursive: true });
    const why = await shell.openPath(this.d.log.dir);
    if (why) console.warn(`the log's folder couldn't be opened: ${why}`);
  }
}
