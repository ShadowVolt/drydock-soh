// SPDX-License-Identifier: MIT
// After the build: all the preload scripts are in dist/preload, and neither requires a file beside it (a sandboxed
// preload can only require Electron's and Node's own modules). Stops the build otherwise.
import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const dir = fileURLToPath(new URL('../dist/preload/', import.meta.url));
let bad = false;
for (const name of ['preload.cjs', 'prefs-preload.cjs', 'shell-preload.cjs', 'about-preload.cjs', 'update-preload.cjs', 'reader-preload.cjs', 'claude-preload.cjs']) {
  const file = `${dir}${name}`;
  if (!existsSync(file)) {
    console.error(`check-preloads: dist/preload/${name} is missing`);
    bad = true;
    continue;
  }
  const local = readFileSync(file, 'utf8').match(/require\(\s*["']\.{1,2}\/[^"']*["']\s*\)/g);
  if (local) {
    console.error(`check-preloads: dist/preload/${name} requires ${local.join(', ')}, which a sandboxed preload can't load`);
    bad = true;
  }
}
if (bad) process.exit(1);
