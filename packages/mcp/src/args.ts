// SPDX-License-Identifier: MIT
// The command line of drydock-mcp.

const needsFile = (): Error => new Error('--allow needs a file after it, as in --allow <file>');

/**
 * Every file named with --allow <file> (or --allow=<file>), in order. Throws when one has no file after it. These come
 * from the person who starts the server, never from the model.
 */
export function allowFrom(argv: readonly string[]): string[] {
  const out: string[] = [];
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i]!;
    if (a === '--allow') {
      const next = argv[++i];
      if (!next || next.startsWith('--')) throw needsFile();
      out.push(next);
    } else if (a.startsWith('--allow=')) {
      const v = a.slice('--allow='.length);
      if (!v) throw needsFile();
      out.push(v);
    }
  }
  return out;
}

/** The folder after --root (or in --root=folder), or null when it isn't given. */
export function rootFrom(argv: readonly string[]): string | null {
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i]!;
    if (a === '--root') {
      const next = argv[i + 1];
      return next && !next.startsWith('--') ? next : null;
    }
    if (a.startsWith('--root=')) return a.slice('--root='.length) || null;
  }
  return null;
}
