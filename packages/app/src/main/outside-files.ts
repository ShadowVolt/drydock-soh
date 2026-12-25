// SPDX-License-Identifier: MIT
// The texture files of an open design, watched for what other programs save into them (Surface C Task 18A): its paint
// layers and its textures' source images, in the textures folder beside it. Whether a file changed is told by its bytes'
// hash against what this window last read or wrote there, never by an event or a time alone: an event only says where to
// look, and where it names no file, one whose size, times and identity are all as they were when it was last read isn't
// read again. A changed file is read again until it holds still and is a whole PNG, as programs write in several goes, through a
// temporary file and a rename, or hold the file for a moment. One file is read at a time, by the rules every image read has
// here: a plain file directly in a textures folder that is no link, 64 MB at most. The page is told, asks for the bytes
// when it is ready for them, and decides with core what becomes of them; nothing here writes. No Electron here, so it is
// tested in Node.
//
// A source file that changed while the design was closed is found by its first look, against the hash the list has for it.
//
// Prior art: the folder is watched, not the file, so a save by rename is seen (file-guard.ts makeFolderWatcher); waiting for
// a file to hold still before reading it is what asset importers of game engines and file watchers of build tools do.
import { lstat, open } from 'node:fs/promises';
import { join } from 'node:path';
import { crc32 } from 'node:zlib';
import type { OutsideNews, OutsideRead } from '../shared/ipc';
import { TEXT } from '../shared/text';
import { hashBytes, type FolderWatcher } from './file-guard';
import { MAX_REFERENCE_BYTES } from './references';
import { inTextures, TEXTURE_FOLDER } from './texture-files';

/** How long a file has to read the same before it counts as written (ms). */
export const SETTLE_MS = 120;
/** How long a file that is gone, or isn't a whole PNG, may stay so before that is news: a program may be between two goes. */
export const PATIENCE_MS = 2000;
/** The same for one another program holds. */
export const BUSY_MS = 5000;
/** A file that never holds still lets the others have a turn after this long. */
const TURN_MS = 10_000;
/** What a save waits for a file that is being written: what it can't learn by then, its own checks and the next look see. */
const LOOK_MS = 1500;
/** The most files watched for one design, as many as its layers may be. */
const MAX_WATCHED = 512;
/** How many files a look before a save reads at once. */
const LOOK_AT_ONCE = 4;

/** When a file was made where it is, last written, and last changed in any way (its name, its times), as its drive says: ms. */
export interface FileTimes {
  made: number;
  written: number;
  changed: number;
}
/** A FileTimes of what stat gives. */
export const timesOf = (s: { birthtimeMs: number | bigint; mtimeMs: number | bigint; ctimeMs: number | bigint }): FileTimes => ({ made: Number(s.birthtimeMs), written: Number(s.mtimeMs), changed: Number(s.ctimeMs) });
/** How long after the design a source file must have been written to count as newer: a copy, an unzip or a checkout writes both in one go, and zip files round times to 2 s. */
const LATER_MS = 60_000;

/** When a design file was last saved, or came to be where it is: the latest of its times, as a copy or a restored file can keep an old one. */
export const savedAt = (t: FileTimes): number => Math.max(t.made, t.written, t.changed);

/**
 * Whether a source file was saved after the design was (`saved`: savedAt of the design file, null when not known). This is
 * asked only where a list has no hash of the file, so its picture and the ship's differ and nothing says which is newer; a
 * wrong yes would put an old picture over the ship's own, so every doubt is a no. A copied, unzipped, synced or
 * restored file was made where it is at that moment, whatever time it kept: only one that was there before the design was
 * saved counts. Windows keeps that moment when a program writes over a file, or moves the old one aside and makes
 * a new one at once; a program that renames its new file over the old one makes a new file, and gets a no too. A time set
 * by hand or read in another time zone is caught by the time of the last change, which no program sets, and a drive that
 * doesn't keep one of the times says 0.
 */
export function changedSince(t: FileTimes, saved: number | null): boolean {
  return saved !== null && t.made > 0 && t.made <= saved && Math.min(t.written, t.changed) > saved + LATER_MS;
}

/**
 * Whether another program has saved the design since Drydock did: every save of Drydock's writes the companion right after
 * the design, others leave it alone. Copies and unzipped folders keep these times, or write both in one go.
 */
export const savedByAnother = (design: FileTimes, companion: FileTimes): boolean => design.written > companion.written + LATER_MS;

/**
 * The layer files Drydock's own windows wrote last, by full path: a change that is another window's save isn't an edit by
 * another program. The order lets a window tell such a save it has passed over from the same bytes coming back later.
 */
export class OwnWrites {
  private readonly last = new Map<string, { hash: string; by: unknown; n: number }>();
  private n = 0;
  private readonly key = (path: string): string => (process.platform === 'linux' ? path : path.toLowerCase());

  wrote(by: unknown, path: string, hash: string): void {
    this.last.set(this.key(path), { hash, by, n: ++this.n });
  }
  /** The place in the order of another window's write of these bytes at `path`, when it was the last one there; else 0. */
  othersWrite(by: unknown, path: string, hash: string): number {
    const w = this.last.get(this.key(path));
    return w && w.by !== by && w.hash === hash ? w.n : 0;
  }
}

/** What one read of a file found. `whole`: a PNG from its first byte to its end, its checksums right; 'checksum' with one of them wrong. */
type Found =
  | { kind: 'bytes'; bytes: Uint8Array; hash: string; whole: boolean | 'checksum'; stamp: string; times: FileTimes }
  | { kind: 'missing' | 'busy' | 'link' | 'large' | 'folderLink' };

const NONE = new Uint8Array(0);

const codeOf = (e: unknown): string => String((e as { code?: unknown } | null)?.code ?? '');
const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

/** Whether `b` is a whole PNG: every chunk there, up to the end. 'checksum' when only a chunk's checksum is off (a file being written over in place, or a careless program). */
export function wholePng(b: Uint8Array): boolean | 'checksum' {
  if (b.length < 8 || PNG_SIGNATURE.some((x, i) => b[i] !== x)) return false;
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let good = true;
  for (let at = 8; at + 12 <= b.length; ) {
    const len = v.getUint32(at);
    if (at + 12 + len > b.length) return false;
    if (good && crc32(b.subarray(at + 4, at + 8 + len)) >>> 0 !== v.getUint32(at + 8 + len)) good = false;
    if (v.getUint32(at + 4) === 0x49454e44) return good || 'checksum'; // IEND
    at += 12 + len;
  }
  return false;
}

/** What tells a file that was written, replaced or moved in from the one that was there: its identity, size and times. */
const stampOf = (s: { dev: bigint; ino: bigint; size: bigint; mtimeNs: bigint; ctimeNs: bigint }): string => `${s.dev}:${s.ino}:${s.size}:${s.mtimeNs}:${s.ctimeNs}`;
const MISSING = 'missing';

/** The stamp of `file` now, MISSING for none; null for one to be read in any case. */
async function stampNow(folder: string, file: string): Promise<string | null> {
  try {
    const f = await lstat(join(folder, TEXTURE_FOLDER));
    if (f.isSymbolicLink() || !f.isDirectory()) return null;
    return stampOf(await lstat(join(folder, file), { bigint: true }));
  } catch (e) {
    return codeOf(e) === 'ENOENT' ? MISSING : null;
  }
}

/** Reads `file` ('textures/x.png') of the design in `folder` once, by the rules at the head of this file. */
async function readOnce(folder: string, file: string): Promise<Found> {
  try {
    const f = await lstat(join(folder, TEXTURE_FOLDER));
    if (f.isSymbolicLink() || !f.isDirectory()) return { kind: 'folderLink' };
    const path = join(folder, file);
    const s = await lstat(path);
    if (s.isSymbolicLink() || !s.isFile()) return { kind: 'link' };
    if (s.size > MAX_REFERENCE_BYTES) return { kind: 'large' };
    const h = await open(path, 'r');
    try {
      // The size again on the file opened, which may be another by now, and never past it: it may be growing.
      const stat = await h.stat({ bigint: true }), size = Number(stat.size);
      if (size > MAX_REFERENCE_BYTES) return { kind: 'large' };
      const bytes = new Uint8Array(size);
      let n = 0;
      while (n < size) {
        const { bytesRead } = await h.read(bytes, n, size - n, n);
        if (bytesRead === 0) break;
        n += bytesRead;
      }
      const got = n === size ? bytes : bytes.slice(0, n);
      return { kind: 'bytes', bytes: got, hash: hashBytes(got), whole: wholePng(got), stamp: stampOf(stat), times: timesOf(stat) };
    } finally {
      await h.close();
    }
  } catch (e) {
    return { kind: ['ENOENT', 'ENOTDIR'].includes(codeOf(e)) ? 'missing' : 'busy' };
  }
}

export interface OutsideFilesDeps {
  watch: FolderWatcher;
  /** The design's folder now, or null when it has none. */
  folder(): string | null;
  /** Tells the page. */
  tell(news: OutsideNews): void;
  /** Another window's own write (OwnWrites.othersWrite) of these bytes at this path. */
  othersWrite?(path: string, hash: string): number;
  /** Whether a file with these times was saved after the design was (changedSince). */
  later?(path: string, times: FileTimes): boolean;
  /** Whether another program had saved the design before it was opened (savedByAnother). */
  doubt?(): boolean;
  wait?(ms: number): Promise<void>;
}

/** One tab's watch over the texture files its design names. */
export class OutsideFiles {
  /** The files watched, by name in lower case. */
  private files = new Map<string, string>();
  /**
   * The hash of what this window last read or wrote in each; null for a file that wasn't there, '' for one that couldn't be
   * read. Kept for a file no longer watched: the design may name it again, with Undo or Redo, and what was saved there
   * meanwhile is news then.
   */
  private readonly seen = new Map<string, string | null>();
  /** What the page was last told of each, until it took it or the file went back. */
  private readonly told = new Map<string, string>();
  /** The last write of another window passed over, for each. */
  private readonly passed = new Map<string, number>();
  private readonly due = new Set<string>();
  /** Those of them no event named: read only when their stamp isn't the one of the last read (`stamps`). */
  private readonly unsure = new Set<string>();
  private readonly stamps = new Map<string, string>();
  /** The files whose hash is the list's own so far (setFiles `known`): what their first look finds was there before the design was opened. */
  private readonly recorded = new Set<string>();
  private stopWatch: (() => void) | null = null;
  private watching: string | null = null;
  /** The textures folder is a link: nothing in it is watched, and the page was told. */
  private linked = false;
  /** One thing at a time: a read, a look, a file handed over. */
  private chain: Promise<unknown> = Promise.resolve();
  private running = false;
  /** Saves under way, and how many have begun: what is read while one runs may be half of it. */
  private holds = 0;
  private saves = 0;
  private free: (() => void)[] = [];
  /** Looks and hand-overs waiting: a long wait for a file to settle gives way to them. */
  private hurry = 0;
  private closed = false;

  constructor(private readonly d: OutsideFilesDeps) {}

  /**
   * The files to watch from now on, as the page names them; a name that can't be a texture file is passed over. With none,
   * nothing is watched. `known`: the hash the design has on record for some of them, where this window knows none.
   */
  setFiles(names: unknown, known?: unknown): void {
    if (this.closed || !Array.isArray(names)) return;
    const next = new Map<string, string>();
    for (const n of names) if (typeof n === 'string' && inTextures(n) && next.size < MAX_WATCHED) next.set(n.toLowerCase(), n);
    for (const [k, n] of next) {
      const hash = known !== null && typeof known === 'object' && Object.hasOwn(known, n) ? (known as Record<string, unknown>)[n] : undefined;
      if (this.seen.has(k) || typeof hash !== 'string' || !/^[0-9a-f]{64}$/.test(hash)) continue;
      this.seen.set(k, hash);
      this.recorded.add(k);
    }
    for (const k of this.files.keys()) if (!next.has(k)) this.told.delete(k);
    for (const k of next.keys()) if (!this.files.has(k)) this.mustRead(k);
    this.files = next;
    this.arm();
    this.run();
  }

  /** The page was given these bytes of a file it doesn't have watched yet (the layers read at an open): they are where its watch starts. */
  read(file: string, hash: string): void {
    const k = file.toLowerCase();
    if (!this.files.has(k)) this.seen.set(k, hash);
  }

  /** A save of this window wrote these bytes there. */
  wrote(file: string, hash: string): void {
    const k = file.toLowerCase();
    this.seen.set(k, hash);
    this.told.delete(k);
    this.stamps.delete(k);
    this.recorded.delete(k);
  }

  /** The hash of `file` as the page knows it too: none while there is news of it the page hasn't taken, or before its first look. */
  known(file: string): string | null {
    const k = file.toLowerCase();
    return this.told.has(k) || this.recorded.has(k) ? null : this.seen.get(k) || null;
  }

  /** The design is another one: nothing is watched or known. */
  reset(): void {
    this.files = new Map();
    for (const m of [this.seen, this.told, this.passed, this.due, this.unsure, this.stamps, this.recorded]) m.clear();
    this.arm();
  }

  /** The design is in another folder now, its files copied there: what they hold is read afresh, but for what `wrote` said since. */
  moved(): void {
    for (const m of [this.seen, this.told, this.passed, this.stamps, this.recorded]) m.clear();
    this.arm();
  }
  /** After `moved`, once what the save wrote is known. */
  start(): void {
    for (const k of this.files.keys()) if (!this.seen.has(k)) this.mustRead(k);
    this.run();
  }

  /** A save begins: nothing read from here on counts until the function answered is called. */
  hold(): () => void {
    this.holds++;
    this.saves++;
    let done = false;
    return () => {
      if (done) return;
      done = true;
      if (--this.holds === 0) for (const f of this.free.splice(0)) f();
    };
  }

  /** Looks at `file` again soon, though nothing was heard of it. */
  check(file: string): void {
    if (this.files.has(file.toLowerCase())) this.mustRead(file.toLowerCase());
    this.run();
  }

  /**
   * Before a save: looks at the files named now, and answers what there is to tell of them, told before or not. Together,
   * a few read at a time, so what one has to be waited for is waited for once; one that isn't there is waited for by
   * nobody, as the save writes a layer's again, and is looked at once more afterwards.
   */
  look(names: unknown): Promise<OutsideNews[]> {
    const want = (Array.isArray(names) ? names : []).filter((n): n is string => typeof n === 'string' && this.files.has(n.toLowerCase()));
    return this.next(async () => {
      let reading = 0;
      const queue: (() => void)[] = [];
      const inTurn: typeof readOnce = async (folder, file) => {
        if (reading >= LOOK_AT_ONCE) await new Promise<void>((r) => queue.push(r));
        else reading++;
        try {
          return await readOnce(folder, file);
        } finally {
          const next = queue.shift();
          if (next) next();
          else reading--;
        }
      };
      const keys = want.map((n) => n.toLowerCase());
      const found = await Promise.all(keys.map((k) => this.settled(k, LOOK_MS, { look: inTurn })));
      const out: OutsideNews[] = [];
      keys.forEach((k, i) => {
        const f = found[i]!;
        if (f === null) this.mustRead(k);
        else this.judge(k, f, (x) => out.push(x), true);
      });
      return out;
    });
  }

  /** The page asks for a file it was told of (or the user answered about): its bytes as they are now, or what is wrong with it. `read`: called with its hash. */
  take(file: unknown, read?: (file: string, hash: string) => void): Promise<OutsideRead> {
    const k = typeof file === 'string' ? file.toLowerCase() : '';
    const name = this.files.get(k);
    if (name === undefined) return Promise.resolve({ ok: false, what: 'gone' });
    return this.next(async () => {
      const f = await this.settled(k, TURN_MS, { again: true });
      if (f === null) {
        this.mustRead(k);
        return { ok: false, what: 'unreadable', reason: TEXT.surface.paint.outside.why.busy };
      }
      if (f.kind !== 'bytes' || f.whole === false) return this.trouble(f);
      // Another hash than at the last look: it was saved since, while the design was open.
      const seen = this.seen.get(k), folder = this.d.folder();
      const later = (seen !== undefined && seen !== f.hash) || (folder !== null && this.d.later?.(join(folder, name), f.times) === true);
      this.seen.set(k, f.hash);
      this.stamps.set(k, f.stamp);
      this.told.delete(k);
      this.recorded.delete(k);
      read?.(name, f.hash);
      return { ok: true, bytes: f.bytes, ...(later ? { later: true as const } : {}) };
    });
  }

  close(): void {
    this.closed = true;
    this.reset();
    this.holds = 0;
    for (const f of this.free.splice(0)) f();
  }

  // ------------------------------------------------------------------

  /** Starts, moves or stops the watch on the folder, as the files and the folder are now. */
  private arm(): void {
    const folder = this.files.size > 0 && !this.closed ? this.d.folder() : null;
    if (folder === this.watching) return;
    this.stopWatch?.();
    this.stopWatch = null;
    this.linked = false;
    this.watching = folder;
    if (folder === null) return;
    // A folder that is a link is never watched; one not there yet is, once it is.
    void lstat(join(folder, TEXTURE_FOLDER)).then((s) => s.isSymbolicLink() || !s.isDirectory(), () => false).then((link) => {
      if (this.watching !== folder || this.closed) return;
      if (link) return this.drop();
      this.stopWatch = this.d.watch(join(folder, TEXTURE_FOLDER), (n) => this.files.has(`${TEXTURE_FOLDER}/${n.toLowerCase()}`), (names) => {
        for (const k of this.files.keys()) {
          if (names === null) this.glance(k);
          else if (names.has(k.slice(TEXTURE_FOLDER.length + 1))) this.mustRead(k);
        }
        this.run();
      });
      // What was saved between the first read and the start of the watch was heard by no one.
      for (const k of this.files.keys()) this.glance(k);
      this.run();
    });
  }

  /** `k` is to be read again. */
  private mustRead(k: string): void {
    this.due.add(k);
    this.unsure.delete(k);
  }
  /** `k` may have changed: it is read again unless it plainly hasn't. */
  private glance(k: string): void {
    if (this.due.has(k)) return;
    this.due.add(k);
    this.unsure.add(k);
  }

  /** The folder is a link, or turned into one: it is let go of, and said once. */
  private drop(): void {
    this.stopWatch?.();
    this.stopWatch = null;
    this.due.clear();
    if (!this.linked) this.d.tell({ what: 'link' });
    this.linked = true;
  }

  /** `job` after what is under way, which is asked to be quick about it. */
  private next<T>(job: () => Promise<T>): Promise<T> {
    this.hurry++;
    const run = this.chain.then(async () => {
      this.hurry--;
      return job();
    });
    this.chain = run.catch(() => undefined);
    return run;
  }

  /** Looks at the files that are due, one after another. */
  private run(): void {
    if (this.running || this.closed || this.linked || this.watching === null || this.due.size === 0) return;
    this.running = true;
    this.chain = this.chain.then(async () => {
      const k = this.due.values().next().value;
      if (k === undefined) return;
      this.due.delete(k);
      const folder = this.d.folder(), name = this.files.get(k);
      if (this.unsure.delete(k) && folder !== null && name !== undefined && this.stamps.has(k) && (await stampNow(folder, name)) === this.stamps.get(k)) return;
      const f = await this.settled(k, TURN_MS);
      if (f !== null) this.judge(k, f, (x) => this.d.tell(x));
      else if (this.files.has(k)) this.mustRead(k);
    }).catch((e: unknown) => console.warn('a texture file could not be looked at', e)).then(() => {
      this.running = false;
      // Another turn of the loop between two files, so a look that waits goes first.
      setImmediate(() => this.run());
    });
  }

  private async unheld(): Promise<void> {
    while (this.holds > 0) await new Promise<void>((r) => this.free.push(r));
  }

  /**
   * The file once it holds still: the same bytes twice and a whole PNG, or a trouble that lasted. Null when it didn't within
   * `most` ms, when something else is waiting, or when it is watched no more. Bytes known already are answered at once.
   * `again`: for the page, which has been told of the file. `look`: before a save, by this reader: one that isn't there is
   * null at once, and no bytes are kept.
   */
  private async settled(k: string, most: number, o: { again?: boolean; look?: typeof readOnce } = {}): Promise<Found | null> {
    const again = o.again === true;
    const wait = this.d.wait ?? ((ms: number) => new Promise<void>((r) => setTimeout(r, ms)));
    let last: Found | null = null, quiet = 0, spent = 0, pause = SETTLE_MS, saves = -1;
    for (;;) {
      await this.unheld();
      const folder = this.d.folder(), name = this.files.get(k);
      if (folder === null || name === undefined) return null;
      const begun = this.saves;
      let now = await (o.look ?? readOnce)(folder, name);
      if (o.look && now.kind === 'bytes') now = { ...now, bytes: NONE };
      // A save that began meanwhile, or a folder that isn't the design's any more: this read says nothing.
      if (begun !== this.saves || folder !== this.d.folder()) {
        last = null;
        continue;
      }
      if (now.kind === 'folderLink') return now;
      // Not there, and not known to have been: nothing went away.
      if (now.kind === 'missing' && (this.seen.get(k) ?? null) === null && !this.told.has(k)) return now;
      if (now.kind === 'missing' && o.look) return null;
      if (now.kind === 'bytes' && (now.hash === this.seen.get(k) || (again && last === null && now.whole === true && this.told.get(k) === `changed:${now.hash}`))) return now;
      const same = last !== null && saves === begun && last.kind === now.kind && (now.kind !== 'bytes' || now.hash === (last as { hash: string }).hash);
      quiet = same ? quiet + pause : 0;
      if (last !== null && !same) pause = Math.min(pause * 2, 1000);
      [last, saves] = [now, begun];
      const needs = now.kind === 'bytes' ? (now.whole === true ? SETTLE_MS : PATIENCE_MS) : now.kind === 'missing' ? PATIENCE_MS : now.kind === 'busy' ? BUSY_MS : SETTLE_MS;
      if (quiet >= needs) return now;
      if (spent >= most || (this.hurry > 0 && !again && most === TURN_MS)) return null;
      await wait(pause);
      spent += pause;
    }
  }

  /** What is wrong with a file that held still but can't be used. */
  private trouble(f: Found): Extract<OutsideRead, { ok: false }> {
    const why = TEXT.surface.paint.outside.why;
    if (f.kind === 'missing') return { ok: false, what: 'gone' };
    return { ok: false, what: 'unreadable', reason: f.kind === 'link' || f.kind === 'folderLink' ? why.link : f.kind === 'large' ? why.large : f.kind === 'busy' ? why.busy : why.notWhole };
  }

  /** Tells what `f` is to the page, when it is news (or with `repeat`, though told before): nothing for the bytes last read or written here, or on a first look. */
  private judge(k: string, f: Found, tell: (n: OutsideNews) => void, repeat = false): void {
    const name = this.files.get(k);
    if (name === undefined) return;
    if (f.kind === 'folderLink') return this.drop();
    const good = f.kind === 'bytes' && f.whole !== false;
    const hash = f.kind === 'bytes' ? f.hash : null;
    const stamp = f.kind === 'bytes' ? f.stamp : f.kind === 'missing' ? MISSING : null;
    if (stamp === null) this.stamps.delete(k);
    else this.stamps.set(k, stamp);
    // Only the first look at a file can find what the design's own record missed.
    const first = this.recorded.delete(k);
    if (!this.seen.has(k)) {
      this.seen.set(k, good ? hash : f.kind === 'missing' ? null : '');
      return;
    }
    const seen = this.seen.get(k);
    if ((good && hash === seen) || (f.kind === 'missing' && seen === null)) {
      if (this.told.delete(k)) tell({ what: 'back', file: name });
      return;
    }
    if (good) {
      const n = this.d.othersWrite?.(join(this.d.folder()!, name), hash!) ?? 0;
      if (n > (this.passed.get(k) ?? 0)) {
        this.passed.set(k, n);
        this.seen.set(k, hash);
        return;
      }
    }
    const trouble = good ? null : this.trouble(f);
    const key = trouble === null ? `changed:${hash}` : trouble.what === 'gone' ? 'gone' : `unreadable:${hash ?? f.kind}`;
    if (this.told.get(k) === key && !repeat) return;
    // Told again before the page took it, it is still what the first look found.
    const again = first && good && (this.told.get(k) ?? key) === key;
    if (again) this.recorded.add(k);
    const before = first && (again || !good) ? { before: true as const, ...(this.d.doubt?.() ? { doubt: true as const } : {}) } : {};
    this.told.set(k, key);
    tell(trouble === null ? { what: 'changed', file: name, ...before } : { what: trouble.what, file: name, ...before, ...(trouble.reason === undefined ? {} : { reason: trouble.reason }) });
  }
}
