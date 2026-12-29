// SPDX-License-Identifier: MIT
// Strict sandboxed local media folder broker (API 1.2 D6), enforcing rules identical to hook/src/mods/files.cpp.
// Never exposes OS root paths to renderer or mod workers.
import { lstat, open, readdir, realpath, stat } from 'node:fs/promises';
import { extname, join, sep } from 'node:path';
import type { StagedFolderData } from '../shared/mods/protocol';

export const MAX_SANDBOX_FILES = 1024;
export const MAX_SANDBOX_DEPTH = 3;
export const MAX_SANDBOX_READ_BYTES = 4 * 1024 * 1024;
export const MAX_SANDBOX_FILE_BYTES = 64 * 1024 * 1024;
export const MAX_SANDBOX_STAGE_BYTES = 64 * 1024 * 1024;

export const ALLOWED_MEDIA_EXTENSIONS = new Set([
  '.ogg',
  '.wav',
  '.mp3',
  '.flac',
  '.png',
  '.jpg',
  '.jpeg',
  '.webp',
]);

export const ALLOWED_MUSIC_EXTENSIONS = new Set([
  '.ogg',
  '.wav',
  '.mp3',
  '.flac',
]);

const WINDOWS_DEVICE_RE = /^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])$/i;

function isSafeSegment(seg: string): boolean {
  if (seg.length === 0 || seg === '.' || seg === '..') return false;
  if (seg.startsWith('.')) return false;
  if (seg.endsWith('.') || seg.endsWith(' ')) return false;
  if (seg.includes('/') || seg.includes('\\') || seg.includes(':') || /[\x00-\x1f]/.test(seg)) return false;
  const dot = seg.indexOf('.');
  const base = dot >= 0 ? seg.slice(0, dot) : seg;
  if (WINDOWS_DEVICE_RE.test(base)) return false;
  return true;
}

/** Validates a forward-slash relative media path (max depth 3, allowlisted extension, no traversal/hidden/device names). */
export function validateRelativeMediaPath(relName: string, allowedExts: ReadonlySet<string> = ALLOWED_MEDIA_EXTENSIONS): string[] | null {
  if (typeof relName !== 'string' || relName.length === 0 || relName.length > 512) return null;
  if (relName.includes('\0') || relName.includes('\\') || relName.includes(':')) return null;
  if (relName.startsWith('/') || relName.endsWith('/')) return null;
  if (/^[A-Za-z]:/.test(relName)) return null;
  const parts = relName.split('/');
  if (parts.length < 1 || parts.length > MAX_SANDBOX_DEPTH) return null;
  for (const part of parts) {
    if (!isSafeSegment(part)) return null;
  }
  const fileName = parts[parts.length - 1]!;
  const ext = extname(fileName).toLowerCase();
  if (!allowedExts.has(ext)) return null;
  return parts;
}

/** Checks whether a file's leading bytes match the magic signature for its extension. */
export function matchesMediaMagic(ext: string, head: Uint8Array): boolean {
  const e = ext.toLowerCase();
  switch (e) {
    case '.ogg':
      return head.byteLength >= 4 && head[0] === 0x4f && head[1] === 0x67 && head[2] === 0x67 && head[3] === 0x53; // OggS
    case '.flac':
      return head.byteLength >= 4 && head[0] === 0x66 && head[1] === 0x4c && head[2] === 0x61 && head[3] === 0x43; // fLaC
    case '.wav':
      return (
        head.byteLength >= 12 &&
        head[0] === 0x52 && head[1] === 0x49 && head[2] === 0x46 && head[3] === 0x46 && // RIFF
        head[8] === 0x57 && head[9] === 0x41 && head[10] === 0x56 && head[11] === 0x45 // WAVE
      );
    case '.webp':
      return (
        head.byteLength >= 12 &&
        head[0] === 0x52 && head[1] === 0x49 && head[2] === 0x46 && head[3] === 0x46 && // RIFF
        head[8] === 0x57 && head[9] === 0x45 && head[10] === 0x42 && head[11] === 0x50 // WEBP
      );
    case '.mp3': {
      if (head.byteLength >= 3 && head[0] === 0x49 && head[1] === 0x44 && head[2] === 0x33) return true; // ID3
      if (head.byteLength >= 2 && head[0] === 0xff && (head[1]! & 0xe0) === 0xe0) {
        const version = (head[1]! >> 3) & 0x03;
        const layer = (head[1]! >> 1) & 0x03;
        return version !== 0x01 && layer !== 0x00;
      }
      return false;
    }
    case '.png':
      return (
        head.byteLength >= 8 &&
        head[0] === 0x89 && head[1] === 0x50 && head[2] === 0x4e && head[3] === 0x47 &&
        head[4] === 0x0d && head[5] === 0x0a && head[6] === 0x1a && head[7] === 0x0a
      );
    case '.jpg':
    case '.jpeg':
      return head.byteLength >= 3 && head[0] === 0xff && head[1] === 0xd8 && head[2] === 0xff;
    default:
      return false;
  }
}

function isContainedInRoot(realRoot: string, realTarget: string): boolean {
  const norm = (p: string) => (process.platform === 'win32' ? p.toLowerCase() : p);
  const r = norm(realRoot);
  const t = norm(realTarget);
  const prefix = r.endsWith(sep) ? r : `${r}${sep}`;
  return t.startsWith(prefix);
}

async function resolveRootDir(rootDir: string): Promise<string> {
  if (typeof rootDir !== 'string' || rootDir.trim() === '' || rootDir.includes('\0')) {
    throw new Error('Invalid media root folder.');
  }
  const realRoot = await realpath(rootDir);
  const st = await stat(realRoot);
  if (!st.isDirectory()) throw new Error('Media root path is not a directory.');
  return realRoot;
}

async function resolveContainedFile(realRoot: string, relName: string, allowedExts: ReadonlySet<string>): Promise<{ target: string; ext: string }> {
  const parts = validateRelativeMediaPath(relName, allowedExts);
  if (!parts) throw new Error(`Invalid relative media path: "${relName}"`);
  let cur = realRoot;
  for (const part of parts) {
    cur = join(cur, part);
    const lst = await lstat(cur);
    if (lst.isSymbolicLink()) {
      throw new Error('Symbolic links are not allowed.');
    }
  }
  const realTarget = await realpath(cur);
  if (!isContainedInRoot(realRoot, realTarget)) {
    throw new Error('Path escapes the configured media folder.');
  }
  const st = await stat(realTarget);
  if (!st.isFile()) throw new Error('Target is not a regular file.');
  if (st.size <= 0 || st.size > MAX_SANDBOX_FILE_BYTES) {
    throw new Error(`File size is outside sandbox limits (1..${MAX_SANDBOX_FILE_BYTES} bytes).`);
  }
  return { target: realTarget, ext: extname(parts[parts.length - 1]!).toLowerCase() };
}

/**
 * Lists allowlisted, sandbox-safe media files inside `rootDir` (max 1,024 entries, depth 3, sorted lexicographically).
 * Rejects hidden entries, Windows device names, and escaping symlinks/junctions.
 */
export async function listSandboxedFiles(rootDir: string): Promise<string[]> {
  let realRoot: string;
  try {
    realRoot = await resolveRootDir(rootDir);
  } catch {
    return [];
  }

  const out: string[] = [];
  const visitedDirs = new Set<string>();
  const rootKey = process.platform === 'win32' ? realRoot.toLowerCase() : realRoot;
  visitedDirs.add(rootKey);

  const walk = async (dirPath: string, relPrefix: readonly string[]): Promise<void> => {
    if (out.length >= MAX_SANDBOX_FILES) return;
    let entries;
    try {
      entries = await readdir(dirPath);
    } catch {
      return;
    }
    entries.sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));

    for (const name of entries) {
      if (out.length >= MAX_SANDBOX_FILES) break;
      if (!isSafeSegment(name)) continue;
      const candidate = join(dirPath, name);
      let lst;
      try {
        lst = await lstat(candidate);
      } catch {
        continue;
      }
      if (lst.isSymbolicLink()) continue;
      let realEntry: string;
      try {
        realEntry = await realpath(candidate);
      } catch {
        continue;
      }
      if (!isContainedInRoot(realRoot, realEntry)) continue;
      const st = lst;
      const nextParts = [...relPrefix, name];
      if (st.isDirectory()) {
        if (nextParts.length >= MAX_SANDBOX_DEPTH) continue;
        const dirKey = process.platform === 'win32' ? realEntry.toLowerCase() : realEntry;
        if (visitedDirs.has(dirKey)) continue;
        visitedDirs.add(dirKey);
        await walk(realEntry, nextParts);
      } else if (st.isFile()) {
        const ext = extname(name).toLowerCase();
        if (!ALLOWED_MEDIA_EXTENSIONS.has(ext)) continue;
        if (st.size <= 0 || st.size > MAX_SANDBOX_FILE_BYTES) continue;
        const rel = nextParts.join('/');
        if (!validateRelativeMediaPath(rel)) continue;
        out.push(rel);
      }
    }
  };

  await walk(realRoot, []);
  out.sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  return out;
}

/**
 * Reads up to `maxBytes` (clamped to 4 MB) from a sandboxed relative media file starting at `offset`.
 * Enforces realpath containment, Windows device-name/traversal rejection, 64 MB file cap, and magic-byte sniffing.
 */
export async function readSandboxedFile(
  rootDir: string,
  relName: string,
  offset = 0,
  maxBytes: number = MAX_SANDBOX_READ_BYTES,
): Promise<Uint8Array | null> {
  if (!Number.isSafeInteger(offset) || offset < 0) return null;
  if (!Number.isSafeInteger(maxBytes) || maxBytes <= 0) return null;
  const clampedMax = Math.min(maxBytes, MAX_SANDBOX_READ_BYTES);

  let realRoot: string;
  let target: string;
  let ext: string;
  try {
    realRoot = await resolveRootDir(rootDir);
    ({ target, ext } = await resolveContainedFile(realRoot, relName, ALLOWED_MEDIA_EXTENSIONS));
  } catch {
    return null;
  }

  let fh;
  try {
    fh = await open(target, 'r');
    const st = await fh.stat();
    if (!st.isFile() || st.size <= 0 || st.size > MAX_SANDBOX_FILE_BYTES) return null;

    const head = Buffer.alloc(16);
    const { bytesRead: headLen } = await fh.read(head, 0, Math.min(16, st.size), 0);
    if (!matchesMediaMagic(ext, head.subarray(0, headLen))) return null;

    if (offset >= st.size) return new Uint8Array(0);
    const toRead = Math.min(clampedMax, st.size - offset);
    const buf = Buffer.alloc(toRead);
    const { bytesRead } = await fh.read(buf, 0, toRead, offset);
    return new Uint8Array(buf.buffer, buf.byteOffset, bytesRead).slice();
  } catch {
    return null;
  } finally {
    await fh?.close().catch(() => undefined);
  }
}

/**
 * Reads an entire validated sandboxed media file (up to `maxBytes`, max 64 MB) for main-process streaming music playback.
 * Never exposes the OS root path.
 */
export async function readSandboxedMediaFull(
  rootDir: string,
  relName: string,
  allowedExts: ReadonlySet<string> = ALLOWED_MEDIA_EXTENSIONS,
  maxBytes: number = MAX_SANDBOX_FILE_BYTES,
): Promise<Uint8Array | null> {
  const cap = Math.min(maxBytes, MAX_SANDBOX_FILE_BYTES);
  if (cap <= 0) return null;

  let realRoot: string;
  let target: string;
  let ext: string;
  try {
    realRoot = await resolveRootDir(rootDir);
    ({ target, ext } = await resolveContainedFile(realRoot, relName, allowedExts));
  } catch {
    return null;
  }

  let fh;
  try {
    fh = await open(target, 'r');
    const st = await fh.stat();
    if (!st.isFile() || st.size <= 0 || st.size > cap) return null;

    const head = Buffer.alloc(16);
    const { bytesRead: headLen } = await fh.read(head, 0, Math.min(16, st.size), 0);
    if (!matchesMediaMagic(ext, head.subarray(0, headLen))) return null;

    const buf = Buffer.alloc(st.size);
    let total = 0;
    while (total < st.size) {
      const chunk = Math.min(MAX_SANDBOX_READ_BYTES, st.size - total);
      const { bytesRead } = await fh.read(buf, total, chunk, total);
      if (bytesRead <= 0) break;
      total += bytesRead;
    }
    return new Uint8Array(buf.buffer, buf.byteOffset, total).slice();
  } catch {
    return null;
  } finally {
    await fh?.close().catch(() => undefined);
  }
}

/**
 * Pre-stages a sandboxed media folder's file list and bounded bytes (up to 64 MB total) for Drydock Preview.
 * Never includes or leaks the OS root path in the returned payload.
 */
export async function stageFolderForPreview(
  rootDir: string,
  maxTotalBytes: number = MAX_SANDBOX_STAGE_BYTES,
): Promise<StagedFolderData> {
  const cap = Math.max(0, Math.min(maxTotalBytes, MAX_SANDBOX_STAGE_BYTES));
  const candidateNames = await listSandboxedFiles(rootDir);
  const names: string[] = [];
  const files: Record<string, Uint8Array> = {};
  let totalBytes = 0;
  let truncated = false;

  for (const rel of candidateNames) {
    const remaining = cap - totalBytes;
    if (remaining <= 0) {
      truncated = true;
      break;
    }
    let stSize = 0;
    try {
      const realRoot = await resolveRootDir(rootDir);
      const { target } = await resolveContainedFile(realRoot, rel, ALLOWED_MEDIA_EXTENSIONS);
      const st = await stat(target);
      stSize = st.size;
    } catch {
      continue;
    }
    if (stSize > remaining) {
      truncated = true;
      continue;
    }
    const bytes = await readSandboxedMediaFull(rootDir, rel, ALLOWED_MEDIA_EXTENSIONS, remaining);
    if (!bytes) continue;
    names.push(rel);
    files[rel] = bytes;
    totalBytes += bytes.byteLength;
  }

  return { names, files, truncated };
}
