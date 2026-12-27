// SPDX-License-Identifier: MIT
// File access for the tools. A tool takes a path; the host's FileAccess turns it into bytes for the core, which never
// sees a path. The MCP host gives its tools rootedFiles(projectFolder), with allow() for each file the user names in
// the conversation (spec 2026-12-02-claude-tools-v2-design.md §3, "File access").
import { lstatSync, realpathSync, statSync } from 'node:fs';
import { link, lstat, mkdir, readFile, rename, rm, stat, writeFile } from 'node:fs/promises';
import { basename, dirname, isAbsolute, join, normalize, relative, resolve, sep } from 'node:path';
import { companionPathOf } from '@drydock-soh/core/api';
import { replaceWhole, storeLayers, type LayersStored, type LayerWrite, type StoreLayersOptions } from './layer-files';

/** How the tools read and write files: by path, through the host. */
export interface FileAccess {
  /**
   * The file's bytes. Rejects when the path is not one this access allows, or the file can't be read; with
   * `o.maxBytes`, also when the file is larger than that (FileRefused with `tooLarge`), judged from its size on disk
   * before any of it is read.
   */
  read(path: string, o?: { readonly maxBytes?: number }): Promise<Uint8Array>;
  /** The full path `read` reads `path` at, by the same rule; rejects where the path is refused or, with two folders to look in, neither has it. Left out, a host's paths are its own. */
  locate?(path: string): Promise<string>;
  /** The full path a relative `path` stands for, as `write` takes it: the text alone, with no permission judged. Refused where there is no folder to take it from. Left out, a host's paths are its own. */
  full?(path: string): string;
  /**
   * Writes the file, making its folder if needed. Rejects when the path is not one this access allows. With `o.whole`,
   * through a temporary file renamed over it, so the file is the old one or the new one and never part of either.
   */
  write(path: string, bytes: Uint8Array, o?: { readonly whole?: boolean }): Promise<void>;
  /**
   * Stores a design's paint layers in the textures folder of `dir`, the design's folder, by layer-files.ts' rule for
   * what may be replaced; every path is checked as write's is. A layer that can't be written is in the answer.
   */
  storeLayers(dir: string, layers: readonly LayerWrite[], o: Omit<StoreLayersOptions, 'check'>): Promise<LayersStored>;
  /**
   * Writes a new file whole, making its folder if needed: first under a temporary name beside it, then linked into
   * place, so a write that fails part way leaves no file. False, writing nothing, when a file is at the path already;
   * it is never written over. Rejects where write would.
   */
  writeNew(path: string, bytes: Uint8Array): Promise<boolean>;
  /**
   * Renames a companion file from before companions were kept inside the design to '<name>.old', or the next free number
   * after it, so nobody edits it by mistake; answers its path then, or null when there was none. Rejects where write would.
   * Left out, such files stay as they are.
   */
  setAside?(path: string): Promise<string | null>;
  /**
   * Lets read and write reach exactly this file as well (a file the user named), wherever it is. For a design (a path
   * ending in .SoH, any case) its companion file from before companions were kept inside (companionPathOf the path) goes
   * with it, unless that companion is a link; and the files directly in its `references` and `textures` folders (the
   * reference pictures, the texture list's source images) may be read, never written, when that folder and the file are
   * plain (not links) and in the design's own folder (a subfolder, a link or a path out of it is refused). check() is the write check, so it refuses them. Nothing else beside it.
   */
  allow(path: string): void;
  /**
   * Throws the refusal read or write would give for this path's place, and reads and writes nothing: a tool checks the
   * paths it will write before it changes the design. A write can still fail for the disk's own reasons.
   */
  check(path: string): void;
  /**
   * Whether the two paths lead to the same file: each resolved, with every link on the way followed where the file or
   * a folder above it exists, and compared as the platform compares names (ignoring case on Windows). A path that read
   * or write would refuse is compared by its resolved text alone, so nothing outside the allowed places is looked up.
   */
  sameFile(a: string, b: string): boolean;
}

/** The codes a drive gives that has no hard links (FAT32 and exFAT sticks, some network shares). */
// Windows gives EISDIR, EPERM or EINVAL there; POSIX ENOTSUP, EOPNOTSUPP, ENOSYS or EXDEV. EEXIST is not among them: it means taken.
const NO_LINKS = new Set(['EPERM', 'ENOTSUP', 'EOPNOTSUPP', 'ENOSYS', 'EISDIR', 'EXDEV', 'EINVAL']);
const errCode = (e: unknown): string => {
  const c = (e as { code?: unknown } | null)?.code;
  return typeof c === 'string' ? c : '';
};

/**
 * Writes `bytes` at `abs` whole, as the app's references.ts placeWhole does: under a temporary name in the same folder,
 * then linked into place (a link refuses an existing name in one step); the temporary file is removed either way. False
 * when a file is at `abs` already. On a drive with no hard links the name is checked and the file renamed instead.
 */
export async function placeWhole(abs: string, bytes: Uint8Array): Promise<boolean> {
  const temp = join(dirname(abs), `.${basename(abs)}.${process.pid}-${Date.now()}.part`);
  try {
    await writeFile(temp, bytes, { flag: 'wx' });
  } catch (e) {
    // Another write's temporary file of this very name is left alone; a part-written one of ours is removed.
    if (errCode(e) !== 'EEXIST') await rm(temp, { force: true });
    throw e;
  }
  try {
    try {
      await link(temp, abs);
      return true;
    } catch (e) {
      if (errCode(e) === 'EEXIST') return false;
      if (!NO_LINKS.has(errCode(e))) throw e;
    }
    try {
      await lstat(abs);
      return false;
    } catch (e) {
      if (errCode(e) !== 'ENOENT') throw e;
    }
    await rename(temp, abs);
    return true;
  } finally {
    await rm(temp, { force: true });
  }
}

/** FileAccess.setAside at a path that was checked. */
export async function setAside(abs: string): Promise<string | null> {
  for (let n = 1; ; n++) {
    const to = `${abs}.old${n === 1 ? '' : n}`;
    if (await lstat(to).then(() => true, (e: unknown) => !missing(e))) {
      if (n < 1000) continue;
      throw new Error(`there are ${n} old copies of it already`);
    }
    try {
      await rename(abs, to);
      return to;
    } catch (e) {
      if (missing(e)) return null;
      throw e;
    }
  }
}

/** The folders beside an allowed design whose files may be read, never written: its reference pictures and its textures' sources. */
const READ_ONLY_FOLDERS = ['references', 'textures'] as const;

/** A path refused by rootedFiles, or a path argument that isn't one. */
export class FileRefused extends Error {
  override name = 'FileRefused';
  /** True when the path was allowed and there is no file at it: a read of a file that isn't there. */
  readonly missing: boolean;
  /** True when the path was allowed and the file is larger than the read's maxBytes. */
  readonly tooLarge: boolean;
  constructor(message: string, options: { missing?: boolean; tooLarge?: boolean } = {}) {
    super(message);
    this.missing = options.missing === true;
    this.tooLarge = options.tooLarge === true;
  }
}

const missing = (e: unknown): boolean => {
  const code = (e as { code?: unknown } | null)?.code;
  return code === 'ENOENT' || code === 'ENOTDIR';
};

const codeOf = (e: unknown): string => String((e as { code?: unknown } | null)?.code ?? 'unknown error');

/** A resolved path starting \\?\ or \\.\ (either slash): Windows skips its path clean-up for it, or it names a device. */
const DEVICE_NAMESPACE = /^[\\/]{2}[?.][\\/]/;

/**
 * Whether `path`, as written or once resolved, starts with two slashes: a network path (\\host\share, //host/share) or
 * a device path (\\?\, \\.\). Looking one up can make Windows contact another machine. Text only; no file-system call.
 */
export const networkOrDevicePath = (path: string): boolean => /^[\\/]{2}/.test(path) || /^[\\/]{2}/.test(resolve(path));

/**
 * Whether one part of a Windows path is a device name. Windows goes by the part before the first dot (and before a
 * stream's colon), less trailing spaces, so "nul.SoH" and "aux .SoH" are devices too.
 */
export const deviceName = (part: string): boolean =>
  /^(con|prn|aux|nul|com[0-9¹²³]|lpt[0-9¹²³]|conin\$|conout\$)$/i.test((part.split(/[.:]/)[0] ?? '').replace(/ +$/, ''));

/**
 * File access inside `root` (a folder that must exist): a relative path is taken from the open design's folder (`beside`;
 * open_design and save_design make theirs full from the root before they ask here) when that lies in the root, else from the root; one that already starts with the design folder's path from the root
 * is taken from the root, so the folder isn't doubled. A path is allowed
 * when it is in the root's subtree, or is one of the files given to allow(), both judged by where it leads once every
 * link (symbolic link or junction) on the way is followed. So `..`, an absolute path elsewhere and a link out of the
 * root are refused with a message that names the root (and, when the host gives `outsideHint`, how the user can allow a file). A path through a link whose target is missing is refused too,
 * since where it would lead can't be known. A relative path is resolved before it is used, and that resolved path is
 * the one checked and the one read or written.
 *
 * The path's text is judged first, and only a path that could pass is looked up on the disk. A path whose text is
 * outside the root, or that starts with \\?\ or \\.\, is refused without any file-system call unless it was given to
 * allow() exactly. So a network path such as \\host\share\x.SoH never makes Windows contact that host (and offer the
 * user's credentials), and nothing outside the root is probed. On Windows a device name (CON, NUL, COM1 and the like)
 * anywhere in the path is refused the same way. A system error on a path that passed comes back as a refusal.
 *
 * Not covered: the path is checked and then opened by name, so a second process that swaps a link in between could
 * escape, and a hard link inside the root to a file elsewhere reads as an inside file. Both need someone to make links
 * in the root, and the tools give the model no way to. A symbolic link already in the root that points at a network
 * path is followed when a path through it is checked.
 *
 * A file to read that isn't where the rule puts it is looked for in the root, and then beside a design that is outside
 * the root, each only when the path it makes is allowed by the rule above: nothing more can be reached.
 *
 * With `root` null (a host window with no project folder) only the files given to allow() pass, a relative path is
 * refused since there is no folder to take it from, and no refusal names a folder: each ends with `outsideHint`.
 */
export function rootedFiles(root: string | null, options: { outsideHint?: string; beside?: () => string | null } = {}): FileAccess {
  const rootPath = root === null ? null : resolve(root);
  let rootReal: string | null = null;
  if (rootPath !== null) {
    try {
      rootReal = realpathSync.native(rootPath);
    } catch {
      throw new FileRefused(`the project folder ${rootPath} doesn't exist or can't be read`);
    }
    try {
      if (!statSync(rootReal).isDirectory()) throw new FileRefused(`${rootPath} is a file, not a folder`);
    } catch (e) {
      if (e instanceof FileRefused) throw e;
      throw new FileRefused(`the project folder ${rootPath} doesn't exist or can't be read`);
    }
  }
  const hint = options.outsideHint ? ` ${options.outsideHint}` : '';
  const onWindows = process.platform === 'win32';
  // Windows file names are case-insensitive; elsewhere they aren't.
  const key = (p: string): string => (onWindows ? p.toLowerCase() : p);
  /** The paths given to allow(): as written (resolved), and where each leads. */
  const allowedText = new Set<string>();
  const allowedReal = new Set<string>();

  /** Whether `p` is `folder` or in its subtree, on the text alone (relative() ignores case on Windows). */
  const within = (folder: string | null, p: string): boolean => {
    if (folder === null) return false;
    const rel = relative(folder, p);
    return rel === '' || (!isAbsolute(rel) && rel !== '..' && !rel.startsWith(`..${sep}`));
  };
  /**
   * The open design's folder when it is in the root, by its text and by where it leads, with its path from the root;
   * else null. Only a folder whose text is in the root is looked up on the disk.
   */
  const designPlace = (): { folder: string; fromRoot: string } | null => {
    const beside = options.beside?.() ?? null;
    if (rootPath === null || beside === null) return null;
    const folder = resolve(rootPath, beside);
    const under = within(rootPath, folder) ? rootPath : within(rootReal, folder) ? rootReal! : null;
    if (under === null) return null;
    try {
      if (!within(rootReal, realpathSync.native(folder))) return null;
    } catch {
      // No such folder yet, or it can't be looked up: its text says where it is, and check() judges the path.
    }
    return { folder, fromRoot: relative(under, folder) };
  };

  const pathArg = (p: unknown, what: string): string => {
    if (typeof p !== 'string' || p === '') throw new FileRefused(`${what} needs a file path (a non-empty string)`);
    if (rootPath === null) {
      if (!isAbsolute(p)) throw new FileRefused(`${p} is a relative path, and no project folder is open to take it from.${hint}`);
      return resolve(p);
    }
    if (isAbsolute(p)) return resolve(p);
    const design = designPlace();
    if (design === null) return resolve(rootPath, p);
    const written = key(normalize(p)), own = key(design.fromRoot);
    const fromRoot = own === '' || written === own || written.startsWith(own + sep);
    return resolve(fromRoot ? rootPath : design.folder, p);
  };

  /** How a message names `abs`: from the root when it is inside, else as the caller wrote it. */
  const shown = (abs: string, given: string): string =>
    rootPath !== null && within(rootPath, abs) && relative(rootPath, abs) !== '' ? relative(rootPath, abs) : given;
  /** " against the project folder <root>", or nothing with no root. */
  const againstRoot = rootPath === null ? '' : ` against the project folder ${rootPath}`;

  const outside = (given: string, via = ''): FileRefused =>
    rootPath === null
      ? // With no project folder no refusal names a folder: not even where a link leads.
        new FileRefused(`${given} isn't a file the user allowed, and no project folder is open, so it can't be read or written.${hint}`)
      : new FileRefused(
          `${given} is outside the project folder ${rootPath}${via}. Only files inside that folder, or files you name, can be read or written.${hint}`,
        );

  /**
   * Where `abs` leads: the nearest part of it that exists, with every link followed, and the rest of the path after
   * it. `given` is the path as the caller wrote it, for the refusal. Only called for a path whose text could pass.
   */
  const realOf = (abs: string, given: string): string => {
    const failed = (e: unknown): FileRefused =>
      new FileRefused(`${shown(abs, given)} couldn't be checked${againstRoot} (${codeOf(e)})`);
    const rest: string[] = [];
    for (let p = abs; ; ) {
      try {
        lstatSync(p);
      } catch (e) {
        if (!missing(e)) throw failed(e);
        const up = dirname(p);
        if (up === p) return abs; // nothing of it exists, not even the drive
        rest.unshift(basename(p));
        p = up;
        continue;
      }
      try {
        return join(realpathSync.native(p), ...rest);
      } catch (e) {
        if (!missing(e)) throw failed(e);
        throw new FileRefused(
          `${given} goes through a link to a place that doesn't exist, so it can't be checked${againstRoot}`,
        );
      }
    }
  };

  /**
   * The `references` and `textures` folders beside the designs given to allow(), by their text (resolved), each with
   * where it must lead: the design's own folder, every link on the way followed, and the folder's name in it.
   */
  const referenceFolders = new Map<string, string>();

  /**
   * Whether `abs` is a picture in the references or textures folder of a design given to allow(): a plain file (or no file yet)
   * directly in that folder, the folder itself a plain folder where it should be. A link, a subfolder or a path that
   * leads out of the folder is not. Only a path whose text names such a folder is looked up on the disk.
   */
  const inReferences = (abs: string): boolean => {
    const folder = dirname(abs);
    const real = referenceFolders.get(key(folder));
    const name = basename(abs);
    if (real === undefined || name === '' || name === '.' || name === '..') return false;
    try {
      const f = lstatSync(folder);
      if (f.isSymbolicLink() || !f.isDirectory() || key(realpathSync.native(folder)) !== key(real)) return false;
    } catch {
      return false;
    }
    try {
      const e = lstatSync(abs);
      return !e.isSymbolicLink() && e.isFile();
    } catch (e) {
      return missing(e); // no file there yet: a read says so
    }
  };

  /**
   * The resolved path, when `p` may be read (`mode` 'read') or written ('write'); else the refusal. The project folder
   * and the allowed files take both; a design's references folder (inReferences) only reading.
   */
  const check = (p: unknown, what: string, mode: 'read' | 'write' = 'write'): string => {
    try {
      return checkPlace(p, what);
    } catch (e) {
      if (!(e instanceof FileRefused) || typeof p !== 'string' || p === '') throw e;
      const abs = pathArg(p, what);
      if (!inReferences(abs)) throw e;
      if (mode === 'read') return abs;
      throw new FileRefused(`${p} is in the ${basename(dirname(abs))} folder of a design outside the project folder, which can be read but not written`);
    }
  };

  /** The resolved path, when `p` is allowed by the project folder or allow(); else the refusal. The disk is touched only once the text has passed. */
  const checkPlace = (p: unknown, what: string): string => {
    const abs = pathArg(p, what);
    const given = p as string;
    const exact = allowedText.has(key(abs));
    if (!exact) {
      if (DEVICE_NAMESPACE.test(abs) || !(within(rootPath, abs) || within(rootReal, abs))) throw outside(given);
      if (onWindows && abs.split(/[\\/]/).some(deviceName)) {
        throw new FileRefused(`${given} names a Windows device, not a file, so it can't be read or written${rootPath === null ? '' : ` in the project folder ${rootPath}`}`);
      }
    }
    const real = realOf(abs, given);
    if ((rootReal !== null && within(rootReal, real)) || allowedReal.has(key(real)) || (exact && key(real) === key(abs))) return abs;
    throw outside(given, key(real) === key(abs) ? '' : ` (it leads to ${real})`);
  };

  /** A system error from reading or writing a path that passed the check, as a refusal. */
  const failedOn = (e: unknown, verb: 'read' | 'write', abs: string, given: string): FileRefused => {
    const inRoot = within(rootPath, abs);
    if (verb === 'read' && missing(e)) {
      return new FileRefused(
        inRoot ? `there is no file ${shown(abs, given)} in the project folder ${rootPath}` : `there is no file ${given}`,
        { missing: true },
      );
    }
    return new FileRefused(
      `couldn't ${verb} ${shown(abs, given)}${inRoot ? ` in the project folder ${rootPath}` : ''} (${codeOf(e)})`,
    );
  };

  /** Whether nothing is at `abs`; any other trouble with it is for the read to say. */
  const nothingAt = (abs: string): Promise<boolean> => stat(abs).then(() => false, missing);

  /**
   * The path `path` is read at: where the rule puts it, or for a relative one with no file there, in the root, and then
   * beside the open design (which the rule has passed over when the design is outside the root).
   */
  const locate = async (path: string): Promise<string> => {
    const found: string[] = [];
    let refused: unknown;
    try {
      found.push(check(path, 'reading', 'read'));
      if (!(await nothingAt(found[0]!))) return found[0]!;
    } catch (e) {
      refused = e;
    }
    const folder = options.beside?.() ?? null;
    if (typeof path === 'string' && path !== '' && !isAbsolute(path)) {
      for (const from of [rootPath, folder]) {
        if (from === null) continue;
        try {
          const other = check(resolve(rootPath ?? '.', from, path), 'reading', 'read');
          if (found.some((f) => key(f) === key(other))) continue;
          if (!(await nothingAt(other))) return other;
          found.push(other);
        } catch {
          // Not a place that may be read, so it isn't looked at.
        }
      }
    }
    if (refused !== undefined) throw refused;
    if (found.length > 1) {
      const project = `in the project folder ${rootPath}`, design = `in the open design's folder ${resolve(rootPath ?? '.', folder!)}`;
      const places = designPlace() === null ? [project, design] : [design, project];
      throw new FileRefused(`there is no file ${path} ${places.join(' or ')}`, { missing: true });
    }
    return found[0]!;
  };

  return {
    locate,
    full: (path) => pathArg(path, 'naming'),
    async read(path, o) {
      const abs = await locate(path);
      const max = o?.maxBytes;
      try {
        if (max !== undefined) {
          const size = (await stat(abs)).size;
          if (size > max) throw new FileRefused(`${shown(abs, path)} is ${size} bytes, more than the ${max} this read takes`, { tooLarge: true });
        }
        return new Uint8Array(await readFile(abs));
      } catch (e) {
        if (e instanceof FileRefused) throw e;
        throw failedOn(e, 'read', abs, path);
      }
    },
    async write(path, bytes, o) {
      if (!(bytes instanceof Uint8Array)) throw new FileRefused('writing needs the bytes as a Uint8Array');
      const abs = check(path, 'writing');
      try {
        await mkdir(dirname(abs), { recursive: true });
        // Through a link to the file it leads to, as a plain write goes.
        if (o?.whole) await replaceWhole(realOf(abs, path), bytes);
        else await writeFile(abs, bytes);
      } catch (e) {
        if (e instanceof FileRefused) throw e;
        throw failedOn(e, 'write', abs, path);
      }
    },
    async writeNew(path, bytes) {
      if (!(bytes instanceof Uint8Array)) throw new FileRefused('writing needs the bytes as a Uint8Array');
      const abs = check(path, 'writing');
      try {
        await mkdir(dirname(abs), { recursive: true });
        return await placeWhole(abs, bytes);
      } catch (e) {
        throw failedOn(e, 'write', abs, path);
      }
    },
    async storeLayers(dir, layers, o) {
      return storeLayers(pathArg(dir, 'writing'), layers, { ...o, check: (p) => void check(p, 'writing') });
    },
    check(path) {
      check(path, 'checking');
    },
    async setAside(path) {
      const abs = check(path, 'renaming');
      if (!/\.drydock\.json$/i.test(abs)) throw new FileRefused(`${path} is no companion file, so it isn't renamed`);
      return setAside(abs);
    },
    sameFile(a, b) {
      const where = (p: string): string => {
        let abs: string;
        try {
          abs = pathArg(p, 'comparing');
        } catch {
          return p; // a relative path with no root: compared as written
        }
        try {
          return realOf(check(p, 'comparing', 'read'), p);
        } catch {
          return abs;
        }
      };
      return key(where(a)) === key(where(b));
    },
    allow(path) {
      // The user named this path, so it may be looked up now, wherever it is. A design (.SoH, any case) brings its
      // companion file along, and only a companion that is a plain file in the design's own folder: one that is a link
      // leads somewhere the user didn't name, so its text is allowed but where it leads is not, and check() refuses it.
      const abs = pathArg(path, 'allow');
      let designReal: string | null = null;
      allowedText.add(key(abs));
      try {
        designReal = realOf(abs, path);
        allowedReal.add(key(designReal));
      } catch {
        // Where it leads can't be told yet; check() looks again, and refuses, when the path is used.
      }
      if (!/\.soh$/i.test(abs)) return;
      // The design's references and textures folders, for reading the pictures it shows and its textures' sources
      // (inReferences); where each must lead is fixed now, from where the design itself leads.
      if (designReal !== null) for (const name of READ_ONLY_FOLDERS) referenceFolders.set(key(join(dirname(abs), name)), join(dirname(designReal), name));
      const companion = companionPathOf(abs);
      allowedText.add(key(companion));
      if (designReal === null) return;
      try {
        const real = realOf(companion, companionPathOf(path));
        if (key(real) === key(join(dirname(designReal), basename(companion)))) allowedReal.add(key(real));
      } catch {
        // As above.
      }
    },
  };
}
