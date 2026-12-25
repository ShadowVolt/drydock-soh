// SPDX-License-Identifier: MIT
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

/**
 * The names a source file imports from module `from`, read from its text: each `{ a, b as c, type d }` name as it is
 * exported (a, b, d), and `* as x` as '*'. The path is from the app package's folder.
 */
export function importedNames(file: string, from: string): string[] {
  const text = readFileSync(join(__dirname, '..', '..', file), 'utf8');
  const out: string[] = [];
  const esc = from.replace(/[.*+?^${}()|[\]\\/]/g, '\\$&');
  const re = new RegExp(`import\\s+(?:type\\s+)?([^;]*?)\\s+from\\s+['"]${esc}['"]`, 'g');
  for (const m of text.matchAll(re)) {
    const clause = m[1]!;
    if (/\*\s+as\s+\w+/.test(clause)) out.push('*');
    const braces = /\{([^}]*)\}/.exec(clause);
    if (braces) {
      for (const part of braces[1]!.split(',')) {
        const name = part.trim().replace(/^type\s+/, '').split(/\s+as\s+/)[0]!.trim();
        if (name) out.push(name);
      }
    }
  }
  return out;
}
