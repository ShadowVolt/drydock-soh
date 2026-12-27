// SPDX-License-Identifier: MIT
// Saving a design without ever leaving half a file, and noticing when something else changes the file while it is open.
// Saves go to a temporary file beside the target, are flushed to disk, then renamed over it, so a crash, a full disk or
// a lock leaves the old file whole. The FileGuard remembers the hash of what is on disk, so its own saves never look
// like an outside change, and a save over someone else's change has to be asked for.
import { createHash } from 'node:crypto';
import * as nodeFs from 'node:fs';
import { access, chmod, type FileHandle, lstat, open, readFile, realpath, rename, rm, stat } from 'node:fs/promises';
import { basename, dirname, join, resolve } from 'node:path';
import type { DiskEvent } from '../shared/ipc';

/** SHA-256 of the bytes, as lower-case hex. */
export function hashBytes(b: Uint8Array): string {
  return createHash('sha256').update(b).digest('hex');
}

/** The temporary file a save of `path` goes through: `.<name>.drydock-tmp` in the same folder. */
const tempFor = (path: string): string => join(dirname(path), `.${basename(path)}.drydock-tmp`);

/**
 * How long a save waits before each further try at the rename on Windows, in milliseconds: five more tries, 775 ms in
 * all. Windows refuses to rename over a file that another program has open, whatever that program allows, and virus
 * scanners, the search indexer and OneDrive open a design for a moment right after it is saved.
 */
export const RENAME_RETRY_DELAYS_MS: readonly number[] = [25, 50, 100, 200, 400];

/** The errors Windows gives for a rename over a file another program has open. */
const BUSY_CODES = new Set(['EPERM', 'EACCES', 'EBUSY']);

const worthRetrying = (platform: NodeJS.Platform, error: unknown): boolean =>
  platform === 'win32' && BUSY_CODES.has((error as NodeJS.ErrnoException | null)?.code ?? '');

/** The file-system lookups writeFileAtomic makes besides the write itself; tests pass their own. */
export interface AtomicFs {
  lstat(path: string): Promise<{ isSymbolicLink(): boolean }>;
  realpath(path: string): Promise<string>;
  stat(path: string): Promise<{ mode: number }>;
  /** Resolves when the path may be opened with `mode` (fs.constants.W_OK here), rejects when not. */
  access(path: string, mode: number): Promise<void>;
  chmod(path: string, mode: number): Promise<void>;
  /** Opens the temporary file for writing. */
  open(path: string, flags: 'w'): Promise<Pick<FileHandle, 'writeFile' | 'sync' | 'close'>>;
}

const nodeAtomicFs: AtomicFs = { lstat, realpath, stat, access, chmod, open };

/** What writeFileAtomic can be given in place of the real thing; the tests count rename attempts with these. */
export interface AtomicOptions {
  rename?: (from: string, to: string) => Promise<void>;
  platform?: NodeJS.Platform;
  wait?: (ms: number) => Promise<void>;
  fs?: Partial<AtomicFs>;
}

/** Why a save failed, where writeFileAtomic can tell; main words it (shared/text.ts). */
export type SaveFailure = 'read-only' | 'folder' | 'busy' | 'other';

/** The system error a failed save throws, with what writeFileAtomic found out about it. */
export interface SaveError extends NodeJS.ErrnoException {
  failure?: SaveFailure;
  /** The folder the save wrote in: the real file's, when the path was a link. */
  folder?: string;
}

/**
 * The description in a Node system error's message, without the code before it or the call and paths after it:
 * "EIO: i/o error, rename 'a' -> 'b'" gives "i/o error". Empty when the message isn't in that form.
 */
export function systemSaid(e: unknown): string {
  const m = (e as { message?: unknown } | null)?.message;
  if (typeof m !== 'string') return '';
  const found = /^[A-Z0-9_]+: (.+?), [a-z_]+(?: '.*)?$/s.exec(m);
  return found?.[1] ?? '';
}

const missingCode = (e: unknown): boolean => {
  const code = (e as NodeJS.ErrnoException | null)?.code;
  return code === 'ENOENT' || code === 'ENOTDIR';
};

/**
 * Where a save of `path` goes: the real file when the path itself is a symbolic link, else the path. A folder link on
 * the way needs nothing: the rename goes through it into the real folder. Only a link is resolved, so a plain file on
 * a mapped drive keeps its drive letter (Windows' real path for it is the network path).
 */
async function saveTarget(path: string, fs: AtomicFs): Promise<string> {
  try {
    if (!(await fs.lstat(path)).isSymbolicLink()) return path;
    return await fs.realpath(path);
  } catch (e) {
    // Not made yet (or a link to nothing): the save makes a file at the path, as before.
    if (missingCode(e)) return path;
    throw e;
  }
}

/**
 * Works out why a save failed and puts it on the error (`failure`, `folder`). `stage` is the step that failed: before
 * or while making the temporary file, or the rename over the file. A refusal while making the temporary file is the
 * folder's. A refused rename is the file's if it is read-only now, the folder's if the folder refuses writing, and
 * otherwise, on Windows, another program holding the file (Windows refuses to replace a file another program has
 * open); elsewhere it is the folder's (a rename needs only the folder's permission there).
 */
async function explain(error: unknown, stage: 'temp' | 'rename', target: string, platform: NodeJS.Platform, fs: AtomicFs): Promise<void> {
  if (error === null || typeof error !== 'object') return;
  const e = error as SaveError;
  if (e.failure !== undefined) return;
  const folder = dirname(target);
  e.folder = folder;
  const code = typeof e.code === 'string' ? e.code : '';
  let failure: SaveFailure = 'other';
  if (code === 'EBUSY') failure = 'busy';
  else if (code === 'EPERM' || code === 'EACCES') {
    if (stage === 'temp') failure = 'folder';
    else if (!(await fileWritable(target, fs))) failure = 'read-only';
    else if (!(await folderWritable(folder, fs))) failure = 'folder';
    else failure = platform === 'win32' ? 'busy' : 'folder';
  }
  e.failure = failure;
}

/** Whether the file may be written now; a file that isn't there (or can't be looked at) counts as yes. */
async function fileWritable(path: string, fs: AtomicFs): Promise<boolean> {
  try {
    return await writable(path, (await fs.stat(path)).mode, fs);
  } catch {
    return true;
  }
}

async function folderWritable(folder: string, fs: AtomicFs): Promise<boolean> {
  try {
    await fs.access(folder, nodeFs.constants.W_OK);
    return true;
  } catch {
    return false;
  }
}

/** Whether the file at `path` with `mode` may be written: a write bit is set and the system agrees. */
async function writable(path: string, mode: number, fs: AtomicFs): Promise<boolean> {
  if ((mode & 0o222) === 0) return false;
  try {
    await fs.access(path, nodeFs.constants.W_OK);
    return true;
  } catch (e) {
    return missingCode(e);
  }
}

const sleep = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));

/**
 * Writes `bytes` to `path` so the file is either the old one or the new one, never part of either: the bytes go to
 * `.<name>.drydock-tmp` in the same folder, are flushed to disk, and the temporary file is renamed over the file. On
 * Windows a rename refused with EPERM, EACCES or EBUSY is tried again after each of RENAME_RETRY_DELAYS_MS. If any step
 * fails for good, the temporary file is removed and the system error (with its `code`) is thrown.
 *
 * The save is of the user's file as it is set up: a path that is a symbolic link is followed and the real file is
 * replaced, so the link stays; a file that exists and is read-only is refused before anything is written, the
 * same on every system (Linux would let the rename replace it); the new file gets the old one's mode. A hard link is
 * not kept: the path gets a new file and the other names keep the old content.
 */
export async function writeFileAtomic(path: string, bytes: Uint8Array, o: AtomicOptions = {}): Promise<void> {
  const doRename = o.rename ?? rename;
  const platform = o.platform ?? process.platform;
  const wait = o.wait ?? sleep;
  const fs: AtomicFs = { ...nodeAtomicFs, ...o.fs };
  let target = path;
  let stage: 'temp' | 'rename' = 'temp';
  try {
    target = await saveTarget(path, fs);
    let mode: number | null = null;
    try {
      mode = (await fs.stat(target)).mode & 0o7777;
    } catch (e) {
      if (!missingCode(e)) throw e;
    }
    if (mode !== null && !(await writable(target, mode, fs))) {
      const e: SaveError = Object.assign(new Error(`${target} is read-only`), {
        code: 'EACCES',
        failure: 'read-only' as const,
        folder: dirname(target),
      });
      throw e;
    }
    await writeThenRename(target, bytes, mode, platform, fs, doRename, wait, () => (stage = 'rename'));
  } catch (error) {
    await explain(error, stage, target, platform, fs);
    throw error;
  }
}

/** writeFileAtomic's write and rename, once the target and its mode are known. */
async function writeThenRename(
  target: string,
  bytes: Uint8Array,
  mode: number | null,
  platform: NodeJS.Platform,
  fs: AtomicFs,
  doRename: (from: string, to: string) => Promise<void>,
  wait: (ms: number) => Promise<void>,
  renaming: () => void,
): Promise<void> {
  const tmp = tempFor(target);
  try {
    const fh = await fs.open(tmp, 'w');
    try {
      await fh.writeFile(bytes);
      await fh.sync();
    } finally {
      await fh.close();
    }
    // Set after the write, so the process's umask can't take bits off. Windows keeps only the read-only flag, and a
    // read-only file never gets here.
    if (mode !== null && platform !== 'win32') await fs.chmod(tmp, mode);
    renaming();
    let renamed = false;
    for (const delay of RENAME_RETRY_DELAYS_MS) {
      try {
        await doRename(tmp, target);
        renamed = true;
        break;
      } catch (error) {
        if (!worthRetrying(platform, error)) throw error;
        await wait(delay);
      }
    }
    if (!renamed) await doRename(tmp, target);
  } catch (error) {
    await rm(tmp, { force: true }).catch(() => undefined);
    throw error;
  }
}

/** The parts of node:fs that writeFileAtomicSync uses; the settings store passes its own. */
export type AtomicSyncFs = Pick<
  typeof nodeFs,
  'openSync' | 'writeSync' | 'fsyncSync' | 'closeSync' | 'renameSync' | 'rmSync'
>;

/** Blocks the thread for `ms`; only the settings save uses it, and only while Windows refuses its rename. */
const sleepSync = (ms: number): void => {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
};

/**
 * writeFileAtomic for the settings store, whose reads and writes are synchronous: the same steps, the same retries on
 * Windows and the same clean-up.
 */
export function writeFileAtomicSync(
  path: string,
  bytes: Uint8Array,
  fs: AtomicSyncFs = nodeFs,
  o: { platform?: NodeJS.Platform; wait?: (ms: number) => void } = {},
): void {
  const platform = o.platform ?? process.platform;
  const wait = o.wait ?? sleepSync;
  const tmp = tempFor(path);
  try {
    const fd = fs.openSync(tmp, 'w');
    try {
      let done = 0;
      while (done < bytes.length) done += fs.writeSync(fd, bytes, done, bytes.length - done);
      fs.fsyncSync(fd);
    } finally {
      fs.closeSync(fd);
    }
    let renamed = false;
    for (const delay of RENAME_RETRY_DELAYS_MS) {
      try {
        fs.renameSync(tmp, path);
        renamed = true;
        break;
      } catch (error) {
        if (!worthRetrying(platform, error)) throw error;
        wait(delay);
      }
    }
    if (!renamed) fs.renameSync(tmp, path);
  } catch (error) {
    try {
      fs.rmSync(tmp, { force: true });
    } catch {
      // The save's own error is the one to report.
    }
    throw error;
  }
}

/** Watches one file: calls `onEvent` when it may have changed, and returns a function that stops watching. */
export interface Watcher {
  (path: string, onEvent: () => void): () => void;
}

/** How long a burst of file system events is gathered into one call. */
const COALESCE_MS = 150;

/** What makeWatcher needs of fs.watch; tests pass one that fails on demand. */
export type FsWatch = (
  dir: string,
  listener: (event: string, filename: string | Buffer | null) => void,
  /** Its subfolders too. */
  recursive?: boolean,
) => { on(event: 'error', fn: (e: Error) => void): unknown; close(): void };

/**
 * How long a watch that failed waits before each try at setting it up again, in milliseconds; after the last it keeps
 * trying at the last delay until it is stopped.
 */
export const WATCH_REARM_DELAYS_MS: readonly number[] = [250, 1000, 5000];

/**
 * A Watcher over fs.watch on the file's folder, filtered to the file's name, so a save that renames a new file over the
 * old one is seen (a watch on the file itself would follow the old, replaced file). The events of one save come in a
 * burst; they are gathered for 150 ms into one call. When the system can't name the file in an event, the event counts.
 *
 * If the watch fails (the folder was removed or renamed, a network drive went away) or can't be set up, that counts as
 * an event, and the watch is set up again after each of WATCH_REARM_DELAYS_MS, then every 5 s, until it works or is
 * stopped. Setting it up again counts as an event too, since the file may have changed while nothing watched it.
 */
export function makeWatcher(o: { fsWatch?: FsWatch; platform?: NodeJS.Platform } = {}): Watcher {
  const watch = makeFolderWatcher(o);
  return (path, onEvent) => {
    const name = basename(path);
    const ignoreCase = process.platform === 'win32' || process.platform === 'darwin';
    const same = (n: string): boolean => (ignoreCase ? n.toLowerCase() === name.toLowerCase() : n === name);
    return watch(dirname(path), same, () => onEvent());
  };
}

/**
 * Watches several files of one folder with one watch: calls `onEvent` with the names (in lower case) of those `wanted`
 * takes that may have changed, or null when any may have, and returns a function that stops watching.
 */
export interface FolderWatcher {
  (folder: string, wanted: (name: string) => boolean, onEvent: (names: ReadonlySet<string> | null) => void): () => void;
}

/** What becomes of one event of a KeptWatch: nothing, the name of a file that may have changed, null when any may have, or the watch let go and set up again after `ms`. */
type Heard = { name: string | null } | { again: number } | undefined;

const realWatch: FsWatch = (dir, listener, recursive) => nodeFs.watch(dir, { recursive: recursive === true }, listener);

/**
 * A FolderWatcher over fs.watch, gathering events and setting a failed watch up again as makeWatcher says, which is one for
 * a single file. A folder that is deleted counts as a failed watch, though fs.watch gives no error for it: Windows repeats
 * an event with the folder's full path without end, which keeps a core at work, and Linux gives one with its own name.
 */
export function makeFolderWatcher(o: { fsWatch?: FsWatch; platform?: NodeJS.Platform } = {}): FolderWatcher {
  const windows = (o.platform ?? process.platform) === 'win32';
  return (folder, wanted, onEvent) => {
    const own = basename(folder).toLowerCase();
    const itself = (event: string, name: string): boolean => (windows ? name.includes('\\') : event === 'rename' && name.toLowerCase() === own);
    return keptWatch((hear) => (o.fsWatch ?? realWatch)(folder, hear), (event, name) =>
      name === null || wanted(name) ? { name } : itself(event, name) ? { again: WATCH_REARM_DELAYS_MS[0]! } : undefined, onEvent);
  };
}

/** How many events that are none of its files' a textures watch on Windows takes within a second, and how long it then lets go. */
const STRAYS = 64;
const STRAYS_REST_MS = 3000;
/** How often a textures watch asks whether the folder at its path is still the one it watches. */
const SAME_FOLDER_MS = 2000;

/** What tells the folder at `path` from another put in its place; null when there is none, or the drive can't say. */
async function folderIdOf(path: string): Promise<string | null> {
  try {
    const s = await stat(path, { bigint: true });
    return s.ino === 0n ? null : `${s.dev}:${s.ino}`;
  } catch {
    return null;
  }
}

/**
 * A FolderWatcher for the textures folder beside a design, by that folder's path. An event of the folder itself says that
 * any file in it may be another, as a folder that was replaced is heard of by its own name alone.
 *
 * On Windows the watch is on the design's folder with its subfolders. One on the textures folder itself would keep
 * Explorer from renaming or moving the design's folder (Windows refuses that for any folder with a watched one in it), and
 * would hear nothing more once that folder was deleted. Each event of a subfolder costs the system's watch about a
 * millisecond, whoever it is for, so a busy one (a build, a sync) would keep a core at work: past STRAYS in a second the
 * watch is let go for STRAYS_REST_MS, and what happened meanwhile counts as an event of any file.
 *
 * Elsewhere it is on the textures folder, and is set up again when that folder is deleted or moved away, which the system
 * says by the folder's own name and after which the old watch hears nothing.
 *
 * A watch follows its folder when that is renamed, and hears nothing of another folder put in its place (a backup restored
 * over it), so the folder at the path is asked for its identity every SAME_FOLDER_MS, and another one is watched instead.
 */
export function makeTexturesWatcher(o: { fsWatch?: FsWatch; platform?: NodeJS.Platform; folderId?: (path: string) => Promise<string | null> } = {}): FolderWatcher {
  const fsWatch = o.fsWatch ?? realWatch;
  const id = o.folderId ?? folderIdOf;
  return (folder, wanted, onEvent) => {
    const own = basename(folder).toLowerCase(), inside = `${own}\\`;
    if ((o.platform ?? process.platform) !== 'win32') {
      return keptWatch((hear) => fsWatch(folder, hear), (event, name) => (event === 'rename' && name?.toLowerCase() === own ? { again: 0 } : name === null || wanted(name) ? { name } : undefined), onEvent, () => id(folder));
    }
    let strays = 0, since = 0;
    return keptWatch((hear) => fsWatch(dirname(folder), hear, true), (_event, name) => {
      const n = name?.toLowerCase();
      const file = n?.startsWith(inside) ? name!.slice(inside.length) : null;
      if (file !== null && !file.includes('\\') && wanted(file)) return { name: file };
      // With no name the system lost count, which is what a busy folder does to it.
      const now = Date.now();
      if (now - since >= 1000) [since, strays] = [now, 0];
      if (n !== own && ++strays > STRAYS) {
        strays = 0;
        return { again: STRAYS_REST_MS };
      }
      return n === undefined || n === own ? { name: null } : undefined;
    }, onEvent, () => id(dirname(folder)));
  };
}

/** A watch made by `open` and kept up: what `judge` takes of its events is gathered into calls of `onEvent`, and a watch that fails is set up again (makeWatcher), as is one whose folder is another by `folderId`. Returns the function that stops it. */
function keptWatch(open: (hear: Parameters<FsWatch>[1]) => ReturnType<FsWatch>, judge: (event: string, name: string | null) => Heard, onEvent: Parameters<FolderWatcher>[2], folderId?: () => Promise<string | null>): () => void {
  /** The names heard since the last call; null once any file may be meant. */
  let names: Set<string> | null = new Set();
  let timer: ReturnType<typeof setTimeout> | null = null;
  let rearm: ReturnType<typeof setTimeout> | null = null;
  let tries = 0;
  let stopped = false;
  let w: ReturnType<FsWatch> | null = null;
  let asking: ReturnType<typeof setTimeout> | null = null;
  const soon = (name: string | null = null): void => {
    if (stopped) return;
    if (name === null) names = null;
    else names?.add(name.toLowerCase());
    if (timer) return;
    timer = setTimeout(() => {
      timer = null;
      const heard = names;
      names = new Set();
      if (!stopped) onEvent(heard);
    }, COALESCE_MS);
  };
  const later = (after?: number): void => {
    if (stopped || rearm) return;
    const delay = after ?? WATCH_REARM_DELAYS_MS[Math.min(tries, WATCH_REARM_DELAYS_MS.length - 1)]!;
    if (after === undefined) tries += 1;
    rearm = setTimeout(() => {
      rearm = null;
      if (start()) soon();
    }, delay);
  };
  /** Asks for the folder's identity while `of` is the watch, and lets go of it once the folder is another than `was`. One that is gone may come back. */
  const same = async (of: ReturnType<FsWatch>, was: string | null): Promise<void> => {
    const id = await folderId!();
    if (stopped || w !== of) return;
    if (id !== null && was !== null && id !== was) {
      of.close();
      w = null;
      return later(0);
    }
    asking = setTimeout(() => void same(of, was ?? id), SAME_FOLDER_MS);
  };
  const start = (): boolean => {
    if (stopped) return false;
    let made: ReturnType<FsWatch>;
    try {
      made = open((event, filename) => {
        // What a watch let go of still had to say.
        if (stopped || w !== made) return;
        const heard = judge(event, filename === null || filename === undefined ? null : filename.toString());
        if (heard === undefined) return;
        if ('name' in heard) return soon(heard.name);
        made.close();
        w = null;
        later(heard.again);
      });
    } catch {
      later();
      return false;
    }
    w = made;
    tries = 0;
    made.on('error', () => {
      made.close();
      if (w === made) w = null;
      soon();
      later();
    });
    if (asking) clearTimeout(asking);
    asking = null;
    if (folderId) void same(made, null);
    return true;
  };
  if (!start()) soon();
  return () => {
    stopped = true;
    if (timer) clearTimeout(timer);
    if (rearm) clearTimeout(rearm);
    if (asking) clearTimeout(asking);
    asking = null;
    timer = null;
    rearm = null;
    w?.close();
    w = null;
  };
}

/** The app's Watcher: makeWatcher over the real fs.watch. */
export const watchFile: Watcher = makeWatcher();
/** The app's FolderWatcher for a design's textures folder, over the real fs.watch. */
export const watchTextures: FolderWatcher = makeTexturesWatcher();

const isMissing = (e: unknown): boolean => (e as NodeJS.ErrnoException | null)?.code === 'ENOENT';

/** The file's bytes, or null if it doesn't exist. Any other read error is thrown. */
async function readIfThere(path: string, read: (path: string) => Promise<Uint8Array>): Promise<Uint8Array | null> {
  try {
    return await read(path);
  } catch (error) {
    if (isMissing(error)) return null;
    throw error;
  }
}

/** A path as the guard tells files apart: ignoring case on Windows. */
const keyOf = (path: string): string => (process.platform === 'win32' ? resolve(path).toLowerCase() : resolve(path));

/** What the guard last told its listeners about the file, so the same news isn't sent twice. */
type Reported = { kind: 'deleted' } | { kind: 'changed'; hash: string } | null;

/**
 * One window's open file. `open` and `write` remember the hash of what is then on disk and watch that path. When the
 * watch fires, `recheck` reads the file: gone is reported as `deleted` once; content other than the remembered and
 * other than the last reported is reported as `changed` once. `write` without `overwriteChanged` refuses to write over
 * content that changed on disk (it answers 'changed-on-disk' and writes nothing); a missing file is written. Each file the
 * design was opened from or saved to is remembered with its content, so a save back to an earlier one goes ahead while
 * nobody else changed it; any other file that is there counts as changed. The guard's
 * own save remembers the new hash before the rename, so a check that lands mid-save finds it, and a failed save puts
 * back the old hash, path and watch. A check that was still reading when a save began reads again once the save is done.
 */
export class FileGuard {
  private readonly watch: Watcher;
  private current: string | null = null;
  private hash: string | null = null;
  /** The files this design was opened from or saved to, copies too, each with the hash of what was then in it. */
  private readonly own = new Map<string, string>();
  private reported: Reported = null;
  private unwatch: (() => void) | null = null;
  private readonly listeners = new Set<(e: DiskEvent) => void>();
  /** Checks run one at a time, so two watch events can't both report the same change. */
  private checks: Promise<void> = Promise.resolve();
  /** The save in progress, if any; a check waits for it. */
  private saving: Promise<unknown> = Promise.resolve();
  /** Counts the saves that changed the remembered hash, so a check can tell that one began while it was reading. */
  private saves = 0;
  private readonly read: (path: string) => Promise<Uint8Array>;
  private readonly atomic: AtomicOptions;

  /** `read` and `atomic` stand in for the file system in tests; the app passes neither. */
  constructor(o?: { watch?: Watcher; read?: (path: string) => Promise<Uint8Array>; atomic?: AtomicOptions }) {
    this.watch = o?.watch ?? watchFile;
    this.read = o?.read ?? readFile;
    this.atomic = o?.atomic ?? {};
  }

  /** The file the window's design is in, or null before the first open or save. */
  get path(): string | null {
    return this.current;
  }

  private watchPath(path: string | null): void {
    this.unwatch?.();
    this.unwatch = null;
    if (path === null) return;
    this.unwatch = this.watch(path, () => {
      // A check that fails to read (a lock held for a moment) reports nothing; the next event checks again.
      this.recheck().catch(() => undefined);
    });
  }

  /** Reads the file, remembers its hash and watches it (load, then adopt). */
  async open(path: string): Promise<Uint8Array> {
    const bytes = await this.load(path);
    this.adopt(path, bytes);
    return bytes;
  }

  /** Reads a file and changes nothing: the window decides whether to adopt what was read. */
  load(path: string): Promise<Uint8Array> {
    return this.read(path);
  }

  /**
   * Takes `bytes`, read from `path` by load or reread, as the window's file: remembers their hash and watches the path.
   * A check still reading reads again.
   */
  adopt(path: string, bytes: Uint8Array): void {
    this.saves += 1;
    const moving = this.current !== path;
    // Another file is another design: what the one before was saved to isn't its own.
    if (moving) this.own.clear();
    this.current = path;
    this.hash = hashBytes(bytes);
    this.own.set(keyOf(path), this.hash);
    this.reported = null;
    if (moving) this.watchPath(path);
  }

  /** Whether the file at `path` is there with content this design didn't leave in it: what `write` would refuse as changed on disk. */
  async changedOnDisk(path: string): Promise<boolean> {
    const there = await readIfThere(path, this.read);
    if (there === null) return false;
    const h = hashBytes(there);
    return h !== this.hash && h !== this.own.get(keyOf(path));
  }

  /** Whether this design was opened from the file at `path`, or saved to it. */
  wasOwn(path: string): boolean {
    return this.own.has(keyOf(path));
  }

  /** `write` for a copy: the same rule and the same whole write, but the window's file stays the one it is. */
  async writeCopy(path: string, bytes: Uint8Array, overwriteChanged: boolean): Promise<'written' | 'changed-on-disk'> {
    const run = this.saving.catch(() => undefined).then(async () => {
      if (!overwriteChanged && (await this.changedOnDisk(path))) return 'changed-on-disk' as const;
      await writeFileAtomic(path, bytes, this.atomic);
      this.own.set(keyOf(path), hashBytes(bytes));
      return 'written' as const;
    });
    this.saving = run;
    return run;
  }

  /**
   * Saves `bytes` to `path`. Unless `overwriteChanged`, it first reads the file, and if it is there with content other
   * than the remembered, answers 'changed-on-disk' and writes nothing. A failed save throws the system error and leaves
   * the guard as it was.
   */
  async write(path: string, bytes: Uint8Array, overwriteChanged: boolean): Promise<'written' | 'changed-on-disk'> {
    const run = this.saving.catch(() => undefined).then(() => this.doWrite(path, bytes, overwriteChanged));
    this.saving = run;
    return run;
  }

  private async doWrite(
    path: string,
    bytes: Uint8Array,
    overwriteChanged: boolean,
  ): Promise<'written' | 'changed-on-disk'> {
    if (!overwriteChanged && (await this.changedOnDisk(path))) return 'changed-on-disk';
    const before = {
      path: this.current,
      hash: this.hash,
      reported: this.reported,
    };
    const moving = this.current === null || this.current !== path;
    // Counted first, so a check reading now knows its answer may be about the old file.
    this.saves += 1;
    // Remembered before the rename, so a check that reads the new file mid-save sees our own content.
    this.hash = hashBytes(bytes);
    this.current = path;
    if (moving) this.watchPath(path);
    try {
      await writeFileAtomic(path, bytes, this.atomic);
    } catch (error) {
      this.hash = before.hash;
      this.current = before.path;
      this.reported = before.reported;
      if (moving) this.watchPath(before.path);
      throw error;
    }
    this.own.set(keyOf(path), hashBytes(bytes));
    this.reported = null;
    return 'written';
  }

  /** Reads the open file again and changes nothing; adopt takes it as the remembered content once the page loads it. */
  async reread(): Promise<Uint8Array> {
    if (this.current === null) throw new Error('No file is open.');
    return this.read(this.current);
  }

  /** Reads the open file and reports a deletion or an outside change, each once. */
  recheck(): Promise<void> {
    const run = this.checks.catch(() => undefined).then(() => this.doRecheck());
    this.checks = run;
    return run;
  }

  private async doRecheck(): Promise<void> {
    let path: string | null;
    let there: Uint8Array | null;
    for (;;) {
      await this.saving.catch(() => undefined);
      path = this.current;
      if (path === null) return;
      const saves = this.saves;
      there = await readIfThere(path, this.read);
      // A save began while the file was read: what was read may be the old file, compared here with the new hash.
      // Wait for that save and read again.
      if (saves === this.saves) break;
    }
    // The file moved on (Save As, close) while it was read: this answer is about a file no longer watched.
    if (path !== this.current) return;
    if (there === null) {
      if (this.reported?.kind !== 'deleted') this.tell({ kind: 'deleted' }, { kind: 'deleted' });
      return;
    }
    const h = hashBytes(there);
    if (h === this.hash) {
      // Back to our content: a later change, even to content reported before, is news again.
      this.reported = null;
      return;
    }
    if (this.reported?.kind === 'changed' && this.reported.hash === h) return;
    this.tell({ kind: 'changed' }, { kind: 'changed', hash: h });
  }

  private tell(e: DiskEvent, reported: Reported): void {
    this.reported = reported;
    for (const fn of [...this.listeners]) fn(e);
  }

  /** Calls `fn` for each disk event; returns a function that stops it. */
  onDisk(fn: (e: DiskEvent) => void): () => void {
    this.listeners.add(fn);
    return () => {
      this.listeners.delete(fn);
    };
  }

  /**
   * Lets go of the file (the window now has a design that isn't in one): no path, remembered hash or watch. The disk
   * listeners stay, for the next file. A check still reading finds nothing to compare with.
   */
  forget(): void {
    this.saves += 1;
    this.watchPath(null);
    this.current = null;
    this.hash = null;
    this.own.clear();
    this.reported = null;
  }

  /** Stops watching and forgets the file and the listeners. */
  close(): void {
    this.watchPath(null);
    this.current = null;
    this.hash = null;
    this.own.clear();
    this.reported = null;
    this.listeners.clear();
  }
}
