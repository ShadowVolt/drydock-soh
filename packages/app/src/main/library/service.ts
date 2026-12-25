// SPDX-License-Identifier: MIT
// The library actions in main (Systems S1 Task 7, after the 12-07 library plan's Task 5, keyed by tab): save the final
// copy to the game library with a thumbnail of the tab's view, list the library, open a library design into a tab,
// and save a blueprint to storage media, each through the hook as one request. One action at a time across the app;
// each one is checked first and refused in one sentence, with nothing written, when it can't go. Nothing is ever sent
// again by Drydock: Cancel withdraws a request the hook hasn't taken, and a taken one is the game's.
//
// The working design is never touched here. The save sends Name.final.SoH (FinalCopies.current) and stamps the
// thumbnail with the hash of the copy's bytes read just before the request, so the hook can tell the picture belongs
// to the file it saves. An open from the library writes only a new file; a replacement arrives under a fresh name
// beside the target and is renamed over it only once the hook says it is written.
import { existsSync, lstatSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { randomBytes } from 'node:crypto';
import { basename, dirname, join } from 'node:path';
import { LIBRARY_HASH_KEY, withPngText } from '@drydock-soh/core/api';
import type { Settings } from '../../shared/ipc';
import type { HookResult, LibraryListView, LibraryOutcome, LibrarySaveOptions, LibraryStatus } from '../../shared/library';
import { TEXT } from '../../shared/text';
import type { LibraryThumbnail } from '../doc-workers';
import { hashBytes } from '../file-guard';
import type { TabId } from '../tabs';
import { HookClient, hookFolderProblem, hookPath, type Pending } from './hook-client';
import { listOf, outcomeOf } from './outcome';
import { StatusPoller } from './status';

/** The largest final copy read to stamp its hash: 64 MiB, past any design the game takes. */
const MAX_COPY_BYTES = 64 * 1024 * 1024;

/** How long designer mode lets the game take to show the design (the hook's timeoutMs, 1,000 to 600,000). */
const DESIGNER_TIMEOUT_MS = 120_000;

export interface LibraryServiceOptions {
  platform: NodeJS.Platform;
  settings: { read(): Settings };
  every(ms: number, fn: () => void): () => void;
  now(): number;
  /** <userData>/library: the stamped thumbnails, each removed once its answer is in. */
  thumbDir: string;
  /** The tab's design file, or null for one never saved. */
  pathOf(tab: TabId): string | null;
  /** Whether the tab's page has unsaved changes. */
  dirty(tab: TabId): boolean;
  /** The final copy on record for the design now on disk, with the SHA-256 Drydock wrote it with and of the design file it came from (FinalCopies.recorded), or null. */
  finalCopy(design: string): Promise<{ readonly path: string; readonly final: string; readonly source: string } | null>;
  /** The library thumbnail of the tab's design (DocWorkers.thumbnail). */
  thumbnail(tab: TabId, camera?: LibraryThumbnail['camera']): Promise<LibraryThumbnail>;
  /** The save dialog for the library design's new file; whether it replaces a file there; null when cancelled. */
  pickExport(tab: TabId): Promise<{ path: string; replace: boolean } | null>;
  /** Opens the file in a tab, through the same question flow as File › Open. */
  openTab(path: string, from: TabId): void;
  /** Told of every new status (the status bar of every window). */
  statusChanged(s: LibraryStatus): void;
  /** What the tab's waiting box says now (waiting for you, not answering, the old hook). */
  said(tab: TabId, text: string): void;
  /** Said once a session: the hook is older than Drydock expects. */
  note?(text: string): void;
  exists?(p: string): boolean;
  /** A path as the hook takes it (hookPath); the tests on a system without drive letters pass their own. */
  toPath?(p: string): string;
  /** Makes the client for a hook folder; tests pass theirs. */
  client?(dir: string): HookClient;
}

/** The action running, at most one in the app. */
interface Job {
  readonly tab: TabId;
  /** Set once its request is written: Cancel withdraws it. */
  cancel: (() => string) | null;
  /** Its tab closed, or the app quits: the slot is free already, and its request is never written. */
  dropped: boolean;
}

const refused = (text: string): LibraryOutcome => ({ kind: 'refused', text, lines: [] });
/** What a dropped action (its tab closed, or the app quitting) comes to before its request is written. Nobody sees it. */
const notSent = (): LibraryOutcome => ({ kind: 'stopped', text: TEXT.library.withdrawn, lines: [] });

export class LibraryService {
  readonly poller: StatusPoller;
  private clientFor: { dir: string; client: HookClient } | null = null;
  private job: Job | null = null;
  private previews = new Map<TabId, LibraryThumbnail>();
  private last: LibraryListView | null = null;
  private toldOld = false;
  /** The app quits: no action starts, and none writes its request. */
  private closed = false;

  constructor(private readonly o: LibraryServiceOptions) {
    this.poller = new StatusPoller({
      client: () => this.client(),
      why: () => this.problem() ?? TEXT.library.noFolder,
      every: o.every,
      now: o.now,
      changed: (s) => this.statusNow(s),
    });
  }

  /** Why no request can be written now (not Windows, no hook folder, a folder that won't do), or null. */
  private problem(): string | null {
    if (this.o.platform !== 'win32') return TEXT.library.linux;
    const dir = this.o.settings.read().libraryHookDir;
    if (!dir) return TEXT.library.noFolder;
    if (!this.o.toPath) return hookFolderProblem(dir, this.o.platform, this.o.exists ?? existsSync);
    return (this.o.exists ?? existsSync)(dir) ? null : TEXT.library.folderMissing(dir);
  }

  /** Why no library action can start now (not Windows, no hook folder, a folder that won't do), or null: what Claude's library tools check first. */
  unavailable(): string | null {
    return this.problem();
  }

  private toPath(p: string): string {
    return (this.o.toPath ?? hookPath)(p);
  }

  /** The client for the hook folder set now; null with a problem. Off Windows none is ever made. */
  private client(): HookClient | null {
    if (this.problem() !== null) return null;
    const dir = this.o.settings.read().libraryHookDir!;
    if (this.clientFor?.dir !== dir) {
      this.clientFor?.client.close();
      this.clientFor = { dir, client: this.o.client ? this.o.client(dir) : new HookClient({ dir, every: this.o.every }) };
    }
    return this.clientFor.client;
  }

  private statusNow(s: LibraryStatus): void {
    this.o.statusChanged(s);
    if (s.kind === 'ready' && s.oldHook && !this.toldOld) {
      this.toldOld = true;
      this.o.note?.(TEXT.library.oldHook);
    }
    const job = this.job;
    if (job?.cancel) this.sayFor(job.tab, s);
  }

  /**
   * What a waiting box says for the status: the old hook, the game not answering, busy, or the hook's reason it waits.
   * With an older hook (the last answer had no `busy`) the box says how the wait ends, Cancel or the game's answer,
   * whatever the status: such a hook answers no status during a job, and the wait never ends by itself.
   */
  private sayFor(tab: TabId, s: LibraryStatus): void {
    if (this.poller.oldHook) this.o.said(tab, TEXT.library.oldHookWait);
    else if (s.kind === 'notRunning') this.o.said(tab, TEXT.library.notAnswering);
    else if (s.kind === 'ready' && s.busy) this.o.said(tab, TEXT.library.waitingForYou);
    else if (s.kind === 'ready' && s.waiting) this.o.said(tab, TEXT.library.waitingFor(s.waiting));
  }

  /** The tab's Library panel or library box is open, or not: status is asked only while some tab wants it. */
  want(tab: TabId, what: 'panel' | 'box', on: boolean): void {
    if (this.closed && on) return;
    this.poller.want(`${tab}:${what}`, on);
  }

  /**
   * Takes the one action slot, then checks, in order: Windows; a hook folder that will do; the status ready (asked
   * again when older than STATUS_EVERY_MS); a studio when `studio`. A refusal frees the slot.
   */
  private async start(tab: TabId, studio: boolean): Promise<{ client: HookClient; job: Job } | LibraryOutcome> {
    const problem = this.problem();
    if (problem !== null) return refused(problem);
    if (this.closed) return notSent();
    if (this.job) return refused(TEXT.library.oneAtATime);
    const job: Job = { tab, cancel: null, dropped: false };
    this.job = job;
    const free = (o: LibraryOutcome): LibraryOutcome => {
      if (this.job === job) this.job = null;
      return o;
    };
    const s = await this.poller.fresh();
    if (job.dropped) return notSent();
    const client = this.client();
    if (!client) return free(refused(this.problem() ?? TEXT.library.noFolder));
    if (s.kind === 'unavailable') return free(refused(s.text));
    if (s.kind === 'notRunning' || s.kind === 'checking') return free(refused(TEXT.library.notRunning));
    if (s.kind === 'tooOld') return free(refused(TEXT.library.tooOld));
    if (s.kind === 'refused') return free(refused(s.text));
    if (studio && !s.inStudio) return free(refused(TEXT.library.needsStudio));
    return { client, job };
  }

  private end(job: Job): void {
    if (this.job === job) this.job = null;
  }

  /**
   * Waits for the request's answer. Cancel (cancel(tab)) withdraws it; QUIET_LIMIT_MS with no status answer at all
   * withdraws it too and says the game stopped answering (never with an older hook, which is silent during every job).
   */
  private wait(tab: TabId, job: Job, p: Pending): Promise<HookResult | LibraryOutcome> {
    const key = `${tab}:wait`;
    return new Promise((resolve) => {
      let done = false;
      const finish = (x: HookResult | LibraryOutcome): void => {
        if (done) return;
        done = true;
        stopQuiet();
        job.cancel = null;
        this.poller.want(key, false);
        resolve(x);
      };
      const stopQuiet = this.poller.onQuiet(key, () => {
        p.withdraw();
        finish({ kind: 'stopped', text: TEXT.library.gameStopped, lines: [] });
      });
      job.cancel = () => {
        const text = p.withdraw() === 'withdrawn' ? TEXT.library.withdrawn : TEXT.library.stillWithGame;
        finish({ kind: 'stopped', text, lines: [] });
        return text;
      };
      this.poller.want(key, true);
      this.sayFor(tab, this.poller.status);
      p.result.then(finish, () => undefined);
    });
  }

  /** The thumbnail of the tab's view, kept for the tab's save. */
  async preview(tab: TabId): Promise<{ png: Uint8Array } | { error: string }> {
    try {
      const t = await this.o.thumbnail(tab);
      this.previews.set(tab, t);
      return { png: t.png };
    } catch (e) {
      return { error: (e as Error).message };
    }
  }

  /**
   * The tab closed: its action is dropped, as Cancel does (a request the game hasn't taken is withdrawn; a taken one is
   * the game's, and its late result is removed when it comes; one not written yet never is), and the app's one action
   * slot is free at once. Its panel, box and wait no longer want status, and its preview goes.
   */
  dropTab(tab: TabId): void {
    this.previews.delete(tab);
    this.pageGone(tab);
  }

  /**
   * The tab's page stopped (crashed, or loaded again): its Library panel and box are gone with it, and the page that
   * comes back knows of no wait, so it could offer no Cancel. Its action is dropped as for a closed tab (dropTab), and
   * nothing of the tab's wants status.
   */
  pageGone(tab: TabId): void {
    const job = this.job;
    if (job?.tab === tab) this.drop(job);
    this.poller.want(`${tab}:panel`, false);
    this.poller.want(`${tab}:box`, false);
    this.poller.want(`${tab}:wait`, false);
  }

  /** Frees the slot and ends the action: withdrawn when written and untaken, never written when not yet. */
  private drop(job: Job): void {
    job.dropped = true;
    if (this.job === job) this.job = null;
    job.cancel?.();
  }

  /**
   * Saves the tab's final copy to the library: needsFinalize, with nothing sent, when the tab has no file, has unsaved
   * changes or has no final copy made from the design now on disk. The thumbnail (left out in designer mode with the
   * game's picture) is drawn again from the preview's camera, so it shows the design as it is, and stamped with the
   * hash of the final copy's bytes as read just before the request. A picture of any design but the saved one the copy
   * was made from (an edit made during the wait for the game, or a save since) is never sent.
   */
  async save(tab: TabId, opts: LibrarySaveOptions): Promise<LibraryOutcome> {
    const mode = opts.mode === 'designer' ? 'designer' : 'anywhere';
    const gamePicture = mode === 'designer' && opts.gamePicture === true;
    const problem = this.problem();
    if (problem !== null) return refused(problem);
    const design = this.o.pathOf(tab);
    if (design === null) return { kind: 'needsFinalize', text: TEXT.library.needsFinalize, lines: [] };
    if (this.o.dirty(tab)) return { kind: 'needsFinalize', text: TEXT.library.saveFirst, lines: [] };
    const started = await this.start(tab, false);
    if (!('job' in started)) return started;
    const { client, job } = started;
    let thumb: string | null = null;
    try {
      const rec = await this.o.finalCopy(design);
      if (rec === null || this.o.dirty(tab)) return { kind: 'needsFinalize', text: TEXT.library.needsFinalize, lines: [] };
      const final = rec.path;
      let file: string;
      try {
        file = this.toPath(final);
      } catch (e) {
        return refused((e as Error).message);
      }
      let png: Uint8Array | null = null;
      if (!gamePicture) {
        try {
          const kept = this.previews.get(tab);
          const t = await this.o.thumbnail(tab, kept?.camera);
          this.previews.set(tab, t);
          // The worker says which saved file the drawn design is: it must be the one this final copy was made from.
          if (t.source === null || t.source !== rec.source) return { kind: 'needsFinalize', text: TEXT.library.changedWhileDrawn, lines: [] };
          png = t.png;
        } catch (e) {
          return refused(TEXT.library.noPicture((e as Error).message));
        }
      }
      // The copy's bytes, read once as they are now: they must be the ones Finalize wrote (the record's hash), and the
      // stamp is of exactly them. A copy changed since, even during the render, is never stamped as checked.
      let stamp: string;
      try {
        const st = lstatSync(final);
        if (!st.isFile() || st.isSymbolicLink() || st.size > MAX_COPY_BYTES) return { kind: 'needsFinalize', text: TEXT.library.needsFinalize, lines: [] };
        stamp = hashBytes(new Uint8Array(readFileSync(final)));
      } catch {
        return { kind: 'needsFinalize', text: TEXT.library.needsFinalize, lines: [] };
      }
      if (stamp !== rec.final) return { kind: 'needsFinalize', text: TEXT.library.needsFinalize, lines: [] };
      if (job.dropped) return notSent();
      const fields: Record<string, unknown> = { mode, file };
      if (png) {
        try {
          mkdirSync(this.o.thumbDir, { recursive: true });
          thumb = join(this.o.thumbDir, `thumb-${Date.now().toString(36)}-${randomBytes(3).toString('hex')}.png`);
          writeFileSync(thumb, withPngText(png, LIBRARY_HASH_KEY, stamp), { flag: 'wx' });
          fields.thumbnail = this.toPath(thumb);
        } catch (e) {
          return refused(TEXT.library.noPicture((e as Error).message));
        }
      }
      if (mode === 'designer') fields.timeoutMs = DESIGNER_TIMEOUT_MS;
      if (job.dropped) return notSent();
      let p: Pending;
      try {
        p = client.send('finalize', fields);
      } catch (e) {
        return refused((e as Error).message);
      }
      const r = await this.wait(tab, job, p);
      if (!('id' in r)) return r;
      client.clean(p.id);
      return outcomeOf('finalize', r, basename(final));
    } finally {
      if (thumb) rmSync(thumb, { force: true });
      this.end(job);
    }
  }

  /** The library list: one `library` request, with refresh only when the caller passes it (the last view said so). */
  async list(tab: TabId, refresh: boolean): Promise<LibraryListView> {
    const started = await this.start(tab, false);
    if (!('job' in started)) return { designs: [], text: started.text, nextIsRefresh: false };
    const { client, job } = started;
    try {
      if (job.dropped) return { designs: [], text: TEXT.library.withdrawn, nextIsRefresh: false };
      let p: Pending;
      try {
        p = client.send('library', refresh === true ? { refresh: true } : {});
      } catch (e) {
        return { designs: [], text: (e as Error).message, nextIsRefresh: false };
      }
      const r = await this.wait(tab, job, p);
      if (!('id' in r)) return { designs: [], text: r.text, nextIsRefresh: false };
      // The pictures are read now, by the bare names the hook gave, and their files removed with the result.
      const view = listOf(r, (name) => client.readPicture(name));
      client.clean(p.id);
      this.last = view;
      return view;
    } finally {
      this.end(job);
    }
  }

  lastList(): LibraryListView | null {
    return this.last;
  }

  /**
   * Opens a library design: the user names the file; the game's Open from Library window picks the design; the hook
   * writes it. A file that is there already is never written by the hook: the design goes to a fresh name beside it,
   * renamed over the target only once the hook says it is written. Then the file named (never a path from the result)
   * opens in a tab.
   */
  async openFromLibrary(tab: TabId): Promise<LibraryOutcome> {
    const started = await this.start(tab, true);
    if (!('job' in started)) return started;
    const { client, job } = started;
    try {
      const pick = await this.o.pickExport(tab);
      if (job.dropped) return notSent();
      if (pick === null) return { kind: 'stopped', text: TEXT.library.notOpened(TEXT.library.pickCancelled), lines: [] };
      const target = pick.path;
      if (!/\.soh$/i.test(target)) return refused(TEXT.library.notOpened(TEXT.library.notSoh));
      const replace = pick.replace || existsSync(target);
      const write = replace ? join(dirname(target), `${basename(target).replace(/\.soh$/i, '')} (from library ${randomBytes(3).toString('hex')}).SoH`) : target;
      let file: string;
      try {
        file = this.toPath(write);
      } catch (e) {
        return refused((e as Error).message);
      }
      if (existsSync(write)) return refused(TEXT.library.notOpened(TEXT.library.nameTaken(basename(write))));
      if (job.dropped) return notSent();
      this.o.said(tab, TEXT.library.pickInGame);
      let p: Pending;
      try {
        p = client.send('library-export', { file });
      } catch (e) {
        return refused((e as Error).message);
      }
      const r = await this.wait(tab, job, p);
      if (!('id' in r)) return r;
      client.clean(p.id);
      const outcome = outcomeOf('library-export', r, basename(target));
      if (outcome.kind !== 'done') return outcome;
      // The file Drydock named must be a plain file now.
      try {
        const st = lstatSync(write);
        if (!st.isFile() || st.isSymbolicLink()) return { kind: 'notDone', text: TEXT.library.notWritten, lines: [] };
      } catch {
        return { kind: 'notDone', text: TEXT.library.notWritten, lines: [] };
      }
      if (replace) {
        try {
          renameSync(write, target);
        } catch (e) {
          return { kind: 'notDone', text: TEXT.library.freshName(basename(write), (e as Error).message), lines: [] };
        }
      }
      this.o.openTab(target, tab);
      return outcome;
    } finally {
      this.end(job);
    }
  }

  /** Saves a blueprint to storage media through the game's own window (in a studio). */
  async mediaSave(tab: TabId): Promise<LibraryOutcome> {
    const started = await this.start(tab, true);
    if (!('job' in started)) return started;
    const { client, job } = started;
    try {
      if (job.dropped) return notSent();
      this.o.said(tab, TEXT.library.mediaInGame);
      let p: Pending;
      try {
        p = client.send('media-save');
      } catch (e) {
        return refused((e as Error).message);
      }
      const r = await this.wait(tab, job, p);
      if (!('id' in r)) return r;
      client.clean(p.id);
      return outcomeOf('media-save', r);
    } finally {
      this.end(job);
    }
  }

  /** Cancel in the tab's box: withdraws its waiting request (TEXT.library.withdrawn), or leaves a taken one to the game (stillWithGame). Empty when the tab waits for nothing. */
  cancel(tab: TabId): string {
    const job = this.job;
    if (!job || job.tab !== tab || !job.cancel) return '';
    return job.cancel();
  }

  /** The app quits: an untaken request is withdrawn, one not written yet never is, no action starts after, and every timer stops. */
  quit(): void {
    this.closed = true;
    const job = this.job;
    if (job) this.drop(job);
    this.poller.stop();
    this.clientFor?.client.close();
  }
}
