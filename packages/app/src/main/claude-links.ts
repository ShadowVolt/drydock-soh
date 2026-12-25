// SPDX-License-Identifier: MIT
// What a link in the Claude pane may open. Its text comes off the terminal, so it may be a stranger's (a ship's
// description that Claude repeats): it is read as text, never handed on. The answer names the whole real target, which
// the page shows before a click counts, and one of six things to do with it. None of them starts a file: a design opens
// in Drydock; a few kinds of picture and plain text, which no system runs, open in their viewer; everything else on the
// disk is only shown in its folder.
//
// Two things are refused before the disk is touched, since only looking at them does harm: a path on another computer
// (\\host\share: Windows sends the user's name and a hash of the password to whatever host is named, for a mere look),
// unless Claude itself was started on that share; and names with invisible or direction-changing characters, which show
// as something else than they are.
import { realpath, stat } from 'node:fs';
import { posix, win32 } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import type { PaneTarget } from '../shared/claude-pane';

// The plain realpath, not the native one, which turns a mapped drive's letter into its \\host\share.
const realPath = promisify(realpath);
const statOf = promisify(stat);

export interface LinkPlace {
  /** The folder Claude was started in: a path without a root is from there. */
  base: string;
  home: string;
  platform: NodeJS.Platform;
}

/** The longest text read as a link. */
const LONGEST = 4096;
/** Control, format (zero-width, direction marks) and line-separator characters. */
const HIDDEN = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u;

const PICTURES = /\.(?:png|jpe?g|webp)$/i;
const TEXTS = /\.(?:txt|md|log)$/i;
const DESIGNS = /\.soh$/i;

/** The address `text` is, as a browser gets it (the host in its plain ASCII form, so a look-alike letter shows), or null. */
export function webTarget(text: string): string | null {
  if (text.length > LONGEST || HIDDEN.test(text) || !/^https?:\/\//i.test(text)) return null;
  try {
    const u = new URL(text);
    // "https://good.example@bad.example" reads as the wrong place.
    if ((u.protocol !== 'https:' && u.protocol !== 'http:') || u.username !== '' || u.password !== '' || u.hostname === '') return null;
    return u.href;
  } catch {
    return null;
  }
}

/** The absolute path `text` names, by its letters alone (the disk isn't touched), or null for what isn't one or is refused. */
export function pathTarget(text: string, at: LinkPlace): string | null {
  const windows = at.platform === 'win32';
  const path = windows ? win32 : posix;
  if (text.length > LONGEST || HIDDEN.test(text)) return null;
  let t = text.trim();
  if (/^file:/i.test(t)) {
    try {
      const u = new URL(t);
      if (u.hostname !== '') return null;
      t = fileURLToPath(u, { windows });
    } catch {
      return null;
    }
    if (HIDDEN.test(t)) return null;
  } else {
    // Another scheme (two letters or more, so not a drive).
    if (/^[a-z][a-z0-9+.-]+:(?!\d+(?::\d+)?$)/i.test(t)) return null;
    // "file.ts:12:3", as compilers and Claude write a place in a file.
    t = t.replace(/(?<=[^:\\/]):\d+(?::\d+)?$/, '');
  }
  if (t === '') return null;
  if (t === '~' || /^~[\\/]/.test(t)) t = path.join(at.home, t.slice(1));
  // Git Bash's way to write a drive.
  if (windows) t = t.replace(/^\/([a-z])(?=\/|$)/i, (_m, d: string) => `${d.toUpperCase()}:\\`);
  // "C:name" is from a folder nobody sees.
  if (windows && /^[a-z]:(?![\\/])/i.test(t)) return null;
  const full = path.resolve(at.base, t);
  return allowed(full, at) ? full : null;
}

/** Whether main may look at `full`: on Windows a drive's path, or one on the very share Claude was started on; no device, no stream of a file. */
function allowed(full: string, at: LinkPlace): boolean {
  if (at.platform !== 'win32') return full.startsWith('/');
  const root = win32.parse(full).root;
  if (/^[a-z]:\\$/i.test(root)) return !full.slice(2).includes(':');
  if (/^[\\/]{2}[?.][\\/]/.test(full) || full.slice(2).includes(':')) return false;
  return /^\\\\/.test(full) && root.toLowerCase() === win32.parse(win32.resolve(at.base)).root.toLowerCase();
}

/** What a click on `text` would do, looked up now; null when it is no link, isn't there, or is refused. */
export async function linkTarget(text: string, at: LinkPlace): Promise<PaneTarget | null> {
  const web = webTarget(text);
  if (web !== null) return { what: 'web', target: web };
  const named = pathTarget(text, at);
  if (named === null) return null;
  try {
    // Where it really is: the kind is judged by the real file's name, not by a symbolic link's.
    const real = await realPath(named);
    if (HIDDEN.test(real) || !allowed(real, at)) return null;
    const s = await statOf(real);
    // A folder named "x.{…}" can be one of Windows' own places instead of a folder.
    if (s.isDirectory()) return { what: at.platform === 'win32' && /\.\{[^\\]*\}/.test(real) ? 'show' : 'folder', target: real };
    if (!s.isFile()) return null;
    const what = DESIGNS.test(real) ? 'design' : PICTURES.test(real) ? 'picture' : TEXTS.test(real) ? 'text' : 'show';
    return { what, target: real };
  } catch {
    return null;
  }
}
