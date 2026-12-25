// SPDX-License-Identifier: MIT
// Reading the crate's Rust source in tests: its files, and its text with comments and literals blanked.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

/** The crate's source folder, rust/src. */
export const RUST_SRC = fileURLToPath(new URL('../rust/src/', import.meta.url));

function rustFiles(dir: string, out: string[] = []): string[] {
  for (const n of readdirSync(dir)) {
    const p = join(dir, n);
    if (statSync(p).isDirectory()) rustFiles(p, out);
    else if (n.endsWith('.rs')) out.push(p);
  }
  return out;
}

/** Every .rs file under the folder (rust/src by default), with its path from that folder in forward slashes. */
export function rustSources(dir: string = RUST_SRC): { path: string; text: string }[] {
  return rustFiles(dir).map((p) => ({ path: relative(dir, p).split(sep).join('/'), text: readFileSync(p, 'utf8') }));
}

const CHAR = /^'(?:\\.[^']*|[^\\'])'/;

/** Rust source with comments, string and char literals blanked (their line breaks kept, so lines still count). */
export function codeOnly(text: string): string {
  let out = '';
  let i = 0;
  const n = text.length;
  while (i < n) {
    const c = text[i]!;
    const d = text[i + 1];
    const wordBefore = i > 0 && /\w/.test(text[i - 1]!);
    if (c === '/' && d === '/') {
      while (i < n && text[i] !== '\n') i++;
    } else if (c === '/' && d === '*') {
      // Block comments nest in Rust.
      let depth = 1;
      i += 2;
      while (i < n && depth > 0) {
        if (text[i] === '/' && text[i + 1] === '*') { depth++; i += 2; } else if (text[i] === '*' && text[i + 1] === '/') { depth--; i += 2; } else { if (text[i] === '\n') out += '\n'; i++; }
      }
    } else if (c === 'r' && !wordBefore && /^r#*"/.test(text.slice(i, i + 260))) {
      // A raw string: r"..." or r#"..."# (not a raw identifier, r#type).
      const hashes = /^r(#*)"/.exec(text.slice(i))![1]!;
      const end = text.indexOf(`"${hashes}`, i + 2 + hashes.length);
      const stop = end < 0 ? n : end + 1 + hashes.length;
      out += text.slice(i, stop).replace(/[^\n]/g, ' ');
      i = stop;
    } else if (c === '"') {
      i++;
      while (i < n && text[i] !== '"') { if (text[i] === '\\') i++; if (text[i] === '\n') out += '\n'; i++; }
      i++;
      out += '""';
    } else if (c === "'" && CHAR.test(text.slice(i, i + 12))) {
      // A char literal ('a', '\n', '\u{1F680}'), not a lifetime ('a).
      out += "' '";
      i += CHAR.exec(text.slice(i))![0].length;
    } else {
      out += c;
      i++;
    }
  }
  return out;
}
