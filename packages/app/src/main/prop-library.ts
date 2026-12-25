// SPDX-License-Identifier: MIT
// The prop library on disk, main's side: the project's library file, library refs (the relative paths a design's
// companion keeps), reading a library for a tab and making a new one. A ref is always relative to the design's folder
// (an untitled design's is its window's project folder), with '/' between names; no absolute path is ever written to a
// companion or sent to the page. A ref is read only when it leads, with every link followed, into one of the folders a
// tab allows (its project, its design's folder tree, a folder picked with Relocate). No Electron here.
//
// Prior art: Blender keeps library paths relative ('//') by default; its Relocate picks a file and rewrites the path,
// and Make Paths Relative turns absolute paths into relative ones.
import { lstatSync, realpathSync } from 'node:fs';
import { readFile, rm, stat, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { randomUUID } from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { furnitureUrl } from '@drydock-soh/core-rs';
import { EMPTY_COMPANION, libraryPathProblem, newDesign, readCompanion, saveDesign, writeCompanion, type Companion } from '@drydock-soh/core/api';
import { libraryFiles, rebaseRefs, refFor, strandedRefs, withCompanion, type FontGiven } from '@drydock-soh/tools';
import { FURNITURE_REF, LIBRARY_FILE, type LibraryRead } from '../shared/ipc';
import { TEXT } from '../shared/text';
import { companionFor } from './companion-files';
import { systemSaid } from './file-guard';
import { inTexturesOf } from './layer-files';

/** The project's library: one per project, beside the project's designs (its name is shared with the page). */
export { LIBRARY_FILE };
export { rebaseRefs, refFor, strandedRefs };
/** The largest library read: 64 MiB, as a kit library. */
export const MAX_LIBRARY_BYTES = 64 * 1024 * 1024;

type Platform = NodeJS.Platform;
const pathsOf = (platform: Platform): path.PlatformPath => (platform === 'win32' ? path.win32 : path.posix);

/** A path starting \\?\ or \\.\ (either slash): Windows skips its path clean-up for it, or it names a device. */
const DEVICE_NAMESPACE = /^[\\/]{2}[?.][\\/]/;
/** Characters Windows refuses in a file name (the rest of its list, : \ /, a ref already can't hold). */
const WINDOWS_BAD = /[<>"|?*]/;
/** A Windows device name: the part before the first dot, less trailing spaces (as grants.ts reads it). */
const deviceName = (name: string): boolean =>
  /^(con|prn|aux|nul|com[0-9¹²³]|lpt[0-9¹²³]|conin\$|conout\$)$/i.test((name.split('.')[0] ?? '').replace(/ +$/, ''));

/** Whether `p` is `folder` or in its subtree, on the text alone (path.win32.relative ignores case). */
function within(paths: path.PlatformPath, folder: string, p: string): boolean {
  const rel = paths.relative(folder, p);
  return rel === '' || (!paths.isAbsolute(rel) && rel !== '..' && !rel.startsWith(`..${paths.sep}`));
}

/** The folder refs are relative to: the design's folder, else the window's project; null with neither. */
export function libraryBase(designPath: string | null, project: string | null, platform: Platform = process.platform): string | null {
  const p = pathsOf(platform);
  if (designPath !== null) return p.dirname(p.resolve(designPath));
  return project === null ? null : p.resolve(project);
}

/**
 * Where ref `ref` from `base` leads, judged on the text alone: 'bad' for anything a companion's ref can't be
 * (libraryPathProblem: absolute, a drive, backslashes, empty names, not ending .SoH; on Windows also a device name, a
 * character Windows refuses, or a name Windows would trim of a trailing dot or space), 'outside' when it leads out of
 * every folder in `allowed` (each with its subtree) and every folder in `only` (its own files alone: Relocate's picks).
 * resolveLibrary adds the disk's part: links followed.
 */
export function libraryPathFrom(
  base: string,
  ref: unknown,
  allowed: readonly string[],
  platform: Platform = process.platform,
  only: readonly string[] = [],
): { path: string } | { problem: 'outside' | 'bad' } {
  if (typeof ref !== 'string' || libraryPathProblem(ref) !== null) return { problem: 'bad' };
  const names = ref.split('/');
  if (platform === 'win32' && names.some((n) => n !== '..' && (deviceName(n) || WINDOWS_BAD.test(n) || /[ .]$/.test(n)))) return { problem: 'bad' };
  const p = pathsOf(platform);
  const abs = p.resolve(base, ...names);
  if (platform === 'win32' && DEVICE_NAMESPACE.test(abs)) return { problem: 'bad' };
  const inside = allowed.some((f) => within(p, p.resolve(f), abs)) || only.some((f) => directlyIn(p, p.resolve(f), abs));
  return inside ? { path: abs } : { problem: 'outside' };
}

/** Whether `p` is a file directly in `folder` (not in a folder below it), on the text alone. */
function directlyIn(paths: path.PlatformPath, folder: string, p: string): boolean {
  return paths.relative(folder, paths.dirname(p)) === '';
}

const missing = (e: unknown): boolean => {
  const code = (e as { code?: unknown } | null)?.code;
  return code === 'ENOENT' || code === 'ENOTDIR';
};

/**
 * Where `abs` leads on disk: the nearest part of it that exists with every link (symbolic link or junction) followed,
 * then the rest of the path, so a file not made yet is judged by its folder. Null when that can't be told (a link to a
 * place that doesn't exist, a system error).
 */
function realOf(abs: string): string | null {
  const rest: string[] = [];
  for (let p = abs; ; ) {
    try {
      lstatSync(p);
    } catch (e) {
      if (!missing(e)) return null;
      const up = path.dirname(p);
      if (up === p) return null;
      rest.unshift(path.basename(p));
      p = up;
      continue;
    }
    try {
      return path.join(realpathSync.native(p), ...rest);
    } catch {
      return null;
    }
  }
}

/**
 * The library ref `ref` names from `base`, if it lies in one of `allowed` (the project, the design's folder tree) or
 * directly in one of `only` (folders picked with Relocate), both as written and with every link on the way followed: a link or junction inside an allowed
 * folder to a folder elsewhere is outside. This system's path rules (case aside on Windows). Not covered: the path is
 * checked and then read by name, so a link swapped in between could escape, as for PathGrants.
 */
export function resolveLibrary(base: string, ref: string, allowed: readonly string[], only: readonly string[] = []): { path: string } | { problem: 'outside' | 'bad' } {
  const realsOf = (list: readonly string[]): string[] => list.map((f) => realOf(path.resolve(f))).filter((f): f is string => f !== null);
  const reals = realsOf(allowed);
  const onlyReals = realsOf(only);
  const text = libraryPathFrom(base, ref, [...allowed, ...reals], process.platform, [...only, ...onlyReals]);
  if ('problem' in text) return text;
  const real = realOf(text.path);
  if (real === null || !(reals.some((f) => within(path, f, real)) || onlyReals.some((f) => directlyIn(path, f, real)))) return { problem: 'outside' };
  return text;
}

/** The library refs' paths in a companion's text (props.libraries), none for text that can't be read. */
export function libraryRefsOf(companionText: string | null): string[] {
  if (companionText === null) return [];
  try {
    const libs = (JSON.parse(companionText) as { props?: { libraries?: unknown } } | null)?.props?.libraries;
    if (libs === null || typeof libs !== 'object') return [];
    return Object.values(libs as Record<string, unknown>)
      .map((r) => (r !== null && typeof r === 'object' ? (r as { path?: unknown }).path : undefined))
      .filter((f): f is string => typeof f === 'string');
  } catch {
    return [];
  }
}

/** Why a read failed, in the system's words. */
const reasonOf = (e: unknown): string => {
  const said = systemSaid(e);
  if (said !== '') return said;
  const code = (e as { code?: unknown } | null)?.code;
  return typeof code === 'string' && code !== '' ? code : String(e);
};

/** A library read from a path: what readLibrary answers, less the ref, plus the library's id. */
export type LibraryAt = { ok: true; bytes: Uint8Array; companionText: string; id: string } | Extract<LibraryRead, { ok: false }>;

/**
 * Reads the library design at `file` and its companion. No file there: `absent` ('none' for the project's library,
 * 'missing' for a ref). A design whose companion has no library key is notLibrary; one whose companion, or its library
 * header, can't be read is unreadable, with core's words (or the system's) in `detail`.
 */
export async function readLibraryAt(file: string, absent: 'none' | 'missing'): Promise<LibraryAt> {
  try {
    const st = await stat(file);
    // Not a regular file (a folder, a FIFO or a device, whose read could hang): it can't be a library.
    if (!st.isFile()) return { ok: false, reason: 'notLibrary' };
    if (st.size > MAX_LIBRARY_BYTES) return { ok: false, reason: 'unreadable', detail: TEXT.props.tooBig(path.basename(file)) };
  } catch (e) {
    if (missing(e)) return { ok: false, reason: absent };
    return { ok: false, reason: 'unreadable', detail: reasonOf(e) };
  }
  let bytes: Uint8Array;
  let text: string;
  try {
    bytes = new Uint8Array(await readFile(file));
  } catch (e) {
    return missing(e) ? { ok: false, reason: absent } : { ok: false, reason: 'unreadable', detail: reasonOf(e) };
  }
  // One beside an older library as a plain file only: never through a link, not a FIFO or device, within the size cap.
  const companion = await companionFor(file, bytes, null, { maxBytes: MAX_LIBRARY_BYTES });
  if (companion.lost) return { ok: false, reason: 'unreadable', detail: TEXT.companion.damagedShort };
  if (companion.companionUnread !== undefined) return { ok: false, reason: 'unreadable', detail: companion.companionUnread };
  if (companion.companionText === null) return { ok: false, reason: 'notLibrary' };
  text = companion.companionText;
  const lib = libraryIdOfCompanion(text);
  if (lib === null) return { ok: false, reason: 'notLibrary' };
  if ('why' in lib) return { ok: false, reason: 'unreadable', detail: lib.why };
  return { ok: true, bytes: companion.design, companionText: text, id: lib.id };
}

/** Drydock's furniture set, read from the copy that ships with Drydock: there with any project folder or none, and never written. */
export async function readFurniture(): Promise<LibraryRead> {
  const r = await readLibraryAt(fileURLToPath(furnitureUrl('Furniture.SoH')), 'missing');
  return r.ok ? { ok: true, ref: FURNITURE_REF, bytes: r.bytes, companionText: r.companionText } : r;
}

/**
 * What the library at `file` keeps beside itself of its sheets: its layers' pictures and its fonts, from plain files directly in its own
 * textures folder. A companion that names any other place gets nothing from there.
 */
export async function librarySheets(file: string, companionText: string): Promise<{ layers: Record<string, Uint8Array>; fonts: FontGiven[] }> {
  const { companion } = readCompanion(companionText);
  return companion.surface === undefined ? { layers: {}, fonts: [] } : libraryFiles(companion as never, companionText, inTexturesOf(path.dirname(path.resolve(file))));
}

/**
 * A companion text's library id; its reason in core's words when the text, or its library header, can't be read; null
 * when it holds no library (a plain design's companion).
 */
export function libraryIdOfCompanion(text: string): { id: string } | { why: string } | null {
  const read = readCompanion(text);
  if (!read.readable) return { why: read.warnings[0] ?? '' };
  const lib = read.companion.library;
  if (lib) return { id: lib.id };
  // A library header of the wrong shape: kept by core, unread. It isn't a plain design.
  if (read.companion.unused?.libraryValue !== undefined) return { why: read.warnings.find((w) => /prop library/i.test(w)) ?? read.warnings[0] ?? '' };
  return null;
}

/**
 * Makes the project's library: `<project>/Props.SoH` (a blank spacecraft design named Props) with a new library
 * id inside, never over a file already there.
 */
export async function createLibraryFiles(project: string): Promise<{ ok: true; path: string } | { ok: false; exists: boolean; why: string }> {
  const file = path.join(project, LIBRARY_FILE);
  const text = writeCompanion({ ...EMPTY_COMPANION, library: { id: randomUUID(), next: 1, props: {} } } as Companion);
  try {
    await writeFile(file, withCompanion(saveDesign(newDesign('spacecraft', 'Props')), text), { flag: 'wx' });
  } catch (e) {
    return { ok: false, exists: (e as { code?: unknown }).code === 'EEXIST', why: reasonOf(e) };
  }
  return { ok: true, path: file };
}
