// SPDX-License-Identifier: MIT
// Which paths a window may read or write. The renderer asks main for files by path; main answers only for paths the
// window's PathGrants allow: the designs in the project folder, and the files the user picked in a dialog.
import { lstatSync, realpathSync } from 'node:fs';
import { lstat, readdir, realpath, stat } from 'node:fs/promises';
import path from 'node:path';

/**
 * Whether two paths name the same place, judged by `platform`'s rules: resolved with that platform's path module, and
 * ignoring case on Windows. Text only; links are not followed (callers that need that pass real paths).
 */
export function samePath(a: string, b: string, platform: NodeJS.Platform = process.platform): boolean {
  const p = platform === 'win32' ? path.win32 : path.posix;
  const ra = p.resolve(a);
  const rb = p.resolve(b);
  return platform === 'win32' ? ra.toLowerCase() === rb.toLowerCase() : ra === rb;
}

/** A path starting \\?\ or \\.\ (either slash): Windows skips its path clean-up for it, or it names a device. */
const DEVICE_NAMESPACE = /^[\\/]{2}[?.][\\/]/;

/** A path starting with two slashes: a network path (\\host\share, //host/share) or a device path. */
const NETWORK_OR_DEVICE = /^[\\/]{2}/;

/**
 * Whether one part of a Windows path is a device name. Windows goes by the part before the first dot (and before a
 * stream's colon), less trailing spaces, so "nul.SoH" and "aux .SoH" are devices too. The same rule as the Claude
 * tools' file access (packages/tools/src/files.ts).
 */
const deviceName = (part: string): boolean =>
  /^(con|prn|aux|nul|com[0-9¹²³]|lpt[0-9¹²³]|conin\$|conout\$)$/i.test((part.split(/[.:]/)[0] ?? '').replace(/ +$/, ''));

const missing = (e: unknown): boolean => {
  const code = (e as { code?: unknown } | null)?.code;
  return code === 'ENOENT' || code === 'ENOTDIR';
};

/** Whether `p` is `folder` or in its subtree, on the text alone (path.relative ignores case on Windows). */
const within = (folder: string, p: string): boolean => {
  const rel = path.relative(folder, p);
  return rel === '' || (!path.isAbsolute(rel) && rel !== '..' && !rel.startsWith(`..${path.sep}`));
};

/**
 * Where `abs` leads: the nearest part of it that exists, with every link (symbolic link or junction) followed, and the
 * rest of the path after it, so a file not yet made is judged by its folder. Null when that can't be told: a link to a
 * place that doesn't exist, or a system error.
 */
async function realOf(abs: string): Promise<string | null> {
  const rest: string[] = [];
  for (let p = abs; ; ) {
    try {
      await lstat(p);
    } catch (e) {
      if (!missing(e)) return null;
      const up = path.dirname(p);
      if (up === p) return null; // not even the drive exists
      rest.unshift(path.basename(p));
      p = up;
      continue;
    }
    try {
      return path.join(await realpath(p), ...rest);
    } catch {
      return null;
    }
  }
}

/** The project folder's real path, or null when it doesn't exist (a missing project allows nothing in it). */
async function realRoot(root: string): Promise<string | null> {
  try {
    return await realpath(root);
  } catch {
    return null;
  }
}

/** A design's file name: ends .soh in any case. */
const DESIGN = /\.soh$/i;
/** A design's companion file (`<design name>.drydock.json`, spec 2026-11-29), for later work. */
const COMPANION = /^(.+)\.drydock\.json$/i;

/** The parts of `p` below `folder`, or null when it isn't in it. */
const partsBelow = (folder: string, p: string): string[] | null =>
  within(folder, p) ? path.relative(folder, p).split(path.sep).filter((s) => s !== '') : null;

/** Whether a design `<stem>.soh` (any case of the extension; of the stem too on Windows) is in `folder`. */
async function designBeside(folder: string, stem: string, onWindows: boolean): Promise<boolean> {
  let names: string[];
  try {
    names = await readdir(folder);
  } catch {
    return false;
  }
  const want = onWindows ? stem.toLowerCase() : stem;
  return names.some((n) => DESIGN.test(n) && (onWindows ? n.slice(0, -4).toLowerCase() : n.slice(0, -4)) === want);
}

/** realOf, synchronously, for grantFile (which the interface keeps synchronous). */
function realOfSync(abs: string): string | null {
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
 * One window's file access. A path is allowed when it is a file given to grantFile, or, with every link on the way
 * followed, a design in the project folder: a name ending .soh in any case (or a design's `<name>.drydock.json` beside
 * it), in no folder whose name starts with a dot, and a regular file if it exists (not a folder, a FIFO or a device,
 * whose read could hang). So `..`, an absolute path elsewhere and a link out of the folder are refused, and so is a
 * path through a link whose target is missing. The page only ever reads and writes designs; anything else it needs
 * comes through a dialog, which grants the picked file.
 *
 * As in the Claude tools' file access, the path's text is judged first and only a path that could pass is looked up
 * on the disk: a path whose text is outside the project, a network path (\\host\share) and a device path (\\?\, \\.\)
 * are refused with no file-system call unless that exact path was granted, so checking one never makes Windows contact
 * another machine. On Windows a device name (CON, NUL, COM1 and the like) anywhere in the path is refused the same way.
 * Relative paths are refused: main always has absolute ones.
 *
 * Reading and writing follow the same rule. Not covered: the path is checked and then opened by name, so a process
 * that swaps a link in between could escape, and a hard link in the project to a file elsewhere reads as inside.
 */
export class PathGrants {
  private root: string | null = null;
  /** Granted files as resolved (lower-cased on Windows), and where each led when it was granted. */
  private readonly grantedText = new Set<string>();
  private readonly grantedReal = new Set<string>();
  private readonly onWindows = process.platform === 'win32';

  /** The project folder, resolved, or null when the window has none. */
  get project(): string | null {
    return this.root;
  }

  /** Sets or clears the project folder. Granted files stay granted. */
  setProject(root: string | null): void {
    this.root = root === null ? null : path.resolve(root);
  }

  /** Lets this window read and write exactly this file as well, wherever it is (a file the user picked). */
  grantFile(file: string): void {
    if (typeof file !== 'string' || file === '' || !path.isAbsolute(file)) return;
    const abs = path.resolve(file);
    this.grantedText.add(this.key(abs));
    // The user picked this path, so it may be looked up now. If where it leads can't be told, checks refuse it until
    // it can.
    const real = realOfSync(abs);
    if (real !== null) this.grantedReal.add(this.key(real));
  }

  mayRead(file: string): Promise<boolean> {
    return this.allowed(file);
  }

  mayWrite(file: string): Promise<boolean> {
    return this.allowed(file);
  }

  private key(p: string): string {
    return this.onWindows ? p.toLowerCase() : p;
  }

  private async allowed(file: string): Promise<boolean> {
    if (typeof file !== 'string' || file === '' || !path.isAbsolute(file)) return false;
    const abs = path.resolve(file);
    const exact = this.grantedText.has(this.key(abs));
    const root = this.root;
    if (!exact) {
      if (root === null || NETWORK_OR_DEVICE.test(file) || NETWORK_OR_DEVICE.test(abs) || DEVICE_NAMESPACE.test(abs)) {
        return false;
      }
      // The text must be in the project as written or as its real path, before anything is looked up.
      if (!within(root, abs)) {
        const rootReal = await realRoot(root);
        if (rootReal === null || !within(rootReal, abs)) return false;
      }
      if (this.onWindows && abs.split(/[\\/]/).some(deviceName)) return false;
    }
    const real = await realOf(abs);
    if (real === null) return false;
    if (this.grantedReal.has(this.key(real))) return true;
    if (exact && this.key(real) === this.key(abs)) return true;
    if (root === null) return false;
    const rootReal = await realRoot(root);
    if (rootReal === null || !within(rootReal, real)) return false;
    return this.designInProject(abs, real, root, rootReal);
  }

  /** The project rule past the folder check: a design (or its companion), no dot-folder, a regular file if there. */
  private async designInProject(abs: string, real: string, root: string, rootReal: string): Promise<boolean> {
    // As written and as it leads: a link named Ship.SoH to .bashrc, or a link folder to .ssh, is refused either way.
    const partLists = [partsBelow(root, abs), partsBelow(rootReal, abs), partsBelow(rootReal, real)];
    for (const parts of partLists) if (parts?.some((part) => part.startsWith('.'))) return false;
    // Windows reads "name:stream" as a stream of the file called name: not a design, whatever it ends in.
    if (this.onWindows && partsBelow(root, abs)?.some((part) => part.includes(':'))) return false;
    const names = [path.basename(abs), path.basename(real)];
    if (!names.every((n) => DESIGN.test(n) || COMPANION.test(n))) return false;
    try {
      if (!(await stat(real)).isFile()) return false;
    } catch (e) {
      // Not made yet: a new design may be written; a read of it fails on its own with a plain message.
      if (!missing(e)) return false;
    }
    const companion = COMPANION.exec(path.basename(real));
    if (companion && !DESIGN.test(path.basename(real))) {
      return designBeside(path.dirname(real), companion[1]!, this.onWindows);
    }
    return true;
  }
}
