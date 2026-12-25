// SPDX-License-Identifier: MIT
// The exchange with the library hook (Systems S1 Task 7, after the 12-07 library plan's Task 2), by files only: one
// request per user action, written as <hook-dir>/requests/<id>.json.tmp and renamed to <id>.json, and the answer read
// from <hook-dir>/results/<id>.json by a local stat on a timer passed in. The protocol is the hook's own
// (drydock-library-hook packages/library-hook/README.md, "Request and result files"; src/request.cpp, src/plugin.cpp).
// Nothing is ever sent again by this file.
//
// Prior art: spool folders, where a rename hands a job over (the hook claims a request by renaming it to <id>.taken).
// The pitfall is reading a result the other side is still writing; the hook writes its results through a rename too,
// but a result that doesn't parse is read again at the next tick, three times at most.
//
// The files are small and local, so they are read and written synchronously: a tick's work is done when the tick
// returns, and only the promises' callbacks come after.
//
// The folder is one other programs can write, so everything read there is treated as untrusted: only plain files are
// read (a link or a folder in a result's place is refused, never followed), by a bare name Drydock chose, within
// MAX_RESULT_BYTES (JSON) or MAX_PICTURE_BYTES (a PNG of at most LIBRARY_THUMBNAIL_PX a side). No path is ever taken
// from a result.
import { randomBytes } from 'node:crypto';
import { closeSync, fsyncSync, lstatSync, mkdirSync, openSync, readdirSync, readFileSync, renameSync, rmSync, writeSync } from 'node:fs';
import { join, win32 } from 'node:path';
import { LIBRARY_THUMBNAIL_PX, MAX_PICTURE_BYTES, MAX_RESULT_BYTES, type HookOp, type HookResult } from '../../shared/library';
import { TEXT } from '../../shared/text';

/** How often a wait looks for its result file: a local stat, nothing reaches the game. */
export const RESULT_TICK_MS = 250;

/** How long a withdrawn request the hook had taken is still watched, so its answer can be removed when it comes. */
export const LATE_WATCH_MS = 15 * 60_000;

/** Drydock's own results (dd-*) older than this are removed when a client is made: late answers of earlier sessions. */
export const STALE_RESULT_MS = 24 * 60 * 60_000;

/** How many times a result that doesn't parse is read before it counts as unreadable. */
export const RESULT_READS = 3;

/** The hook's request id rule: 1 to 64 letters, digits, - or _ (request.cpp isValidRequestId). */
const ID = /^[A-Za-z0-9_-]{1,64}$/;

/** A result file of Drydock's own making: dd-<time>-<6 hex>.json, or a picture named from that id. */
const OWN_RESULT = /^dd-[0-9a-z]+-[0-9a-f]{6}(-[A-Za-z0-9_-]{1,40})?\.(json|png)$/;

/** A picture name Drydock reads in the results folder: a bare file name the hook makes (<id>.png, <id>-<design id>.png). */
const PICTURE_NAME = /^[A-Za-z0-9_-]{1,80}\.png$/;

/** A path as the hook takes it: absolute with a drive letter, '/' separators. Throws Error(TEXT.library.notLocal) for any other (relative, UNC, \\?\, /x). */
export function hookPath(p: string): string {
  // eslint-disable-next-line no-control-regex
  if (typeof p !== 'string' || p.length > 4096 || /[\u0000-\u001f]/.test(p) || !/^[A-Za-z]:[\\/]/.test(p)) throw new Error(TEXT.library.notLocal(String(p)));
  return p.replace(/\\/g, '/');
}

/** Why a folder can't be the hook folder, or null: not Windows, not a drive-letter path, or not there. */
export function hookFolderProblem(dir: string, platform: NodeJS.Platform, exists: (p: string) => boolean): string | null {
  if (platform !== 'win32') return TEXT.library.linux;
  try {
    hookPath(dir);
  } catch (e) {
    return (e as Error).message;
  }
  return exists(dir) ? null : TEXT.library.folderMissing(dir);
}

/** The hook's own default folder, <LOCALAPPDATA>/Drydock/library-hook (request.cpp hookDirFrom), or null when LOCALAPPDATA isn't a full path. */
export function defaultHookFolder(env: NodeJS.ProcessEnv): string | null {
  const base = env.LOCALAPPDATA;
  if (!base || !/^[A-Za-z]:[\\/]/.test(base)) return null;
  return win32.join(base, 'Drydock', 'library-hook');
}

/** The wait ended because the request was withdrawn (Cancel, quit, or the poller's own timeout). */
export class Withdrawn extends Error {
  override name = 'Withdrawn';
  constructor() {
    super('withdrawn');
  }
}

/** One request written: its id, its answer, and how to take it back. */
export interface Pending {
  readonly id: string;
  /** The hook's answer; rejects with Withdrawn once the request is withdrawn. A result Drydock won't read comes as ok false with one sentence. */
  readonly result: Promise<HookResult>;
  /**
   * Takes the request back: removed from requests/ before the hook claimed it ('withdrawn': the hook never sees it), or
   * already claimed ('taken': it is the game's now, and its result is removed when it comes). The wait ends either way.
   */
  withdraw(): 'withdrawn' | 'taken';
}

const missing = (e: unknown): boolean => {
  const code = (e as NodeJS.ErrnoException | null)?.code;
  return code === 'ENOENT' || code === 'ENOTDIR';
};

/** A new request id as the hook takes it: dd-<time in base 36>-<6 hex>. */
export function newRequestId(): string {
  return `dd-${Date.now().toString(36)}-${randomBytes(3).toString('hex')}`;
}

/** Whether `b` is a PNG whose header says at most `max` px a side (IHDR read, nothing decoded). */
export function smallPng(b: Uint8Array, max = LIBRARY_THUMBNAIL_PX): boolean {
  const sig = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
  if (b.length < 33 || !sig.every((v, i) => b[i] === v)) return false;
  if (String.fromCharCode(b[12]!, b[13]!, b[14]!, b[15]!) !== 'IHDR') return false;
  const u32 = (at: number): number => ((b[at]! << 24) | (b[at + 1]! << 16) | (b[at + 2]! << 8) | b[at + 3]!) >>> 0;
  const w = u32(16), h = u32(20);
  return w >= 1 && h >= 1 && w <= max && h <= max;
}

export class HookClient {
  /** Every timer this client runs, so close() can stop them all. */
  private readonly stops = new Set<() => void>();
  private readonly maxResult: number;
  private readonly maxPicture: number;

  constructor(
    private readonly o: {
      /** The hook folder, a drive-letter path (hookFolderProblem passed). */
      dir: string;
      every(ms: number, fn: () => void): () => void;
      newId?(): string;
      /** The largest result read, in bytes; MAX_RESULT_BYTES unless a test makes it small. */
      maxResultBytes?: number;
      maxPictureBytes?: number;
    },
  ) {
    this.maxResult = o.maxResultBytes ?? MAX_RESULT_BYTES;
    this.maxPicture = o.maxPictureBytes ?? MAX_PICTURE_BYTES;
    this.sweep();
  }

  /**
   * Removes Drydock's own results (dd-<time>-<hex>.json, and the .png files named from that id) that are a day old or
   * more: a taken request answered after LATE_WATCH_MS, or after the app quit, was never cleaned. Plain files only, by
   * names of our own making; other programs' files and anything younger stay.
   */
  private sweep(): void {
    try {
      if (this.resultsFolder() !== 'folder') return;
      const old = Date.now() - STALE_RESULT_MS;
      for (const n of readdirSync(this.results)) {
        if (!OWN_RESULT.test(n)) continue;
        try {
          const path = join(this.results, n);
          const s = lstatSync(path);
          if (s.isFile() && !s.isSymbolicLink() && s.mtimeMs <= old) rmSync(path, { force: true });
        } catch {
          // Held this moment: left for the next session.
        }
      }
    } catch {
      // No readable results folder: nothing to sweep.
    }
  }

  get dir(): string {
    return this.o.dir;
  }

  private get requests(): string {
    return join(this.o.dir, 'requests');
  }

  private get results(): string {
    return join(this.o.dir, 'results');
  }

  /**
   * Writes one request: `{ op, ...fields }` to requests/<id>.json.tmp (a file that must not be there yet), then renamed
   * to <id>.json. Paths in `fields` must be hookPath'd already. `requests/` is made when missing; a link in its place is
   * refused. Rejects with one sentence when the request can't be written; nothing is left behind then.
   */
  send(op: HookOp, fields: Record<string, unknown> = {}): Pending {
    const id = (this.o.newId ?? newRequestId)();
    if (!ID.test(id)) throw new Error(`hook request id ${id} isn't one the hook takes`);
    const body = `${JSON.stringify({ ...fields, op })}\n`;
    const tmp = join(this.requests, `${id}.json.tmp`);
    const final = join(this.requests, `${id}.json`);
    try {
      this.plainFolder(this.requests, true);
      // 'wx': never written through a link or over a file that is there.
      const fd = openSync(tmp, 'wx');
      try {
        writeSync(fd, body);
        fsyncSync(fd);
      } finally {
        closeSync(fd);
      }
      renameSync(tmp, final);
    } catch (e) {
      try {
        rmSync(tmp, { force: true });
      } catch {
        // Nothing to remove.
      }
      const why = e instanceof LinkFolder ? e.message : (e as Error).message || String(e);
      throw new Error(TEXT.library.couldntSend(why));
    }
    return this.wait(id);
  }

  /** Throws when `dir` is a link or not a folder; makes it when missing and `make`. */
  private plainFolder(dir: string, make: boolean): void {
    let s;
    try {
      s = lstatSync(dir);
    } catch (e) {
      if (!missing(e) || !make) throw e;
      mkdirSync(dir, { recursive: true });
      return;
    }
    if (s.isSymbolicLink() || !s.isDirectory()) throw new LinkFolder(dir);
  }

  /** The wait for request `id`'s result. */
  private wait(id: string): Pending {
    let settle!: (r: HookResult) => void;
    let fail!: (e: Error) => void;
    const result = new Promise<HookResult>((res, rej) => {
      settle = res;
      fail = rej;
    });
    // A rejection nobody waits for (a withdrawn request whose caller moved on) is not an error of the app's.
    result.catch(() => undefined);
    let state: 'waiting' | 'withdrawn' | 'late' | 'done' = 'waiting';
    let reads = 0;
    let ticks = 0;
    let lateSince = 0;
    const stop = this.o.every(RESULT_TICK_MS, () => {
      ticks += 1;
      if (state === 'done' || state === 'withdrawn') return;
      // A taken request's late answer is watched for this long, then left to the next clean of the folder.
      if (state === 'late' && (ticks - lateSince) * RESULT_TICK_MS > LATE_WATCH_MS) return end();
      const r = this.readResult(id);
      if (r === 'none') return;
      if (state === 'late') {
        // A taken request's answer after the wait ended: the game's, removed and dropped.
        end();
        this.clean(id);
        return;
      }
      if (r === 'unparsed') {
        reads += 1;
        if (reads < RESULT_READS) return;
        end();
        settle({ id, ok: false, error: TEXT.library.resultUnreadable, unreadable: true });
        return;
      }
      end();
      settle(r);
    });
    this.stops.add(stop);
    const end = (): void => {
      if (state !== 'withdrawn') state = 'done';
      stop();
      this.stops.delete(stop);
    };
    return {
      id,
      result,
      withdraw: () => {
        if (state !== 'waiting') return state === 'withdrawn' ? 'withdrawn' : 'taken';
        let removed = false;
        try {
          // Not forced: a file that isn't there any more was claimed by the hook (renamed to <id>.taken).
          rmSync(join(this.requests, `${id}.json`));
          removed = true;
        } catch {
          // Claimed, or held this moment: either way the request is the game's now.
        }
        if (state !== 'waiting') return 'taken'; // its answer came meanwhile
        fail(new Withdrawn());
        if (removed) {
          state = 'withdrawn';
          end();
          // The hook may have read it a moment before (a status claims at once): an answer is removed if one comes.
          this.clean(id);
          return 'withdrawn';
        }
        state = 'late';
        lateSince = ticks;
        return 'taken';
      },
    };
  }

  /**
   * The result file of `id`: 'none' when it isn't there yet; 'unparsed' when it is a plain file that isn't JSON yet;
   * else the result, or one sentence (ok false) for a file Drydock won't read: a link, a folder, a file past the limit,
   * or JSON that isn't this request's result object.
   */
  private readResult(id: string): HookResult | 'none' | 'unparsed' {
    const folder = this.resultsFolder();
    if (folder === 'none') return 'none';
    if (folder === 'link') return { id, ok: false, error: TEXT.library.resultRefused, refused: true };
    const path = join(this.results, `${id}.json`);
    let size: number;
    try {
      const s = lstatSync(path);
      if (s.isSymbolicLink() || !s.isFile()) return { id, ok: false, error: TEXT.library.resultRefused, refused: true };
      size = s.size;
    } catch (e) {
      if (missing(e)) return 'none';
      return 'unparsed';
    }
    if (size > this.maxResult) return { id, ok: false, error: TEXT.library.resultRefused, refused: true };
    let text: string;
    try {
      const b = readFileSync(path);
      if (b.length > this.maxResult) return { id, ok: false, error: TEXT.library.resultRefused, refused: true };
      text = b.toString('utf8');
    } catch {
      return 'unparsed';
    }
    let raw: unknown;
    try {
      raw = JSON.parse(text);
    } catch {
      return 'unparsed';
    }
    if (raw === null || typeof raw !== 'object' || Array.isArray(raw)) return { id, ok: false, error: TEXT.library.resultRefused, refused: true };
    const o = raw as Record<string, unknown>;
    if (o.id !== id) return { id, ok: false, error: TEXT.library.resultRefused, refused: true };
    return { ...o, id, ok: o.ok === true } as HookResult;
  }

  /** What results/ is: a plain folder, not there yet, or a link (or anything else), which is never followed. */
  private resultsFolder(): 'folder' | 'none' | 'link' {
    try {
      const s = lstatSync(this.results);
      return s.isDirectory() && !s.isSymbolicLink() ? 'folder' : 'link';
    } catch (e) {
      return missing(e) ? 'none' : 'link';
    }
  }

  /**
   * Removes a result's files from results/: <id>.json, <id>.png and every <id>-<n>.png (a list's thumbnails). Only
   * names made from the id are touched, and rm removes a link itself, never what it points to.
   */
  clean(id: string): void {
    if (!ID.test(id) || this.resultsFolder() !== 'folder') return;
    const dir = this.results;
    const names = [`${id}.json`, `${id}.png`];
    try {
      for (const n of readdirSync(dir)) if (n.startsWith(`${id}-`) && PICTURE_NAME.test(n)) names.push(n);
    } catch {
      // No results folder: nothing to remove.
    }
    for (const n of names) {
      try {
        rmSync(join(dir, n), { force: true });
      } catch {
        // Held this moment: left for the next clean.
      }
    }
  }

  /**
   * A picture in results/, by a bare name only (letters, digits, - and _, then .png): a plain file of at most
   * MAX_PICTURE_BYTES holding a PNG of at most LIBRARY_THUMBNAIL_PX a side. Null for anything else, a name with a path
   * in it included.
   */
  readPicture(name: unknown): Uint8Array | null {
    if (typeof name !== 'string' || !PICTURE_NAME.test(name) || this.resultsFolder() !== 'folder') return null;
    const path = join(this.results, name);
    try {
      const s = lstatSync(path);
      if (s.isSymbolicLink() || !s.isFile() || s.size > this.maxPicture) return null;
      const b = new Uint8Array(readFileSync(path));
      if (b.length > this.maxPicture || !smallPng(b)) return null;
      return b;
    } catch {
      return null;
    }
  }

  /** Stops every wait's timer (the app quits); the requests stay where they are. */
  close(): void {
    for (const s of this.stops) s();
    this.stops.clear();
  }
}

/** A folder of the hook's is a link, or not a folder. */
class LinkFolder extends Error {
  constructor(path: string) {
    super(TEXT.library.folderLink(path));
  }
}
