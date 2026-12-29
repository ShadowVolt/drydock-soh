// SPDX-License-Identifier: MIT
// The companion of a design: inside its .SoH, behind the bytes the game reads (packages/tools/src/companion-inside.ts), with a
// copy on this PC, as a save in the game's designer drops it. Here is which one a design opens with, and what a save puts
// behind the design. A ship last saved before companions were kept inside has a file beside it (`<name>.drydock.json`), which
// is read as it was then, taken in at the next save and renamed. No Electron in here, so it is tested on its own.
import { lstat, readFile, realpath, stat } from 'node:fs/promises';
import { basename, resolve } from 'node:path';
import { companionPathOf, keepTakenOut, setAside, splitSoh, withPlaces, type CompanionCopies, type TakenOut } from '@drydock-soh/tools';
import { op } from '@drydock-soh/core-rs';
import type { LostNotes } from '../shared/ipc';
import { TEXT } from '../shared/text';
import { systemSaid } from './file-guard';
import { samePath } from './grants';
import { layersListed, type LayerListed } from './layer-files';
import { unsavedNameProblem } from './texture-files';
import { inspectBundledPacks, type InspectedBundledPack } from './soh-mod-packs';

export { inspectBundledPacks };
export type { InspectedBundledPack };

/** Inspects optional trailing `DRMODPK\x1a` bundled packs in a `.SoH` file without writing to disk or executing anything. */
export function bundledPacksOf(file: Uint8Array, installed: ReadonlyMap<string, string>, publicKey?: string): readonly InspectedBundledPack[] {
  return inspectBundledPacks(file, installed, publicKey);
}

/** What the page sends with a save: the companion's text (null when none is kept), what to put over another file, and whether the file it came from was unreadable. */
export interface CompanionData {
  text: string | null;
  overExisting: string;
  unreadable: boolean;
  /** The library refs' paths in the page's whole history (CompanionSave.libraryRefs); empty when the page sent none, or a malformed list. */
  libraryRefs?: string[];
  /** The source files the texture list names in the page's whole history (CompanionSave.sourceNames); each is checked again before it is copied. */
  sourceNames?: string[];
  /** The texture list's images not yet on disk (Surface B): 'textures/<name>.png' to base64 PNG; empty when none, or a malformed map. */
  unsaved?: Record<string, string>;
  /** The paint layers whose pixels the page holds (CompanionSave.layers), each checked; empty when none, or a malformed list. */
  layers?: LayerListed[];
  /** Every layer file the design's undo history names: names no other layer is given. */
  layerNames?: string[];
  /** The source files whose recorded hash stays as it is (CompanionSave.unsettled). */
  unsettled?: string[];
  /** The save's number in the document worker (CompanionSave.save); null when the page sent none. */
  save?: number | null;
  /** The page began the companion anew, as main asked (WriteResult.needAnew). */
  anew?: boolean;
  /** The companion couldn't be read, and the session has paint or notes that so are in no file (CompanionSave.unkept). */
  unkept?: boolean;
  /** The page sent what main asked for (WriteResult.needLayers): what is still missing can't be had. */
  complete?: boolean;
  /** The user agreed to save the ship without its companion (CompanionSave.withoutNotes). */
  withoutNotes?: boolean;
  /** Save a Copy (CompanionSave.copy). */
  copy?: boolean;
  /** Claude's save (CompanionSave.byClaude). */
  byClaude?: boolean;
}

/** The most library refs a save lists, and the longest. */
const MAX_LIBRARY_REFS = 10_000;
const MAX_REF_LENGTH = 4096;

/** The page's companion argument checked; anything malformed comes back as null. A malformed library ref list is dropped, never trusted. */
export function companionData(v: unknown): CompanionData | null {
  if (v === null || typeof v !== 'object') return null;
  const o = v as Record<string, unknown>;
  if ((o.text !== null && typeof o.text !== 'string') || typeof o.overExisting !== 'string' || typeof o.unreadable !== 'boolean') return null;
  const refs = o.libraryRefs;
  const libraryRefs =
    Array.isArray(refs) && refs.length <= MAX_LIBRARY_REFS && refs.every((r) => typeof r === 'string' && r.length <= MAX_REF_LENGTH) ? [...(refs as string[])] : [];
  // The unsaved images: each by core's name rule, base64 text; a bad one is left out (each checked again before it is
  // written: texture-files.ts writeUnsavedSources).
  const u = o.unsaved;
  const unsaved: Record<string, string> = {};
  if (u !== null && typeof u === 'object' && !Array.isArray(u)) {
    for (const [k, b] of Object.entries(u)) if (typeof b === 'string' && unsavedNameProblem(k) === null) unsaved[k] = b;
  }
  // However many: a name left out could be given to another file, or a hash recorded for a file the user hasn't answered about.
  const namesOf = (v: unknown): string[] => (Array.isArray(v) ? v.filter((n): n is string => typeof n === 'string' && n.length <= MAX_REF_LENGTH) : []);
  return { text: o.text, overExisting: o.overExisting, unreadable: o.unreadable, libraryRefs, unsaved, layers: layersListed(o.layers), layerNames: namesOf(o.layerNames), sourceNames: namesOf(o.sourceNames), unsettled: namesOf(o.unsettled), save: Number.isSafeInteger(o.save) ? (o.save as number) : null, complete: o.complete === true, anew: o.anew === true, unkept: o.unkept === true, withoutNotes: o.withoutNotes === true, copy: o.copy === true, byClaude: o.byClaude === true };
}

/** Whether two paths lead to the same file: the same by name, or, when both exist, the same by real path. */
async function sameFile(a: string, b: string, platform: NodeJS.Platform): Promise<boolean> {
  if (samePath(a, b, platform)) return true;
  try {
    return samePath(await realpath(a), await realpath(b), platform);
  } catch {
    return false;
  }
}

/** The system's reason for a failed write, in the system's words. */
function reasonOf(e: unknown): string {
  const said = systemSaid(e);
  if (said !== '') return said;
  const code = (e as { code?: unknown } | null)?.code;
  if (typeof code === 'string' && code !== '') return code;
  const m = (e as { message?: unknown } | null)?.message;
  return typeof m === 'string' && m !== '' ? m : 'unknown error';
}

/**
 * Whether the companion where the design at `design` is saved is, or may be, the very file that couldn't be read when it was
 * opened: `own`'s, or any there when the design came from a recovery copy (`own` null), which has no file of its own. Every
 * other one goes with the design the user replaces. One that can't be looked at counts as it.
 */
export async function isUnreadOne(design: string, own: string | null, platform: NodeJS.Platform): Promise<boolean> {
  const file = resolve(companionPathOf(design));
  try {
    await lstat(file);
  } catch (e) {
    const code = (e as { code?: unknown } | null)?.code;
    return code !== 'ENOENT' && code !== 'ENOTDIR';
  }
  return own === null || (await sameFile(file, own, platform));
}

/** What a save puts behind a design, and what comes of the rest. */
export interface Inside {
  /** The companion's text for the file; null when nothing of it is to be kept, or it couldn't be read. */
  text: string | null;
  /** In place of a text: the bytes that were behind the design, kept as they are, since what they hold can't be read. */
  block: Uint8Array | null;
  /** The companion file beside the place saved to is no longer anybody's, and is renamed once the design is written. */
  retires: boolean;
  /** Whether this is the design's companion as it is now. False where it couldn't be read: the PC's copy then stays as it is. */
  whole: boolean;
  notes: string[];
  /** Something the session holds is in no file: it stays unsaved. */
  lost: boolean;
}

/**
 * What a save to `design` puts behind it. `own`: the companion file beside the design this window read; `block`: the bytes
 * behind the design as read, when what they hold couldn't be. A file that couldn't be read when the design was opened is left
 * where it is, and what the session has of its own (`unkept`) stays unsaved.
 */
export async function insideFor(design: string, c: CompanionData, own: string | null, block: Uint8Array | null, platform: NodeJS.Platform): Promise<Inside> {
  const file = resolve(companionPathOf(design));
  if (c.unreadable && block !== null) {
    return { text: null, block, retires: true, whole: false, notes: c.unkept === true ? [TEXT.companion.newerUnsaved(design)] : [], lost: c.unkept === true };
  }
  const there = await lstat(file).then(() => true, (e: unknown) => !isMissing(e));
  if ((c.unreadable || c.anew) && there && (await isUnreadOne(design, own, platform))) {
    const holds = c.unkept === true || (c.anew === true && c.text !== null);
    return { text: null, block: null, retires: false, whole: false, notes: [holds ? TEXT.companion.leftAloneUnsaved(file) : TEXT.companion.leftAlone(file)], lost: holds };
  }
  // Main asked for one begun anew and the worker gave none: said, and unsaved.
  const notGiven = c.anew === true && c.unreadable;
  // With a file beside the design, the design says itself that it has nothing to keep: a file that can't be renamed would be read for it.
  return { text: c.text ?? (there ? c.overExisting : null), block: null, retires: there, whole: !notGiven, notes: notGiven ? [TEXT.companion.sessionNotKept(design)] : [], lost: notGiven };
}

/** Renames the companion file beside `design`, whose design has its companion inside now, and says so. `own`: the one this window read. */
export async function retireCompanion(design: string, own: string | null, platform: NodeJS.Platform): Promise<string[]> {
  const file = resolve(companionPathOf(design));
  const ours = own !== null && (await sameFile(file, own, platform));
  try {
    const to = await setAside(file);
    return to === null ? [] : [ours ? TEXT.companion.takenIn(basename(file), basename(to)) : TEXT.companion.othersRenamed(basename(file), basename(to))];
  } catch (e) {
    return [TEXT.companion.notRenamed(file, reasonOf(e))];
  }
}

/** The bytes of the file at `path` that a save is to write over; null for none. Any other failure is thrown: it may hold notes. */
async function bytesAt(path: string): Promise<Uint8Array | null> {
  try {
    return new Uint8Array(await readFile(path));
  } catch (e) {
    if (isMissing(e)) return null;
    throw e;
  }
}

/** The block of notes in the file at `path`, whatever it holds; null for none, or no file. */
export async function blockAt(path: string): Promise<Uint8Array | null> {
  const there = await bytesAt(path);
  return there === null ? null : splitSoh(there).block;
}

/** Whether a block of notes is a newer Drydock's. */
export const isNewer = (block: Uint8Array): boolean => op('inside.read', { tail: block.slice(0, 12) }).is === 'newer';

/** Keeps on this PC what a write of `next` behind the design takes out of the file at `path` (keepTakenOut). Throws when that can't be done: the file isn't written then. */
export async function keepGone(path: string, next: Uint8Array | null, copies: CompanionCopies | null): Promise<TakenOut | null> {
  const there = copies === null ? null : await bytesAt(path);
  return there === null ? null : keepTakenOut(path, there, next, copies!);
}

const isMissing = (e: unknown): boolean => {
  const code = (e as { code?: unknown } | null)?.code;
  return code === 'ENOENT' || code === 'ENOTDIR';
};

/** How strict readCompanionBeside is for a prop library's companion: never through a link, a regular file only, at most `maxBytes`. */
export interface PlainOnly {
  maxBytes: number;
}

/**
 * The companion beside `design` as the page opens it: its text, null when there is none, or why it couldn't be read.
 * With `plain` (a prop library's companion), a link, anything but a regular file (a FIFO's read could hang) and a file
 * past `plain.maxBytes` can't be read, as placeCompanion never writes through a link.
 */
export async function readCompanionBeside(design: string, plain?: PlainOnly): Promise<{ companionText: string | null; companionUnread?: string }> {
  try {
    if (plain) {
      const st = await lstat(companionPathOf(design));
      if (st.isSymbolicLink()) return { companionText: null, companionUnread: TEXT.props.companionLink };
      if (!st.isFile()) return { companionText: null, companionUnread: TEXT.props.companionNotFile };
      if (st.size > plain.maxBytes) return { companionText: null, companionUnread: TEXT.props.tooBig(basename(companionPathOf(design))) };
    }
    // As read: core's reader leaves out unsaved images unless main trusts the copy (OpenResult.unsavedTrusted, review I6).
    return { companionText: await readFile(companionPathOf(design), 'utf8') };
  } catch (e) {
    const code = (e as { code?: unknown } | null)?.code;
    if (code === 'ENOENT' || code === 'ENOTDIR') return { companionText: null };
    return { companionText: null, companionUnread: reasonOf(e) };
  }
}

/** The companion a design's file opens with, and what the window keeps to save it again. */
export interface CompanionFound {
  /** The design's own bytes, without what is behind them. */
  design: Uint8Array;
  companionText: string | null;
  companionUnread?: string;
  /** The bytes behind the design, to be put back as they are by a save should the page find it can't use the text; null for none. */
  block: Uint8Array | null;
  /** The companion was in the file itself. */
  inside: boolean;
  /** It is the one the PC's copy for this file is of, or takes that copy's place. */
  follows: boolean;
  /** Notes the file should have and hasn't, for the page to ask about. */
  lost?: LostNotes;
}

/**
 * Which companion the design read from `path` opens with: the one behind its bytes; else, of the PC's copy and the file beside
 * the design, the newer one. A copy alone isn't taken: a save outside Drydock dropped what it is of, so the user is asked.
 */
export async function companionFor(path: string, file: Uint8Array, copies: Pick<CompanionCopies, 'find'> | null, plain?: PlainOnly): Promise<CompanionFound> {
  const { design, is, text, block } = splitSoh(file);
  const copy = (await copies?.find(path)) ?? null;
  const found = { design, block: null, inside: false, follows: false, companionText: null };
  if (text !== null) {
    const whole = withPlaces(text, copy?.text ?? null);
    return { ...found, companionText: whole, block, inside: true, follows: copy === null || copy.text === whole };
  }
  if (is === 'newer') return { ...found, companionUnread: TEXT.companion.newer, block, inside: true };
  if (is === 'damaged') return { ...found, lost: { why: 'damaged', text: copy?.text ?? null, savedAt: copy?.savedAt ?? null } };
  const beside = await readCompanionBeside(path, plain);
  if (beside.companionText === null && beside.companionUnread === undefined) {
    return copy === null ? found : { ...found, lost: { why: 'outside', text: copy.text, savedAt: copy.savedAt } };
  }
  const time = await stat(companionPathOf(path)).then((t) => t.mtimeMs, () => 0);
  if (copy !== null && copy.savedAt > time) return { ...found, companionText: copy.text, follows: true };
  // A copy that is older stays, as an earlier one: the file may have been written by a Drydock that knew nothing of the notes inside.
  return { ...found, ...beside, follows: beside.companionText !== null && copy === null };
}
