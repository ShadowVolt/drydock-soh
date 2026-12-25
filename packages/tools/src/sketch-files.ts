// SPDX-License-Identifier: MIT
// A Sketch part's image, read for a viewer: the game's designer reads the path the part stores, on the designer's own
// computer, with QImage each time it builds the part's texture (OpenShoresMain@ae5f268
// src/lib/data/designs/auscparts.cpp:21417-21421). Drydock reads it only through a FileAccess (the project folder, the
// files the user allowed, an allowed design's references folder), whose check refuses a path outside, a network share
// or a device path on its text before the disk is touched, and never a file larger than SKETCH_LIMIT_BYTES. A design
// brought from another computer stores a path that isn't there: the same file name is then tried in the design's own
// references folder.
import { basename, dirname, join } from 'node:path';
import { FileRefused, type FileAccess } from './files';

/** The largest Sketch image read: 64 MiB, judged from the file's size before any of it is read. */
export const SKETCH_LIMIT_BYTES = 64 * 1024 * 1024;

/** Why a Sketch's image wasn't read: outside what may be read, not there, or larger than SKETCH_LIMIT_BYTES. */
export type SketchMiss = 'refused' | 'missing' | 'tooLarge';

/** The last part of a stored path, with either slash as the separator (a design made on Windows read elsewhere too). */
export const storedFileName = (path: string): string => path.split(/[\\/]/).filter((x) => x !== '').at(-1) ?? '';

/**
 * The bytes of the image a Sketch stores the path of, read through `files`: the stored path first, then, when that
 * fails for any reason, the same file name in the references folder beside `designPath` (when there is one). A miss
 * says why the stored path failed; a FileRefused is the only error taken as a miss, any other is thrown.
 */
export async function readSketch(files: FileAccess, stored: string, designPath: string | null): Promise<{ ok: true; bytes: Uint8Array } | { ok: false; why: SketchMiss }> {
  // A stored path is a Windows path (the game is Windows): two slashes of either kind at its start name a network share
  // (\\host\share) or a device (\\?\, \\.\). Refused on its text on every platform, never handed to the file access,
  // where a POSIX path module would take it as a relative name. The same name may still be in the references folder.
  const remote = /^[\\/]{2}/.test(stored);
  const why = (e: unknown): SketchMiss => {
    if (!(e instanceof FileRefused)) throw e;
    return e.tooLarge ? 'tooLarge' : e.missing ? 'missing' : 'refused';
  };
  let first: SketchMiss = 'refused';
  if (!remote) {
    try {
      return { ok: true, bytes: await files.read(stored, { maxBytes: SKETCH_LIMIT_BYTES }) };
    } catch (e) {
      first = why(e);
    }
  }
  const name = storedFileName(stored);
  if (designPath === null || name === '' || name === '.' || name === '..') return { ok: false, why: first };
  const there = join(dirname(designPath), 'references', basename(name));
  try {
    return { ok: true, bytes: await files.read(there, { maxBytes: SKETCH_LIMIT_BYTES }) };
  } catch (e) {
    const second = why(e);
    // A copy found by name but too large says so; otherwise the stored path's reason stands.
    return { ok: false, why: second === 'tooLarge' ? second : first };
  }
}
