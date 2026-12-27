// SPDX-License-Identifier: MIT
// Reference pictures on disk, for the References panel: stored in the design's `references` folder, read back for
// the view, and copied beside the design by Save As. The pictures are the user's own files and never go into the
// design or the repo; the companion names each by its path from the design's folder ('references/side.png').
// Reading follows Claude's own rule for that folder (tools/src/files.ts): a plain file
// directly in a `references` folder that is not a link. No Electron here, so it is tested in Node.
import { createHash } from 'node:crypto';
import { link, lstat, mkdir, readdir, readFile, rename, rm, writeFile } from 'node:fs/promises';
import { basename, dirname, join, resolve } from 'node:path';
import { TEXT } from '../shared/text';
import { systemSaid } from './file-guard';

/** The folder the pictures go in, beside the design. */
const REFERENCE_FOLDER = 'references';
/** The largest picture read: 64 MB, as Claude's own reads. */
export const MAX_REFERENCE_BYTES = 64 * 1024 * 1024;
/** A temporary file older than this is left from a write that never finished (the app closed or crashed). */
const STALE_TEMP_MS = 10 * 60 * 1000;
/**
 * The temporary names placeWhole gives: `.<file>.<pid>-<time>.part`, the time in milliseconds. A layer a save replaces is
 * kept under such a name until the save is done (tools/src/layer-files.ts, a few digits after the time) with the date its
 * file had, so a file's age goes by the later of its date and the time in its name.
 */
const TEMP_NAME = /^\..+\.\d+-(\d{1,13})\d*\.part$/;
/** How many `<name> 2.png`, `<name> 3.png`… are tried before giving up. */
const MAX_NUMBERED = 999;

const codeOf = (e: unknown): string => {
  const c = (e as { code?: unknown } | null)?.code;
  return typeof c === 'string' ? c : '';
};
const reasonOf = (e: unknown): string => {
  const said = systemSaid(e);
  if (said !== '') return said;
  const code = codeOf(e);
  if (code !== '') return code;
  const m = (e as { message?: unknown } | null)?.message;
  return typeof m === 'string' && m !== '' ? m : 'unknown error';
};

/** A plain file name for `name`: its last part only, with the characters no system takes in a name made '_'. */
export function plainName(name: string): string {
  const last = name.split(/[\\/]/).pop() ?? '';
  // eslint-disable-next-line no-control-regex
  const clean = last.replace(/[<>:"|?*\u0000-\u001f]/g, '_').replace(/^\.+/, '').trim();
  return clean === '' ? 'picture.png' : clean;
}

/** Whether the folder `name` of `designDir` is there and is a folder of its own: never one reached through a link. */
export async function isPlainFolder(designDir: string, name: string): Promise<boolean> {
  return lstat(join(resolve(designDir), name)).then((s) => s.isDirectory() && !s.isSymbolicLink(), () => false);
}

/** The `references` folder of `designDir` (or the folder `name`, as the textures folder), made if missing; refused when it is a link or not a folder. */
async function folderOf(designDir: string, make: boolean, name: string = REFERENCE_FOLDER): Promise<string> {
  const folder = join(resolve(designDir), name);
  try {
    const s = await lstat(folder);
    if (s.isSymbolicLink() || !s.isDirectory()) throw new Error(TEXT.reference.folderIsLink(folder));
  } catch (e) {
    if (codeOf(e) !== 'ENOENT' || !make) throw e;
    await mkdir(folder, { recursive: true });
  }
  await sweepTemps(folder);
  return folder;
}

/**
 * Removes the temporary files placeWhole left behind when a write never finished. Only its own names, and only those
 * older than ten minutes, so a write still under way in another window is left alone. Best effort: a file that can't
 * be read or removed stays.
 */
async function sweepTemps(folder: string): Promise<void> {
  let names: string[];
  try {
    names = await readdir(folder);
  } catch {
    return;
  }
  const now = Date.now();
  for (const name of names) {
    const made = TEMP_NAME.exec(name)?.[1];
    if (made === undefined) continue;
    try {
      const s = await lstat(join(folder, name));
      if (s.isFile() && now - Math.max(s.mtimeMs, Number(made)) > STALE_TEMP_MS) await rm(join(folder, name), { force: true });
    } catch {
      // left for the next time
    }
  }
}

const sameBytes = (a: Uint8Array, b: Uint8Array): boolean => {
  if (a.length !== b.length) return false;
  const h = (x: Uint8Array): string => createHash('sha256').update(x).digest('hex');
  return h(a) === h(b);
};

/** The codes a drive gives that has no hard links (FAT32 and exFAT sticks, some network shares). */
// Windows gives EISDIR, EPERM or EINVAL there; POSIX ENOTSUP, EOPNOTSUPP, ENOSYS or EXDEV. EEXIST is not among them: it means taken.
const NO_LINKS = new Set(['EPERM', 'ENOTSUP', 'EOPNOTSUPP', 'ENOSYS', 'EISDIR', 'EXDEV', 'EINVAL']);

/**
 * Writes `png` at `path` whole: first under a temporary name in the same folder, then linked into place, so a write
 * that fails part way (a full disk, the app closed) leaves no half picture under the real name; the temporary file is
 * removed on success and on failure. False, writing nothing, when a file is at `path` already: the link refuses an
 * existing name in one step, so it is never written over. On a drive with no hard links the name is checked and the
 * file renamed instead, which leaves a moment between the two.
 */
async function placeWhole(folder: string, path: string, file: string, png: Uint8Array): Promise<boolean> {
  // A leading dot: plainName never gives a stored picture one, so the two never meet.
  const temp = join(folder, `.${file}.${process.pid}-${Date.now()}.part`);
  try {
    await writeFile(temp, png, { flag: 'wx' });
  } catch (e) {
    // Another write's temporary file of this very name is left alone; a part-written one of ours is removed.
    if (codeOf(e) !== 'EEXIST') await rm(temp, { force: true });
    throw e;
  }
  try {
    try {
      await link(temp, path);
      return true;
    } catch (e) {
      if (codeOf(e) === 'EEXIST') return false;
      if (!NO_LINKS.has(codeOf(e))) throw e;
    }
    try {
      await lstat(path);
      return false;
    } catch (e) {
      if (codeOf(e) !== 'ENOENT') throw e;
    }
    await rename(temp, path);
    return true;
  } finally {
    await rm(temp, { force: true });
  }
}

/**
 * Writes a picture into `<designDir>/references/` (or the folder `folderName`: texture-files.ts keeps the texture
 * list's sources in `textures` by this rule), keeping its name, or `<name> 2.png`, `<name> 3.png`… when another file
 * of that name has other bytes; the same bytes reuse the file. Returns the path relative to designDir with '/'.
 */
export async function storeReference(designDir: string, name: string, png: Uint8Array, folderName: string = REFERENCE_FOLDER): Promise<string> {
  return (await storeReferenceFile(designDir, name, png, folderName)).file;
}

/** storeReference, also saying whether it wrote a new file (`created`) or reused one with the same bytes. `skip` passes over a name ('textures/x.png') that isn't to be used. */
export async function storeReferenceFile(designDir: string, name: string, png: Uint8Array, folderName: string = REFERENCE_FOLDER, skip: (file: string) => boolean = () => false): Promise<{ file: string; created: boolean }> {
  const folder = await folderOf(designDir, true, folderName);
  const plain = plainName(name);
  const dot = plain.lastIndexOf('.');
  const stem = dot > 0 ? plain.slice(0, dot) : plain;
  const ext = dot > 0 ? plain.slice(dot) : '';
  for (let n = 1; n <= MAX_NUMBERED; n++) {
    const file = n === 1 ? plain : `${stem} ${n}${ext}`;
    if (skip(`${folderName}/${file}`)) continue;
    const path = join(folder, file);
    let there: Uint8Array | null = null;
    try {
      const s = await lstat(path);
      if (!s.isFile() || s.isSymbolicLink()) continue; // a link or a folder of that name: the next number
      there = new Uint8Array(await readFile(path));
    } catch (e) {
      if (codeOf(e) !== 'ENOENT') throw e;
    }
    if (there !== null) {
      if (sameBytes(there, png)) return { file: `${folderName}/${file}`, created: false };
      continue;
    }
    if (await placeWhole(folder, path, file, png)) return { file: `${folderName}/${file}`, created: true };
    // A file made meanwhile under this name: the next number.
  }
  throw new Error(TEXT.reference.noFreeName(plain));
}

/**
 * Reads `<designDir>/<file>` under the same rule as Claude's: `file` must be `references/<name>`, a plain file directly
 * in a `references` folder that is not a link; refused for a path that leaves it, a link, or a file over 64 MB, each
 * naming the file.
 */
export async function readReference(designDir: string, file: string): Promise<Uint8Array> {
  const parts = typeof file === 'string' ? file.split('/') : [];
  const name = parts[parts.length - 1] ?? String(file);
  if (parts.length !== 2 || parts[0] !== REFERENCE_FOLDER || name === '' || name === '.' || name === '..' || /[\\:]/.test(name)) {
    throw new Error(TEXT.reference.notInFolder(String(file)));
  }
  let folder: string;
  try {
    folder = await folderOf(designDir, false);
  } catch (e) {
    throw new Error(codeOf(e) === 'ENOENT' ? TEXT.reference.missing(file) : TEXT.reference.unreadable(file, reasonOf(e)));
  }
  const path = join(folder, name);
  let size: number;
  try {
    const s = await lstat(path);
    if (s.isSymbolicLink()) throw new Error(TEXT.reference.isLink(file));
    if (!s.isFile()) throw new Error(TEXT.reference.missing(file));
    size = s.size;
  } catch (e) {
    if (e instanceof Error && !codeOf(e)) throw e;
    throw new Error(codeOf(e) === 'ENOENT' ? TEXT.reference.missing(file) : TEXT.reference.unreadable(file, reasonOf(e)));
  }
  if (size > MAX_REFERENCE_BYTES) throw new Error(TEXT.reference.tooBig(file));
  try {
    return new Uint8Array(await readFile(path));
  } catch (e) {
    throw new Error(TEXT.reference.unreadable(file, reasonOf(e)));
  }
}

/** The folder a window's pictures belong to: the design's folder; for an unsaved design the project folder; null with neither. */
export function referenceFolderOf(w: { designPath: string | null; projectRoot: string | null }): string | null {
  if (w.designPath !== null) return dirname(resolve(w.designPath));
  return w.projectRoot === null ? null : resolve(w.projectRoot);
}

/**
 * Save As: copies each file the companion names from the old folder to the new one, by storeReference's rule. A file
 * of that name with the same bytes is reused; one with other bytes is left as it is, and this picture is stored as
 * `<name> 2.png` (or the next free number). Returns the notes for the pictures it couldn't copy, and the files stored
 * under a new name, old path to new.
 */
export async function copyReferences(fromDir: string, toDir: string, files: readonly string[]): Promise<{ notes: string[]; renamed: Record<string, string> }> {
  const notes: string[] = [];
  const renamed: Record<string, string> = {};
  if (resolve(fromDir) === resolve(toDir)) return { notes, renamed };
  for (const file of new Set(files)) {
    try {
      const bytes = await readReference(fromDir, file);
      const stored = await storeReference(toDir, basename(file), bytes);
      if (stored !== file) renamed[file] = stored;
    } catch (e) {
      notes.push(TEXT.reference.notCopied(file, e instanceof Error ? e.message : String(e)));
    }
  }
  return { notes, renamed };
}

/** The files a companion's text names in its references (none for text that can't be read). */
export function referenceFilesOf(companionText: string | null): string[] {
  if (companionText === null) return [];
  try {
    const o = JSON.parse(companionText) as { references?: unknown };
    if (!Array.isArray(o.references)) return [];
    return o.references.map((r) => (r && typeof r === 'object' ? (r as { file?: unknown }).file : undefined)).filter((f): f is string => typeof f === 'string');
  } catch {
    return [];
  }
}

/** The first eight bytes of every PNG file. */
const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

/**
 * The store call's body: refused with the panel's words when the window has nowhere to keep pictures. Main doesn't
 * take the page's word for what it sends: a name that doesn't end in .png, bytes that don't start as a PNG's do, or
 * more than 64 MB are refused before anything is written. `at` is the file's full path, for what Claude is told.
 */
export async function storeReferenceHandler(
  w: { designPath: string | null; projectRoot: string | null },
  name: unknown,
  png: unknown,
): Promise<{ ok: true; file: string; at: string } | { ok: false; reason: string }> {
  if (typeof name !== 'string' || !(png instanceof Uint8Array)) return { ok: false, reason: TEXT.reference.badCall };
  const plain = plainName(name);
  if (!/\.png$/i.test(plain) || png.length < PNG_SIGNATURE.length || PNG_SIGNATURE.some((b, i) => png[i] !== b)) {
    return { ok: false, reason: TEXT.reference.notPng(plain) };
  }
  if (png.length > MAX_REFERENCE_BYTES) return { ok: false, reason: TEXT.reference.tooBigToKeep(plain) };
  const folder = referenceFolderOf(w);
  if (folder === null) return { ok: false, reason: TEXT.reference.needsFolder };
  try {
    const file = await storeReference(folder, name, png);
    return { ok: true, file, at: join(folder, file) };
  } catch (e) {
    return { ok: false, reason: TEXT.reference.notStored(plainName(name), e instanceof Error ? e.message : String(e)) };
  }
}

/** The read call's body: the picture's bytes, or why not, naming the file. */
export async function readReferenceHandler(
  w: { designPath: string | null; projectRoot: string | null },
  file: unknown,
): Promise<{ ok: true; bytes: Uint8Array } | { ok: false; reason: string }> {
  if (typeof file !== 'string') return { ok: false, reason: TEXT.reference.badCall };
  const folder = referenceFolderOf(w);
  if (folder === null) return { ok: false, reason: TEXT.reference.missing(file) };
  try {
    return { ok: true, bytes: await readReference(folder, file) };
  } catch (e) {
    return { ok: false, reason: e instanceof Error ? e.message : String(e) };
  }
}
