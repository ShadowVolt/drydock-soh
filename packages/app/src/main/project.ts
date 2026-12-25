// SPDX-License-Identifier: MIT
// The project folder: the designs in it, and the recovery copies of designs never saved, for the project list.
import { lstat, opendir, readdir } from 'node:fs/promises';
import { join } from 'node:path';
import { isRecoveryName, isUnsavedRecoveryName } from './recovery';

/** How far down the list looks: the root's own entries are level 1. */
const MAX_LEVELS = 6;
/** How many entries (files and folders, designs or not) the list looks at before it stops. */
const MAX_ENTRIES = 2000;

interface EntryKind {
  isFile(): boolean;
  isDirectory(): boolean;
  isSymbolicLink(): boolean;
}

/** The parts of node:fs/promises the list uses; tests pass their own. */
export interface ListFs {
  opendir(dir: string): Promise<AsyncIterable<EntryKind & { name: string }>>;
  lstat(path: string): Promise<EntryKind>;
}

const nodeListFs: ListFs = { opendir, lstat };

/**
 * The designs under `root`: every file ending .soh in any case, as a path from the root with `/`, sorted ignoring case
 * and accents. The search goes level by level, at most six levels down, and stops after looking at 2000 entries, so a
 * huge folder picked by mistake can't stall the app. It skips folders and designs whose names start with a dot, and node_modules,
 * and doesn't follow links (symbolic links and junctions are neither listed nor entered). A folder that can't be read
 * is skipped; a missing root lists nothing. Recovery copies (`*.recovery.SoH`) are not designs and are left out.
 *
 * On Windows the folder listing (libuv) calls every entry with a reparse point a link, and OneDrive's cloud files and
 * folders have one. For those entries lstat, which calls only symbolic links and junctions links, decides: a file or
 * folder by lstat is listed or entered like any other, and a real link or junction is still left alone.
 */
export async function listDesigns(
  root: string,
  fs: ListFs = nodeListFs,
  platform: NodeJS.Platform = process.platform,
): Promise<string[]> {
  const designs: string[] = [];
  let seen = 0;
  let level: { dir: string; rel: string }[] = [{ dir: root, rel: '' }];
  for (let depth = 1; depth <= MAX_LEVELS && level.length > 0 && seen < MAX_ENTRIES; depth++) {
    const next: { dir: string; rel: string }[] = [];
    for (const { dir, rel } of level) {
      if (seen >= MAX_ENTRIES) break;
      let handle;
      try {
        handle = await fs.opendir(dir);
      } catch {
        continue;
      }
      try {
        for await (const entry of handle) {
          if (++seen > MAX_ENTRIES) break;
          const relPath = rel === '' ? entry.name : `${rel}/${entry.name}`;
          // Dirent's isFile and isDirectory are false for a link, so links are never listed or entered.
          let kind: EntryKind = entry;
          if (platform === 'win32' && entry.isSymbolicLink()) {
            try {
              kind = await fs.lstat(join(dir, entry.name));
            } catch {
              continue;
            }
          }
          // A design whose name starts with a dot isn't listed: the page may not open it (grants.ts).
          if (kind.isFile() && /\.soh$/i.test(entry.name)) {
            if (!entry.name.startsWith('.') && !isRecoveryName(entry.name)) designs.push(relPath);
          }
          else if (kind.isDirectory() && !entry.name.startsWith('.') && entry.name !== 'node_modules') {
            next.push({ dir: join(dir, entry.name), rel: relPath });
          }
        }
      } catch {
        // A folder that fails part-way keeps what was read from it.
      }
      // Breaking out of `for await` closes the handle; a finished loop closes it too.
    }
    level = next;
  }
  return designs.sort((a, b) => a.localeCompare(b, undefined, { sensitivity: 'base' }));
}

/**
 * The project folder's own copies of designs never saved (`* (unsaved*).recovery.SoH`, any case), by file name, sorted
 * as listDesigns sorts. Only the root's own files: that is where an unsaved design's copy is written. A folder that
 * can't be read lists nothing.
 */
export async function listRecovered(root: string): Promise<string[]> {
  try {
    const entries = await readdir(root, { withFileTypes: true });
    return entries
      .filter((e) => e.isFile() && isUnsavedRecoveryName(e.name))
      .map((e) => e.name)
      .sort((a, b) => a.localeCompare(b, undefined, { sensitivity: 'base' }));
  } catch {
    return [];
  }
}
