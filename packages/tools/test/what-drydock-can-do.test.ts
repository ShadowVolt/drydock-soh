// SPDX-License-Identifier: MIT
// docs/what-drydock-can-do.md is made from the code's own words: whoever adds an edit or an action makes it again.
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { expect, test } from 'vitest';

test('the page of what Drydock can do is up to date (npx tsx packages/tools/scripts/what-drydock-can-do.ts)', () => {
  const cwd = fileURLToPath(new URL('../../..', import.meta.url));
  const { stdout, stderr } = spawnSync(process.execPath, ['node_modules/tsx/dist/cli.mjs', 'packages/tools/scripts/what-drydock-can-do.ts', '--check'], { cwd, encoding: 'utf8' });
  expect(stdout.trim() || stderr).toBe('up to date');
}, 60_000);
