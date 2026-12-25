// SPDX-License-Identifier: MIT
// Which tab has which file open, so opening a file that is already open shows its tab instead of opening it twice.
// No Electron here: main.ts makes the tabs and tells the registry. Which window was used last is the tab model's
// (tabs.ts).
import { realpathSync } from 'node:fs';
import { TEXT } from '../shared/text';
import { samePath } from './grants';
import type { TabId } from './tabs';

/** Where a path leads with links followed, or the path itself when it can't be looked up (not saved yet, say). */
function real(p: string): string {
  try {
    return realpathSync.native(p);
  } catch {
    return p;
  }
}

/**
 * The open tabs by id, each with the path of its design (null before the first open or save), and the file each is
 * opening, if any (claimed before the read, so two tabs can't open one file at once). Paths are compared by samePath
 * with the registry's platform rules after following links, so another spelling of the same file (a different case on
 * Windows, `..`, a link to it) finds the tab.
 */
export class WindowRegistry {
  private readonly paths = new Map<TabId, string | null>();
  private readonly claims = new Map<TabId, string>();

  constructor(private readonly platform: NodeJS.Platform = process.platform) {}

  add(id: TabId, path: string | null): void {
    this.paths.set(id, path);
  }

  setPath(id: TabId, path: string | null): void {
    if (this.paths.has(id)) this.paths.set(id, path);
  }

  /** The path of tab `id`'s design, or null (none yet, or no such tab). */
  pathOf(id: TabId): string | null {
    return this.paths.get(id) ?? null;
  }

  /** Marks `path` as the file tab `id` is opening; findByPath finds it there until release or setPath. */
  claim(id: TabId, path: string): void {
    if (this.paths.has(id)) this.claims.set(id, path);
  }

  /** Drops tab `id`'s claim (the open failed, or the page refused the file). */
  release(id: TabId): void {
    this.claims.delete(id);
  }

  remove(id: TabId): void {
    this.paths.delete(id);
    this.claims.delete(id);
  }

  /** The ids of every tab, in the order they were added. */
  ids(): TabId[] {
    return [...this.paths.keys()];
  }

  /** The tab with this file open or being opened, or null. */
  findByPath(path: string): TabId | null {
    const want = real(path);
    const same = (p: string): boolean => samePath(want, real(p), this.platform) || samePath(path, p, this.platform);
    for (const [id, p] of this.paths) if (p !== null && same(p)) return id;
    for (const [id, p] of this.claims) if (same(p)) return id;
    return null;
  }
}

/** A window's title: the design's name, a dot when it has unsaved changes, then the app's name. */
export function windowTitle(name: string, dirty: boolean): string {
  return `${name}${dirty ? ' •' : ''} — ${TEXT.app.name}`;
}
