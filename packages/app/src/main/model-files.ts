// SPDX-License-Identifier: MIT
// File › Import…'s file, read in main: its format from its ending, and its bytes, refused past core's read cap before
// the file is read whole. The page never gets a path to read: main shows the dialog and hands over the bytes.
// File › Export…'s file, written in main: the page sends a suggested name and the bytes, main shows the save dialog and
// writes them where the user chose; the page hears the file's name, never its path.
import { readFile, stat } from 'node:fs/promises';
import { basename } from 'node:path';
import { MAX_FILE_BYTES, type MeshFormat } from '@drydock-soh/core/api';
import { saveReason, TEXT } from '../shared/text';
import { systemSaid, writeFileAtomic, type SaveError } from './file-guard';

/** The largest model file read: core's import cap (MAX_FILE_BYTES, 64 MiB), so a file core would refuse is never sent. */
export const MAX_MODEL_BYTES: number = MAX_FILE_BYTES;

/** The endings the import reads, for the open dialog's filter. */
export const MODEL_EXTENSIONS: readonly string[] = Object.freeze(['obj', 'gltf', 'glb', 'stl']);

/** A model file's format by its ending (.obj, .stl, .gltf, .glb, any case), or null for any other. */
export function modelFormatOf(name: string): MeshFormat | null {
  const ext = /\.([^./\\]+)$/.exec(name)?.[1]?.toLowerCase() ?? '';
  return (MODEL_EXTENSIONS as readonly string[]).includes(ext) ? (ext as MeshFormat) : null;
}

/** What reading a picked model file gives: its name, format and bytes, or the reason in the user's words. */
export type ModelFile = { ok: true; name: string; format: MeshFormat; bytes: Uint8Array } | { ok: false; reason: string };

/**
 * Reads the model file at `path`: refused, unread, for an ending the import doesn't read, and past MAX_MODEL_BYTES
 * by its size on disk; `read` (readFile) only runs for a file within the cap.
 */
export async function readModelFile(path: string, read: (p: string) => Promise<Uint8Array> = readFile): Promise<ModelFile> {
  const name = basename(path);
  const format = modelFormatOf(name);
  if (format === null) return { ok: false, reason: TEXT.importer.notModel(name) };
  try {
    const size = (await stat(path)).size;
    if (size > MAX_MODEL_BYTES) return { ok: false, reason: TEXT.importer.tooBig(size) };
    const data = await read(path);
    return { ok: true, name, format, bytes: new Uint8Array(data) };
  } catch (e) {
    // The system's words without the path, or its code: never the folder the file is in.
    const code = (e as { code?: unknown } | null)?.code;
    return { ok: false, reason: TEXT.importer.unreadable(name, systemSaid(e) || (typeof code === 'string' ? code : '')) };
  }
}

/** The formats File › Export… writes. */
export type ExportFormat = 'obj' | 'glb';

/** An export file's format by its ending (.obj or .glb, any case), or null for any other. */
export function exportFormatOf(name: string): ExportFormat | null {
  const ext = /\.([^./\\]+)$/.exec(name)?.[1]?.toLowerCase() ?? '';
  return ext === 'obj' || ext === 'glb' ? ext : null;
}

/** Characters Windows doesn't allow in a file name, and control characters. */
// eslint-disable-next-line no-control-regex
const BAD_NAME = /[<>:"/\\|?*\u0000-\u001f]/g;

/**
 * The save dialog's file name from what the page suggests: no folders, no characters Windows refuses, at most 200
 * characters, "Untitled" when nothing is left; null when the name doesn't end in .obj or .glb.
 */
export function exportName(suggested: unknown): { name: string; format: ExportFormat } | null {
  const last = lastName(suggested);
  const format = exportFormatOf(last);
  if (format === null) return null;
  return { name: `${stemOf(last, format)}.${format}`, format };
}

/** The part of `suggested` after its last slash, or '' when it isn't text. */
function lastName(suggested: unknown): string {
  const raw = typeof suggested === 'string' ? suggested : '';
  return raw.split(/[\\/]/).pop() ?? '';
}

/** `last` without its `.ending`, with the characters Windows refuses taken out, at most 200 long; "Untitled" when nothing is left. */
function stemOf(last: string, ending: string): string {
  const stem = last.slice(0, -(ending.length + 1)).replace(BAD_NAME, '').trim().slice(0, 200);
  return stem === '' || /^\.+$/.test(stem) ? 'Untitled' : stem;
}

/**
 * The most bytes a saved view image holds: 8192 x 8192 pixels at 4 bytes each, 256 MiB. A PNG is never larger than its
 * raw pixels by much, and no view the window can draw is wider or taller than 8192 device pixels (a 4K screen at the
 * pixel ratio of 2 the viewport allows is 7680 x 4320). Anything bigger is not a view image.
 */
export const MAX_IMAGE_BYTES = 8192 * 8192 * 4;

/** Whether `b` is a PNG within MAX_IMAGE_BYTES: it starts with the 8-byte PNG signature. */
export function isViewPng(b: Uint8Array): boolean {
  const sig = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
  return b.length > sig.length && b.length <= MAX_IMAGE_BYTES && sig.every((v, i) => b[i] === v);
}

/** The save dialog's file name for View › Save View as Image: as exportName, for a name ending in .png; else null. */
export function imageName(suggested: unknown): string | null {
  const last = lastName(suggested);
  return /\.png$/i.test(last) ? `${stemOf(last, 'png')}.png` : null;
}

/**
 * The save dialog's answer with the format's ending: kept as it is when it ends in it (any case); refused (null) when it
 * ends in another model ending (.obj, .glb, .gltf, .stl); otherwise the ending is added (`added` true), after any
 * trailing dots, as a Linux save dialog can give a typed name back without the filter's ending ("Ship", "Ship.v2").
 */
export function completeExportPath(chosen: string, format: ExportFormat | 'png'): { path: string; added: boolean } | null {
  const name = basename(chosen).toLowerCase();
  if (name.endsWith(`.${format}`)) return { path: chosen, added: false };
  if (modelFormatOf(name) !== null) return null;
  return { path: `${chosen.replace(/\.+$/, '')}.${format}`, added: true };
}

/** What writing an export gives: the file's name, or the reason in the user's words. */
export type ExportWritten = { ok: true; name: string } | { ok: false; reason: string };

/**
 * Writes an export's bytes to `path` (the save dialog's answer) with writeFileAtomic, so a file there is replaced
 * whole or not at all. A failure is worded as a save's is (saveReason), with the file's name and never its folder
 * but where saveReason names the folder itself.
 */
export async function writeExport(
  path: string,
  bytes: Uint8Array,
  platform: NodeJS.Platform,
  write: (p: string, b: Uint8Array) => Promise<void> = writeFileAtomic,
): Promise<ExportWritten> {
  const name = basename(path);
  try {
    await write(path, bytes);
    return { ok: true, name };
  } catch (e) {
    const err = (e ?? {}) as SaveError;
    const code = (e as { code?: unknown } | null)?.code;
    const why = saveReason(
      {
        ...(err.failure === undefined ? {} : { failure: err.failure }),
        code: typeof code === 'string' ? code : '',
        ...(err.folder === undefined ? {} : { folder: err.folder }),
        said: systemSaid(e),
      },
      platform,
    );
    return { ok: false, reason: TEXT.exporter.failed(name, why) };
  }
}
