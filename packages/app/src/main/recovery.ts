// SPDX-License-Identifier: MIT
// Crash recovery (1b design §5.1): while a window's design has unsaved changes, the user's or Claude's, main keeps a
// recovery copy of it, `<name>.recovery.SoH`, written every RECOVERY_EVERY_MS and at once on the app's own errors. The
// copy of a saved design is beside it; an unsaved design's is in the project folder (or the settings folder's
// recovery/ when there is none). The companion text (rooms and the like) is inside the copy, as a design's is inside
// its file; an earlier Drydock's copy has a file of its own beside it (`<name>.recovery.drydock.json`), which is read, and goes
// with it. Recovery writes only recovery names, so the design's own .SoH is never touched, and a keeper writes over or removes only copies it wrote or
// was given. A copy that can't go where it belongs goes to the settings folder under a stand-in name that carries a
// short tag of its own folder, so two designs of one name don't share it, and findRecovery finds it there. No Electron
// here: main.ts passes the file calls and the worker's snapshot in, and the tests pass their own.
import { NOTES_UNREAD } from '../shared/notes-unread';
import { createHash } from 'node:crypto';
import { readFile, stat } from 'node:fs/promises';
import { basename, dirname, join, resolve } from 'node:path';
import { companionPathOf, splitSoh, withBlock, withCompanion } from '@drydock-soh/tools';
import type { RecoveryLeftOut } from '@drydock-soh/core/api';
import { TEXT } from '../shared/text';
import { companionFor } from './companion-files';

/** How often a dirty design's copy is brought up to date. */
export const RECOVERY_EVERY_MS = 90_000;

const RECOVERY = /\.recovery\.soh$/i;
const RECOVERY_COMPANION = /\.recovery\.drydock\.json$/i;
/** Characters Windows doesn't allow in a file name, and control characters. */
// eslint-disable-next-line no-control-regex
const BAD_NAME = /[<>:"/\\|?*\u0000-\u001f]/g;
/** A name longer than this is cut: the folder's path and the suffix still have to fit. */
const NAME_LIMIT = 120;
/** How many stand-in names a copy may take in the settings folder (the first is used unless it is in use). */
const STAND_INS = 10;
/** A page that crashes again within this time is not loaded again. */
export const CRASH_WINDOW_MS = 60_000;

/** A path as a key: resolved, and without case on Windows. */
const keyOf = (p: string): string => {
  const r = resolve(p);
  return process.platform === 'win32' ? r.toLowerCase() : r;
};

/** Whether a window's page that crashes now, after the crashes at `earlier` (ms), has crashed twice within CRASH_WINDOW_MS. */
export function tooManyCrashes(earlier: readonly number[], now: number): boolean {
  return earlier.some((t) => now - t < CRASH_WINDOW_MS);
}

/**
 * The names in the settings folder a copy that belongs at `copy` may take instead: "<name> (<tag>).recovery.SoH",
 * then "<name> (<tag> 2)…", where the tag is 8 hex digits of a hash of the copy's own folder.
 */
export function standInsFor(fallbackDir: string, copy: string): string[] {
  const stem = basename(copy).replace(RECOVERY, '');
  const tag = createHash('sha256').update(keyOf(dirname(copy))).digest('hex').slice(0, 8);
  return Array.from({ length: STAND_INS }, (_, i) => join(fallbackDir, `${stem} (${tag}${i === 0 ? '' : ` ${i + 1}`}).recovery.SoH`));
}

/** Whether `file` (a name or a path) is a recovery copy: it ends `.recovery.SoH`, in any case. */
export function isRecoveryName(file: string): boolean {
  return RECOVERY.test(file);
}

/** The copy of the design at `design`: in its folder, `<name>.recovery.SoH` whatever the case of the design's own extension. */
export function recoveryPathFor(design: string): string {
  const file = basename(design);
  const stem = /\.soh$/i.test(file) ? file.slice(0, -4) : file;
  return join(dirname(design), `${stem}.recovery.SoH`);
}

/** The companion file an earlier Drydock kept beside a copy: `<name>.recovery.drydock.json`. */
export function recoveryCompanionOf(copy: string): string {
  return companionPathOf(copy);
}

/**
 * The file name for an unsaved design's copy: "<safe name> (unsaved).recovery.SoH", then "(unsaved 2)" and on while
 * `taken` says the name is in use. The safe name has the characters Windows refuses as "_", no trailing dots or
 * spaces, and is "Untitled" when nothing is left.
 */
export function unsavedRecoveryName(name: string, taken: (file: string) => boolean): string {
  let safe = name.replace(BAD_NAME, '_').slice(0, NAME_LIMIT).replace(/[. ]+$/, '');
  if (safe === '') safe = TEXT.document.untitled;
  for (let n = 1; ; n++) {
    const file = `${safe} (unsaved${n === 1 ? '' : ` ${n}`}).recovery.SoH`;
    if (!taken(file)) return file;
  }
}

/** The design a copy is of, by its file name: "Ship.recovery.SoH" and "Ship (unsaved 2).recovery.SoH" are both "Ship". */
export function sourceNameOf(copy: string): string {
  const name = basename(copy).replace(RECOVERY, '').replace(/ \([0-9a-f]{8}(?: \d+)?\)$/, '').replace(/ \(unsaved(?: \d+)?\)$/, '');
  return name === '' ? TEXT.document.untitled : name;
}

/** Whether `file` is one of the project folder's own unsaved copies, as listRecovered lists them. */
export function isUnsavedRecoveryName(file: string): boolean {
  return /^.+ \(unsaved(?: \d+)?\)\.recovery\.soh$/i.test(file);
}

/** A copy offered when its design is opened. `others` names the design's other copies still on disk, if any. */
export interface FoundCopy {
  path: string;
  bytes: Uint8Array;
  savedAt: number;
  companionText?: string;
  /** The copy's companion is there but couldn't be read: why. */
  companionUnread?: string;
  /** It is inside the copy: Drydock wrote both. */
  inside: boolean;
  older?: true;
  others?: string[];
}

/** The design's copies on disk (beside it, and its stand-ins when `fallbackDir` is given), with their times, newest first. */
async function copiesOf(design: string, fallbackDir: string | undefined, skip: (copy: string) => boolean): Promise<{ path: string; time: number }[]> {
  const beside = recoveryPathFor(design);
  const out: { path: string; time: number }[] = [];
  for (const copy of [beside, ...(fallbackDir === undefined ? [] : standInsFor(fallbackDir, beside))]) {
    try {
      const s = await stat(copy);
      if (s.isFile() && !skip(copy)) out.push({ path: copy, time: s.mtimeMs });
    } catch {
      // not there
    }
  }
  return out.sort((a, b) => b.time - a.time);
}

/** Reads the chosen copy and its companion; null when it can't be read. */
async function readFound(pick: { path: string; time: number }, all: { path: string }[], older: boolean): Promise<FoundCopy | null> {
  let bytes: Uint8Array;
  try {
    bytes = new Uint8Array(await readFile(pick.path));
  } catch {
    return null;
  }
  const found = await companionFor(pick.path, bytes, null);
  const { companionText } = found;
  const companionUnread = found.lost ? TEXT.companion.damagedShort : found.companionUnread;
  const others = all.filter((c) => c.path !== pick.path).map((c) => c.path);
  return {
    path: pick.path,
    bytes: found.design,
    savedAt: pick.time,
    inside: found.inside,
    ...(companionText === null ? {} : { companionText }),
    ...(companionUnread === undefined ? {} : { companionUnread }),
    ...(older ? { older: true as const } : {}),
    ...(others.length ? { others } : {}),
  };
}

/**
 * The newest copy of the design at `design` that is newer than the design (its time is later than the design's):
 * beside it, or, given `fallbackDir`, one of its stand-ins in the settings folder. Its path, bytes, time in ms, its
 * companion text when that file is there, and the design's other copies (`others`) when there are any. `skip` leaves
 * out copies (one another window holds). Null when there is none; an older copy is offered by findOlderRecovery.
 */
export async function findRecovery(design: string, fallbackDir?: string, skip: (copy: string) => boolean = () => false): Promise<FoundCopy | null> {
  let designTime: number;
  try {
    designTime = (await stat(design)).mtimeMs;
  } catch {
    // No design to compare with: the caller is opening it, so it reads that failure itself.
    return null;
  }
  const all = await copiesOf(design, fallbackDir, skip);
  const pick = all.find((c) => c.time > designTime);
  return pick ? readFound(pick, all, false) : null;
}

/**
 * The newest copy of the design that is older than the design (made before the design was last saved, and never
 * answered for), beside it or among its stand-ins: offered as older, so it can be restored or discarded instead of
 * staying in the way. `skip` as findRecovery's.
 */
export async function findOlderRecovery(design: string, fallbackDir?: string, skip: (copy: string) => boolean = () => false): Promise<FoundCopy | null> {
  try {
    await stat(design);
  } catch {
    return null;
  }
  const all = await copiesOf(design, fallbackDir, skip);
  return all[0] ? readFound(all[0], all, true) : null;
}

/**
 * Whether a recovery copy at `copy` is one Drydock made (so a window that opens it may keep it as its copy and remove
 * it once done): one in the settings folder, an unsaved design's ("<name> (unsaved).recovery.SoH"), or one beside the
 * design it is named after. Anything else is a file someone named that way, which Drydock opens but never changes.
 */
export function madeByDrydock(copy: string, fallbackDir: string | null, exists: (p: string) => boolean): boolean {
  if (fallbackDir !== null && keyOf(dirname(copy)) === keyOf(fallbackDir)) return true;
  if (isUnsavedRecoveryName(basename(copy))) return true;
  const stem = join(dirname(copy), basename(copy).replace(RECOVERY, ''));
  return ['.SoH', '.soh', '.SOH'].some((ext) => exists(stem + ext));
}

/** What a copy call came to: the copy on disk now (null for none), whether the call wrote it, and whether the design was dirty. */
export interface CopyOutcome {
  copy: string | null;
  wrote: boolean;
  dirty: boolean;
}

/** Where a crash flush's late snapshot goes: the design as it was when the flush began. */
interface Detached {
  name: string;
  path: string | null;
  unsaved: string | null;
  dir: string;
}

/**
 * The message when a tab's page crashed twice within a minute: by whether the design had unsaved changes. It names the
 * tab's design (`name`), since the tab may not be the one shown.
 */
export function crashLoopMessage(o: { name: string; dirty: boolean; copy: string | null }): string {
  if (!o.dirty) return TEXT.recovery.crashLoopNothing(o.name);
  return o.copy === null ? TEXT.recovery.crashLoopLost(o.name) : TEXT.recovery.crashLoop(o.name, o.copy);
}

/** A design's state as the keeper follows it: DocumentState's path, name and dirty. */
export interface KeptState {
  path: string | null;
  name: string;
  dirty: boolean;
}

/** The worker's snapshot: the design's bytes (null with none open), its step count, and its companion text. */
export interface RecoverySnapshot {
  bytes: Uint8Array | null;
  seq: number;
  /** The companion's text, or NOTES_UNREAD for one that couldn't be read; null when there is none to keep; left out when not known. */
  companionText?: string | null;
  /** What the companion's text leaves out (core's recovery copy rule): the keeper tells the user once. */
  companionLeftOut?: readonly RecoveryLeftOut[];
}

export interface KeeperOptions {
  snapshot(): Promise<RecoverySnapshot>;
  write(path: string, bytes: Uint8Array): Promise<void>;
  remove(path: string): Promise<void>;
  exists(path: string): boolean;
  /** `<userData>/recovery`: where copies go when there is no project folder, or their own folder can't be written. */
  fallbackDir: string;
  /** Records the companion of each copy the keeper writes, by the copy's path (recovery-trust.ts), so only those may carry unsaved images (review I6). */
  trust?: { record(path: string, text: string): void; remove(path: string): void; expect?(path: string, text: string): () => void };
  /** Tells the window (its notice bar). */
  say(text: string): void;
  /**
   * The copy paths every window's keeper holds or has chosen (as keys: resolved, without case on Windows), shared by
   * main's keepers so two windows never pick one name. Default: this keeper's own.
   */
  claims?: Set<string>;
  /**
   * How long a tick waits for the worker's snapshot before giving up on this tick (default 2000 ms), so a long tool
   * call doesn't hold up Don't save, a restore or a state change behind it.
   */
  chainWaitMs?: number;
  log?(text: string): void;
}

const why = (e: unknown): string => (e instanceof Error ? e.message : String(e));

/**
 * One window's recovery copy. Main tells it the window's document state (setDocumentState) and calls tick() every
 * RECOVERY_EVERY_MS; flush() on the app's errors; writeNow() with the page's bytes when the document worker is lost.
 * Its file calls run one at a time, in the order asked.
 *
 * The copy is removed by a clean state (a save, an undo back to the saved design), by a state on another file (Save
 * As, another design opened after Don't save) and by discard() (Don't save on close). release() forgets it without
 * removing it, before a crashed page is reloaded.
 */
export class RecoveryKeeper {
  private doc: KeptState | null = null;
  private project: string | null = null;
  /** Where the copy belongs: beside the design, or the unsaved design's copy; null before an unsaved design's first write. */
  private target: string | null = null;
  /** The unsaved design's copy, chosen at its first write (or adopted) and kept until release. */
  private unsaved: string | null = null;
  /** The copy this window wrote or adopted, where it is on disk (the target, or a stand-in in fallbackDir). */
  private held: string | null = null;
  /** The snapshot seq of the last copy written; null when the next tick must write whatever the seq. */
  private lastSeq: number | null = null;
  private toldElsewhere = false;
  private toldNotKept = false;
  /** What was said for this design to be left out of its copies, in order; empty when nothing was. */
  private toldLeftOut = '';
  /** The copies this keeper wrote or was given (keys): the only ones it writes over or removes. */
  private readonly mine = new Set<string>();
  private readonly claims: Set<string>;
  private readonly myClaims = new Set<string>();
  /** Bumped by release(): an operation from before it no longer counts. */
  private gen = 0;
  private chain: Promise<void> = Promise.resolve();

  constructor(private readonly o: KeeperOptions) {
    this.claims = o.claims ?? new Set();
  }

  /** The window's copy: the one it holds, else where it would go; null for an unsaved design before its first copy. */
  get path(): string | null {
    return this.held ?? this.target;
  }

  /** The copy this window holds on disk now, or null. */
  get onDisk(): string | null {
    return this.held;
  }

  /** Whether this window holds the copy at `path`. */
  holds(path: string): boolean {
    return this.held !== null && keyOf(this.held) === keyOf(path);
  }

  /** The window's document state, from setDocumentState, and its project folder. */
  state(s: KeptState, project: string | null): void {
    this.doc = { path: s.path, name: s.name, dirty: s.dirty };
    this.project = project;
    const state = this.doc;
    this.queue((gen) => this.follow(state, gen));
  }

  /**
   * Brings the copy up to date when the design is dirty and has changed since the last copy (or the copy is gone). A
   * snapshot that doesn't come within `waitMs`, or chainWaitMs (a long tool call), skips this tick.
   */
  tick(waitMs?: number): Promise<void> {
    return this.queue(async (gen) => void (await this.copy(null, gen, waitMs)));
  }

  /**
   * The flush before a crashed page is reloaded: the copy now on disk, whether this flush wrote it, and whether the
   * design had unsaved changes. The snapshot is waited for outside the keeper's chain, so nothing else waits on it.
   * Main may stop waiting and release(); when the snapshot comes after that, it is written to a fresh name (never over
   * the copy from before, nor any copy a window holds), and this answers then.
   */
  async crashFlush(): Promise<CopyOutcome> {
    const doc = this.doc;
    if (!doc?.dirty) return { copy: this.held, wrote: false, dirty: false };
    const gen = this.gen;
    const ctx: Detached = { name: doc.name, path: doc.path, unsaved: this.unsaved, dir: this.project ?? this.o.fallbackDir };
    let snap: RecoverySnapshot;
    try {
      snap = await this.o.snapshot();
    } catch (e) {
      this.log(`recovery: the design couldn't be read for its copy: ${why(e)}`);
      if (gen === this.gen) this.notKept(doc.name);
      return { copy: null, wrote: false, dirty: true };
    }
    return new Promise((done) => {
      const run = async (): Promise<void> => done(gen === this.gen ? await this.place(snap, null, gen) : await this.placeDetached(snap, ctx));
      const next = this.chain.then(run);
      this.chain = next.catch((e: unknown) => {
        this.log(`recovery: ${why(e)}`);
        done({ copy: null, wrote: false, dirty: true });
      });
    });
  }

  /** The window closed: its names are free for other windows (the files stay as they are). */
  dispose(): void {
    for (const k of this.myClaims) this.claims.delete(k);
    this.myClaims.clear();
  }

  /** The same as tick, now: for the app's own errors, and for a copy that is owed, which may wait longer (`waitMs`). */
  flush(waitMs?: number): Promise<void> {
    return this.tick(waitMs);
  }

  /** The page's own bytes and companion text, when the document worker is gone. */
  writeNow(bytes: Uint8Array, companionText?: string | null, companionLeftOut?: readonly RecoveryLeftOut[]): Promise<void> {
    return this.queue(async (gen) => void (await this.copy({ bytes, seq: -1, ...(companionText === undefined ? {} : { companionText }), ...(companionLeftOut?.length ? { companionLeftOut } : {}) }, gen)));
  }

  /** This window restored the copy at `path` (or opened it as an unsaved design): it is the window's copy from now on. */
  adopt(path: string): void {
    void this.queue(async (gen) => {
      if (this.held !== null && !this.same(this.held, path)) await this.removeAt(this.held);
      if (gen !== this.gen) return;
      this.hold(path);
      this.lastSeq = null;
      if (this.doc?.path === null || this.doc === null) this.unsaved = path;
      this.target = this.doc?.path ? recoveryPathFor(this.doc.path) : path;
    });
  }

  /** Don't save on close: the copy goes. */
  discard(): Promise<void> {
    return this.queue(async (gen) => {
      const held = this.held;
      if (held === null) return;
      await this.removeAt(held);
      if (gen !== this.gen) return;
      this.held = null;
      this.lastSeq = null;
    });
  }

  /**
   * Forgets the copy without removing it: main calls it before a crashed page is reloaded, so the reloaded page's first
   * (clean, untitled) state removes nothing and the copy is there to be offered. From then on this keeper treats that
   * copy as anyone's: it doesn't write over it until it is answered for.
   */
  release(): void {
    this.gen += 1;
    this.doc = null;
    this.target = null;
    this.unsaved = null;
    this.held = null;
    this.lastSeq = null;
    this.toldElsewhere = false;
    this.toldNotKept = false;
    this.toldLeftOut = '';
    this.mine.clear();
    for (const k of this.myClaims) this.claims.delete(k);
    this.myClaims.clear();
  }

  /** Resolves once every file call asked for so far has finished. */
  settled(): Promise<void> {
    return this.chain;
  }

  private queue(fn: (gen: number) => Promise<void>): Promise<void> {
    const gen = this.gen;
    const run = this.chain.then(() => (gen === this.gen ? fn(gen) : undefined));
    this.chain = run.catch((e: unknown) => this.log(`recovery: ${why(e)}`));
    return this.chain;
  }

  private log(text: string): void {
    (this.o.log ?? ((t: string) => console.warn(t)))(text);
  }

  private same(a: string, b: string): boolean {
    return keyOf(a) === keyOf(b);
  }

  private claim(p: string): void {
    const k = keyOf(p);
    this.claims.add(k);
    this.myClaims.add(k);
  }

  private hold(p: string): void {
    this.held = p;
    this.mine.add(keyOf(p));
    this.claim(p);
  }

  /** A new state: a copy that belonged to another file goes; a clean design's copy goes. */
  private async follow(s: KeptState, gen: number): Promise<void> {
    const target = s.path !== null ? recoveryPathFor(s.path) : this.unsaved;
    if (target !== this.target) {
      const held = this.held;
      if (held !== null && (target === null || !this.same(held, target))) {
        await this.removeAt(held);
        if (gen !== this.gen) return;
        this.held = null;
      }
      this.target = target;
      this.lastSeq = null;
      this.toldLeftOut = '';
    }
    if (!s.dirty) {
      const held = this.held;
      if (held !== null) {
        await this.removeAt(held);
        if (gen !== this.gen) return;
        this.held = null;
      }
      this.lastSeq = null;
    }
  }

  /** The unsaved design's copy, chosen now and claimed before any wait: in the project folder, or the settings folder. */
  private chooseUnsaved(name: string): string {
    const dir = this.project ?? this.o.fallbackDir;
    const file = unsavedRecoveryName(name, (f) => this.o.exists(join(dir, f)) || this.claims.has(keyOf(join(dir, f))));
    this.unsaved = join(dir, file);
    this.claim(this.unsaved);
    this.target = this.unsaved;
    return this.unsaved;
  }

  /**
   * Whether this keeper may write at `place`: a copy it wrote, or a free name. Never another window's copy, and never a
   * file already there that it didn't write (a copy from before a crash, not yet answered for, or someone's own file).
   */
  private usable(place: string): boolean {
    const k = keyOf(place);
    if (this.mine.has(k)) return true;
    if (this.claims.has(k) && !this.myClaims.has(k)) return false;
    return !this.o.exists(place);
  }

  /** The worker's snapshot, or 'busy' when it doesn't come within `waitMs` (default chainWaitMs). */
  private boundedSnapshot(waitMs?: number): Promise<RecoverySnapshot | 'busy'> {
    return new Promise((done, fail) => {
      const t = setTimeout(() => done('busy'), waitMs ?? this.o.chainWaitMs ?? 2000);
      (t as { unref?: () => void }).unref?.();
      this.o.snapshot().then(
        (v) => (clearTimeout(t), done(v)),
        (e: unknown) => (clearTimeout(t), fail(e)),
      );
    });
  }

  /**
   * Writes the copy: `given` bytes (the page's), else the worker's snapshot when the design is dirty and has moved on.
   * Answers the copy now on disk (null when there is none), whether this call wrote it, and whether the design was
   * dirty.
   */
  private async copy(given: RecoverySnapshot | null, gen: number, waitMs?: number): Promise<CopyOutcome> {
    if (given === null && !this.doc?.dirty) return { copy: this.held, wrote: false, dirty: false };
    const name = this.doc?.name ?? TEXT.document.untitled;
    let snap: RecoverySnapshot;
    if (given !== null) {
      snap = given;
    } else {
      let got: RecoverySnapshot | 'busy';
      try {
        got = await this.boundedSnapshot(waitMs);
      } catch (e) {
        this.log(`recovery: the design couldn't be read for its copy: ${why(e)}`);
        if (gen === this.gen) this.notKept(name);
        return { copy: null, wrote: false, dirty: true };
      }
      if (got === 'busy') {
        this.log('recovery: the worker is busy; this copy is left to the next tick');
        return { copy: this.held, wrote: false, dirty: true };
      }
      snap = got;
      if (gen !== this.gen) return { copy: null, wrote: false, dirty: true };
    }
    return this.place(snap, given, gen);
  }

  /** Writes `snap` for this keeper's design, where it belongs or in a stand-in; the keeper holds what it wrote. */
  private async place(snap: RecoverySnapshot, given: RecoverySnapshot | null, gen: number): Promise<CopyOutcome> {
    if (given === null && !this.doc?.dirty) return { copy: this.held, wrote: false, dirty: false };
    const name = this.doc?.name ?? TEXT.document.untitled;
    const heldBefore = this.held;
    if (snap.bytes === null) return { copy: heldBefore, wrote: false, dirty: true };
    if (given === null && heldBefore !== null && snap.seq === this.lastSeq && this.o.exists(heldBefore)) {
      return { copy: heldBefore, wrote: false, dirty: true };
    }
    const target = this.target ?? this.chooseUnsaved(name);
    const inFallback = this.same(dirname(target), this.o.fallbackDir);
    const places =
      heldBefore !== null && !this.same(heldBefore, target)
        ? [heldBefore]
        : inFallback
          ? [target]
          : [target, ...standInsFor(this.o.fallbackDir, target)];
    let last: unknown = null;
    let failedBeside = false;
    let takenBeside: string | null = null;
    for (const place of places) {
      const ours = heldBefore !== null && this.same(place, heldBefore);
      if (!(ours || this.usable(place))) {
        if (this.same(place, target) && this.o.exists(place)) takenBeside = place;
        continue;
      }
      // Claimed before the write's wait, so no other window takes this name meanwhile.
      this.claim(place);
      try {
        await this.writeAt(place, snap.bytes, snap.companionText);
      } catch (e) {
        last = e;
        if (this.same(place, target)) failedBeside = true;
        continue;
      }
      if (gen !== this.gen) return { copy: place, wrote: true, dirty: true };
      this.hold(place);
      this.lastSeq = given === null ? snap.seq : null;
      this.toldNotKept = false;
      this.noteLeftOut(snap);
      if (!this.same(place, target) && !this.toldElsewhere) {
        this.toldElsewhere = true;
        this.o.say(takenBeside !== null && !failedBeside ? TEXT.recovery.elsewhereTaken(place, takenBeside) : TEXT.recovery.elsewhere(place));
      }
      return { copy: place, wrote: true, dirty: true };
    }
    this.log(`recovery: the copy of ${name} couldn't be written: ${why(last)}`);
    this.notKept(name);
    return { copy: null, wrote: false, dirty: true };
  }

  /**
   * A crash flush's snapshot that came after release(): written to a fresh name only (never over the copy from
   * before, which the reloaded window may be restoring or discarding, nor any copy a window holds), claimed while it
   * is written and freed after. The keeper doesn't hold it; findRecovery and the project list offer it.
   */
  private async placeDetached(snap: RecoverySnapshot, ctx: Detached): Promise<CopyOutcome> {
    if (snap.bytes === null) return { copy: null, wrote: false, dirty: true };
    const fallback = this.o.fallbackDir;
    let first: string;
    if (ctx.path !== null) {
      first = recoveryPathFor(ctx.path);
    } else {
      const dir = ctx.unsaved !== null ? dirname(ctx.unsaved) : ctx.dir;
      first = join(dir, unsavedRecoveryName(ctx.name, (f) => this.o.exists(join(dir, f)) || this.claims.has(keyOf(join(dir, f)))));
    }
    const candidates = this.same(dirname(first), fallback) ? [first] : [first, ...standInsFor(fallback, first)];
    let last: unknown = null;
    for (const place of candidates) {
      if (!this.free(place)) continue;
      const k = keyOf(place);
      this.claims.add(k);
      try {
        await this.writeAt(place, snap.bytes, snap.companionText);
        // The window that reads this copy later hears what isn't in it, as for any other copy.
        if (snap.companionLeftOut?.length) this.o.say(TEXT.recovery.leftOut(snap.companionLeftOut));
        return { copy: place, wrote: true, dirty: true };
      } catch (e) {
        last = e;
      } finally {
        this.claims.delete(k);
      }
    }
    this.log(`recovery: the late copy of ${ctx.name} couldn't be written: ${why(last)}`);
    return { copy: null, wrote: false, dirty: true };
  }

  /** Says once per design what its copies leave out; a copy that leaves out nothing, or something else, starts over. */
  private noteLeftOut(snap: RecoverySnapshot): void {
    const left = [...new Set(snap.companionLeftOut ?? [])].sort();
    const now = left.join();
    if (now !== '' && now !== this.toldLeftOut) this.o.say(TEXT.recovery.leftOut(left));
    this.toldLeftOut = now;
  }

  /** Says once, until a copy is written again, that no copy could be written anywhere. */
  private notKept(name: string): void {
    if (this.toldNotKept) return;
    this.toldNotKept = true;
    this.o.say(TEXT.recovery.notKept(name));
  }

  /** A name nobody holds or has: where a write after release() may go. */
  private free(place: string): boolean {
    return !this.claims.has(keyOf(place)) && !this.o.exists(place);
  }

  /**
   * The copy with its companion inside, in one write, so neither stands without the other; never a path that isn't a
   * recovery name. A companion that isn't known (`undefined`) is the one the copy there has. The file an earlier Drydock
   * kept beside the copy goes: it is of the copy before.
   */
  private async writeAt(place: string, bytes: Uint8Array, companionText: string | null | undefined): Promise<void> {
    if (!isRecoveryName(place)) throw new Error(`not a recovery copy's name: ${place}`);
    const companion = recoveryCompanionOf(place);
    if (!RECOVERY_COMPANION.test(companion)) throw new Error(`not a recovery companion's name: ${companion}`);
    if (typeof companionText === 'string') {
      const file = withCompanion(bytes, companionText, true);
      const failed = this.o.trust?.expect?.(place, companionText);
      try {
        await this.o.write(place, file);
      } catch (e) {
        failed?.();
        throw e;
      }
      this.o.trust?.record(place, companionText);
    } else if (companionText === undefined && this.o.exists(place)) {
      const there = await readFile(place).then((b) => splitSoh(new Uint8Array(b)), () => null);
      // One that says only that the notes couldn't be read goes on saying so.
      const unread = there?.text === NOTES_UNREAD;
      await this.o.write(place, unread ? withCompanion(bytes, NOTES_UNREAD, true) : there?.block ? withBlock(bytes, there.block) : bytes);
      return;
    } else {
      await this.o.write(place, bytes);
      this.o.trust?.remove(place);
    }
    if (!this.o.exists(companion)) return;
    try {
      await this.o.remove(companion);
      this.o.trust?.remove(companion);
    } catch (e) {
      // What is inside the copy is read before it.
      this.log(`recovery: ${companion} couldn't be removed: ${why(e)}`);
    }
  }

  /** Removes a copy this keeper wrote or was given, and its companion; never anything else. */
  private async removeAt(place: string): Promise<void> {
    const k = keyOf(place);
    if (!isRecoveryName(place) || !this.mine.has(k)) return;
    const companion = recoveryCompanionOf(place);
    for (const file of [place, companion]) {
      try {
        await this.o.remove(file);
        // Off the record only once it is gone: a companion that stays can still be restored with its images and paint.
        this.o.trust?.remove(file);
      } catch (e) {
        this.log(`recovery: ${file} couldn't be removed: ${why(e)}`);
      }
    }
    this.mine.delete(k);
    this.claims.delete(k);
    this.myClaims.delete(k);
  }
}
