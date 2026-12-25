// SPDX-License-Identifier: MIT
// The companion inside a design's .SoH, for the hosts that read and write the files: the app's main process and Claude's
// tools. The core has the rule for the block (packages/core-rs/rust/src/companion/block.rs); here a file is taken apart into
// what the game reads and what Drydock keeps behind it, and put together again. Also the copy of the latest companion that
// Drydock keeps on the PC for each ship file, as a save in the game's designer drops the block.
import { createHash } from 'node:crypto';
import { mkdir, open, readdir, readFile, rename, rm, stat } from 'node:fs/promises';
import { homedir } from 'node:os';
import { basename, join, resolve } from 'node:path';
import { CoreLost, op, type BlockIs } from '@drydock-soh/core-rs';
import { replaceWhole } from './layer-files';

/** The bytes at a file's start that say where its design ends, and those at a block's start that tell it from others' bytes. */
const HEAD_BYTES = 10;
const MARK_BYTES = 24;

/**
 * All that is inside a recovery copy of a design whose notes couldn't be read. It holds nothing to keep, so it is never taken for
 * a ship's notes: saved over the ship, it would replace the real ones. The app's own copy of it
 * (packages/app/src/shared/notes-unread.ts) is these very words, and never others: older copies are known by them.
 */
export const NOTES_UNREAD =
  "Drydock couldn't read this design's companion file (.drydock.json) when the design was opened, so this recovery copy has no rooms, paint layers or other notes. The companion file itself was left as it was.\n";

/** A design's file taken apart. */
export interface SohFile {
  /** What the game reads: the design's own bytes, the whole file when nothing is behind them. */
  readonly design: Uint8Array;
  readonly is: BlockIs;
  /** The companion's text as the file has it; null unless `is` is 'read'. */
  readonly text: string | null;
  /** The block's bytes as they are, to be kept where the text can't be used; null when there is none of Drydock's, or it says only that there was nothing to read (NOTES_UNREAD). */
  readonly block: Uint8Array | null;
}

/** Takes a file's bytes apart: what is no design's file comes back whole, for the reader to refuse. Throws only where the core has no memory for the text. */
export function splitSoh(file: Uint8Array): SohFile {
  const end = op('inside.end', { head: file.slice(0, HEAD_BYTES) });
  if (end === null || end >= file.length) return { design: file, is: 'none', text: null, block: null };
  const design = file.subarray(0, end);
  // Bytes that are nobody's aren't looked through.
  if (op('inside.read', { tail: file.slice(end, end + MARK_BYTES) }).is === 'none') return { design, is: 'none', text: null, block: null };
  const block = file.slice(end);
  const { is, text } = op('inside.read', { tail: block });
  return { design, is, text, block: text === NOTES_UNREAD ? null : block };
}

/** A design's bytes, as a save gives them, with `block` behind them. */
export function withBlock(design: Uint8Array, block: Uint8Array): Uint8Array {
  const out = new Uint8Array(design.length + block.length);
  out.set(design);
  out.set(block, design.length);
  return out;
}

/** A design's bytes with its companion's text behind them. The text loses the folders of the user's PC, but in a `recovery` copy. */
export const withCompanion = (design: Uint8Array, text: string, recovery = false): Uint8Array => withBlock(design, op('inside.block', { text, recovery }));

/** The file's text with the places of prop libraries that the PC's copy of it has. One that isn't JSON comes back as it is, for the reader to refuse. */
export function withPlaces(text: string, copy: string | null): string {
  if (copy === null || text === copy) return text;
  try {
    return op('inside.withPlaces', { text, copy });
  } catch (e) {
    if (e instanceof CoreLost) throw e;
    return text;
  }
}

/** Reads `n` bytes from `at` on, fewer at the file's end. */
async function piece(f: Awaited<ReturnType<typeof open>>, at: number, n: number): Promise<Uint8Array> {
  const out = new Uint8Array(n);
  let got = 0;
  while (got < n) {
    const { bytesRead } = await f.read(out, got, n - got, at + got);
    if (bytesRead === 0) break;
    got += bytesRead;
  }
  return out.subarray(0, got);
}

/** What is behind the design in the file at `path`, without reading the design: for a look through a folder. `most`: a longer block isn't read, and counts as damaged. */
export async function blockAt(path: string, most: number): Promise<{ is: BlockIs; text: string | null; bytes: number }> {
  const f = await open(path, 'r');
  try {
    const { size } = await f.stat();
    const end = op('inside.end', { head: await piece(f, 0, HEAD_BYTES) });
    if (end === null || end >= size || op('inside.read', { tail: await piece(f, end, MARK_BYTES) }).is === 'none') return { is: 'none', text: null, bytes: 0 };
    const bytes = size - end;
    if (bytes > most) return { is: 'damaged', text: null, bytes };
    return { ...op('inside.read', { tail: await piece(f, end, bytes) }), bytes };
  } finally {
    await f.close();
  }
}

// ------------------------------------------------------------------ the copies on the PC

/** The folder for the copies in Drydock's own folder on this PC (Electron's userData). */
export const COPIES_FOLDER = 'companions';

/** Drydock's own folder on this PC, as the app has it (Electron's userData), for a host without Electron. */
export function drydockFolder(env: NodeJS.ProcessEnv = process.env, platform: NodeJS.Platform = process.platform): string {
  if (env.DRYDOCK_USER_DATA) return env.DRYDOCK_USER_DATA;
  const home = homedir();
  if (platform === 'win32') return join(env.APPDATA || join(home, 'AppData', 'Roaming'), 'Drydock');
  if (platform === 'darwin') return join(home, 'Library', 'Application Support', 'Drydock');
  return join(env.XDG_CONFIG_HOME || join(home, '.config'), 'Drydock');
}

/** A copy as a list shows it. */
export interface CopyListed {
  /** Its file's name in the copies' folder. */
  readonly id: string;
  /** The ship file it was kept for. */
  readonly ship: string;
  readonly savedAt: number;
}
export interface CompanionCopy extends CopyListed {
  readonly text: string;
}

/** The longest part of a ship's name in a copy's, which only helps whoever looks into the folder. */
const NAME_LIMIT = 80;
const MOST_COPY_BYTES = 256 * 1024 * 1024;
/** How much of a copy's start is read for a list: its ship and time come before the text. */
const LISTED_BYTES = 64 * 1024;
const COPY_NAME = /^.* \([0-9a-f]{16}\)( earlier( \d+)?)?\.json$/;
/** How many copies are kept of what a ship's file held before, and how many of notes in it that couldn't be read. */
const EARLIER = 5;
const UNREAD = 5;
/** The most the folder holds: past either, the oldest go, those of what a file held before first. */
const MOST_FILES = 2000;
const MOST_BYTES = 2 * 1024 * 1024 * 1024;
const OF_COPIES = /^.* \([0-9a-f]{16}\)( earlier( \d+)?)?\.json$|^.* \([0-9a-f]{16}\) unread [0-9a-f]{16}\.block$/;

/**
 * The latest companion of each ship file opened or saved on this PC, found again by the file's place and name. One file a ship, and
 * a few more for those before it, where a save took the place of one that this session never had in it: so nothing
 * is lost to a ship opened without its notes and saved, or to another ship saved over it.
 */
export class CompanionCopies {
  constructor(readonly dir: string, private readonly platform: NodeJS.Platform = process.platform) {}

  /** `kind`: what follows the ship's name and tag. */
  private fileOf(ship: string, kind = '.json'): string {
    const at = resolve(ship);
    const tag = createHash('sha256').update(this.platform === 'win32' ? at.toLowerCase() : at).digest('hex').slice(0, 16);
    const stem = basename(at).replace(/\.soh$/i, '').slice(0, NAME_LIMIT);
    // By one spelling, as the tag is: a ship file named again in other letters has the same copy.
    return join(this.dir, `${this.platform === 'win32' ? stem.toLowerCase() : stem} (${tag})${kind}`);
  }

  /** The copy for the ship file at `ship`; null when there is none that can be read. */
  find(ship: string): Promise<CompanionCopy | null> {
    return this.read(basename(this.fileOf(ship)));
  }

  /** The copy of that `id`; null when there is none that can be read. */
  async read(id: string): Promise<CompanionCopy | null> {
    if (!COPY_NAME.test(id) || id !== basename(id)) return null;
    try {
      const path = join(this.dir, id);
      if ((await stat(path)).size > MOST_COPY_BYTES) return null;
      const c = JSON.parse(await readFile(path, 'utf8')) as Record<string, unknown> | null;
      if (c === null || typeof c !== 'object' || typeof c.ship !== 'string' || typeof c.savedAt !== 'number' || typeof c.text !== 'string') return null;
      return { id, ship: c.ship, savedAt: c.savedAt, text: c.text };
    } catch {
      return null;
    }
  }

  /** Every copy, the newest first. */
  async list(): Promise<CopyListed[]> {
    const names = await readdir(this.dir).catch(() => [] as string[]);
    const all = await Promise.all(names.filter((n) => COPY_NAME.test(n)).map((n) => this.listed(n)));
    return all.filter((c) => c !== null).sort((a, b) => b.savedAt - a.savedAt);
  }

  private async listed(id: string): Promise<CopyListed | null> {
    try {
      const f = await open(join(this.dir, id), 'r');
      try {
        // `keep` writes the ship and the time first: the text may be large, and there may be hundreds of copies.
        const start = new TextDecoder().decode(await piece(f, 0, LISTED_BYTES));
        const m = /^\{"ship":("(?:[^"\\]|\\.)*"),"savedAt":(\d+),/.exec(start);
        return m === null ? null : { id, ship: JSON.parse(m[1]!) as string, savedAt: Number(m[2]) };
      } finally {
        await f.close();
      }
    } catch {
      return null;
    }
  }

  /**
   * Keeps `text` as the ship's copy; null: the ship was saved with nothing to keep. `same`: the companion saved is the one
   * the copy there is of, gone on with. Else that copy is moved out of the way first, as an earlier one.
   */
  async keep(ship: string, text: string | null, same: boolean, now = Date.now()): Promise<void> {
    const file = this.fileOf(ship);
    if (!same || text === null) {
      // One that is there and can't be read is moved too.
      const there = await this.find(ship);
      if (there === null ? await isThere(file) : there.text !== text) await rename(file, await this.earlierPlace(ship));
    }
    if (text === null) return;
    const more = !(await isThere(file));
    await mkdir(this.dir, { recursive: true });
    await replaceWhole(file, new TextEncoder().encode(JSON.stringify({ ship: resolve(ship), savedAt: now, text })));
    if (more) await this.tidy(file);
  }

  /** Where the next earlier copy goes: a free place, else that of the oldest. */
  private async earlierPlace(ship: string): Promise<string> {
    let oldest: { readonly at: string; readonly savedAt: number } | null = null;
    for (let n = 1; n <= EARLIER; n++) {
      const at = this.fileOf(ship, ` earlier${n === 1 ? '' : ` ${n}`}.json`);
      if (!(await isThere(at))) return at;
      const savedAt = (await this.listed(basename(at)))?.savedAt ?? 0;
      if (oldest === null || savedAt < oldest.savedAt) oldest = { at, savedAt };
    }
    return oldest!.at;
  }

  /** Makes the text a ship's file holds the ship's copy, unless the copy there is that very one (true). */
  async keepFound(ship: string, text: string): Promise<boolean> {
    const there = await this.find(ship);
    const whole = withPlaces(text, there?.text ?? null);
    if (whole === there?.text) return true;
    await this.keep(ship, whole, false);
    return false;
  }

  /** Keeps a block nobody here can read, as it is, under a name of its own; the file's path. */
  async keepBlock(ship: string, block: Uint8Array): Promise<string> {
    const file = this.fileOf(ship, ` unread ${createHash('sha256').update(block).digest('hex').slice(0, 16)}.block`);
    if (await isThere(file)) return file;
    await mkdir(this.dir, { recursive: true });
    await replaceWhole(file, block);
    await this.tidy(file, ship);
    return file;
  }

  /** Keeps the folder within its bounds, and the unread blocks of `ship` within theirs. `made`, just written, stays. What can't be removed stays too. */
  private async tidy(made: string, ship?: string): Promise<void> {
    const names = (await readdir(this.dir).catch(() => [] as string[])).filter((n) => OF_COPIES.test(n));
    const looked = names.map(async (name) => stat(join(this.dir, name)).then((s) => ({ name, bytes: s.size, at: s.mtimeMs }), () => null));
    const all = (await Promise.all(looked)).filter((f) => f !== null).sort((a, b) => a.at - b.at);
    const go = new Set<string>();
    if (ship !== undefined) {
      const start = basename(this.fileOf(ship, ' unread '));
      all.filter((f) => f.name.startsWith(start) && f.name !== basename(made)).slice(0, -(UNREAD - 1)).forEach((f) => go.add(f.name));
    }
    let [count, bytes] = [all.length, all.reduce((n, f) => n + f.bytes, 0)];
    const before = (n: string): boolean => /( earlier( \d+)?\.json|\.block)$/.test(n);
    for (const f of [...all.filter((x) => before(x.name)), ...all.filter((x) => !before(x.name))]) {
      if (count <= MOST_FILES && bytes <= MOST_BYTES) break;
      if (f.name === basename(made) || go.has(f.name)) continue;
      go.add(f.name);
      count -= 1;
      bytes -= f.bytes;
    }
    await Promise.all([...go].map((n) => rm(join(this.dir, n), { force: true }).catch(() => undefined)));
  }
}

const isThere = (path: string): Promise<boolean> => stat(path).then(() => true, (e: unknown) => (e as NodeJS.ErrnoException | null)?.code !== 'ENOENT');

/** What a write takes out of a ship's file. */
export interface TakenOut {
  /** Where the notes are kept that couldn't be read; null for those that could, which are the ship's copy on this PC. */
  readonly unread: string | null;
  /** The copy on this PC had them already. */
  readonly had: boolean;
}

/**
 * Before the file at `ship`, which holds `there` now, is written over with `next` behind the design (null: nothing): what
 * Drydock keeps in it and `next` isn't is put on this PC first. Null when the write takes nothing out. Throws when it can't
 * be kept, and then the file must not be written.
 */
export async function keepTakenOut(ship: string, there: Uint8Array, next: Uint8Array | null, copies: CompanionCopies): Promise<TakenOut | null> {
  const { is, text, block } = splitSoh(there);
  if (block === null || (next !== null && Buffer.compare(block, next) === 0)) return null;
  if (is === 'read') return { unread: null, had: await copies.keepFound(ship, text!) };
  return { unread: await copies.keepBlock(ship, block), had: false };
}

/** The folder of copies in Drydock's own folder (drydockFolder, or `folder`). */
export const copiesIn = (folder = drydockFolder()): CompanionCopies => new CompanionCopies(join(folder, COPIES_FOLDER));
