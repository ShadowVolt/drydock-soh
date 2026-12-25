// SPDX-License-Identifier: MIT
// The recent design files the empty pane lists (Settings.recentFiles): newest first, each file once, at most the
// recent count. No Electron here, so the rules are tested alone. Main records a path where it tells the document
// worker the design's path (an accepted open, a save to a new path) and opens only a path this list holds.
// Prior art: VS Code's and Blender's recent files (most recent first, one entry a file, a missing file left out).
import path from 'node:path';
import type { RecentFile } from '../shared/tab-strip';
import { samePath } from './grants';

/** `list` with `path` first, once (compared as the system compares paths), trimmed to `count`. */
export function noteRecent(list: readonly string[], path: string, count: number, platform: NodeJS.Platform): string[] {
  const out: string[] = [path];
  for (const p of list) {
    if (out.length === count) break;
    if (!out.some((q) => samePath(p, q, platform))) out.push(p);
  }
  return out;
}

/**
 * `folder` (or a file's path) with the home folder shown as ~ (the pane, the tooltips and their screenshots then never
 * name the account folder); another folder, or one that only starts with the home folder's text, stays as it is.
 * Windows ignores case.
 */
export function shownFolder(folder: string, home: string | null, platform: NodeJS.Platform): string {
  if (home === null || home === '') return folder;
  const p = platform === 'win32' ? path.win32 : path.posix;
  const fold = (t: string): string => (platform === 'win32' ? t.toLowerCase() : t);
  const root = p.resolve(home);
  const at = p.resolve(folder);
  if (fold(at) === fold(root)) return '~';
  const prefix = root.endsWith(p.sep) ? root : root + p.sep;
  return fold(at).startsWith(fold(prefix)) ? `~${p.sep}${at.slice(prefix.length)}` : folder;
}

/** The pane's entry for a file: its name without .SoH, its full path (to open by), its folder (shown dimmed) and its tooltip. */
function entryOf(file: string, home: string | null, platform: NodeJS.Platform): RecentFile {
  // Split by the paths' own system, so a Windows path reads the same on any host.
  const p = platform === 'win32' ? path.win32 : path.posix;
  const base = p.basename(file);
  const name = p.extname(base).toLowerCase() === '.soh' ? base.slice(0, -'.soh'.length) : base;
  return { name, path: file, folder: shownFolder(p.dirname(file), home, platform), tip: shownFolder(file, home, platform) };
}

/**
 * The entries as the pane shows them, and the list to keep (what `exists` refuses dropped, the order kept). The folder
 * and the tooltip show `home` as ~ (judged by `platform`'s rules).
 */
export function recentShown(
  list: readonly string[],
  exists: (p: string) => boolean,
  home: string | null = null,
  platform: NodeJS.Platform = process.platform,
): { shown: RecentFile[]; keep: string[] } {
  const keep = list.filter(exists);
  return { shown: keep.map((f) => entryOf(f, home, platform)), keep };
}
