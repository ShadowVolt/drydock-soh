// SPDX-License-Identifier: MIT
// Prop library refs over a save to another folder: a ref is a path from the design's folder, with '/' between names, so a
// design that moves takes other ones. Paths alone, no file is read: the app's main process and save_design both use it.
import path from 'node:path';
import { libraryPathProblem } from '@drydock-soh/core/api';

type Platform = NodeJS.Platform;
const pathsOf = (platform: Platform): path.PlatformPath => (platform === 'win32' ? path.win32 : path.posix);

/**
 * `libraryPath` as a ref from `base`: '/' between names, '..' allowed. Null when no ref reaches it: on another drive or
 * share, the base itself, or a file name a ref can't hold (libraryPathProblem).
 */
export function refFor(base: string, libraryPath: string, platform: Platform = process.platform): string | null {
  const p = pathsOf(platform);
  const rel = p.relative(p.resolve(base), p.resolve(libraryPath));
  if (rel === '' || p.isAbsolute(rel)) return null;
  const ref = rel.split(p.sep).join('/');
  return libraryPathProblem(ref) === null ? ref : null;
}

/** Each ref rebased from `from` to `to`: old to new, only those that change and can be kept (a ref to another drive can't). */
export function rebaseRefs(from: string, to: string, refs: readonly string[], platform: Platform = process.platform): Record<string, string> {
  const p = pathsOf(platform);
  const out: Record<string, string> = {};
  for (const ref of new Set(refs)) {
    if (libraryPathProblem(ref) !== null) continue;
    const moved = refFor(to, p.resolve(from, ...ref.split('/')), platform);
    if (moved !== null && moved !== ref) out[ref] = moved;
  }
  return out;
}

/** The refs, each once, that no ref from `to` reaches once rebased from `from` (another drive, a folder name a ref can't hold). */
export function strandedRefs(from: string, to: string, refs: readonly string[], platform: Platform = process.platform): string[] {
  const p = pathsOf(platform);
  return [...new Set(refs)].filter((ref) => libraryPathProblem(ref) === null && refFor(to, p.resolve(from, ...ref.split('/')), platform) === null);
}
