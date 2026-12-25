// SPDX-License-Identifier: MIT
// Runs a group of the repository's test projects (vitest.config.ts at the root) at below-normal priority with 4 workers: the
// main machine's rule (the user plays on it while tests run). The priority is set on this process before vitest starts, and
// its workers inherit it (Windows gives a child a below-normal parent's class; elsewhere it is the nice value).
// Usage (from the root, as its npm scripts do): node tools/vitest-low.mjs <fast|perf> [vitest args...]
//   fast     every project but the one below (npm test)
//   perf     the app's time budgets, one file at a time
// From a package's folder, whose config is that package's project alone, `fast` runs that project (vitest skips a named
// project the config doesn't have, so long as one it has is named). The app's smoke test, which launches Electron, is in no
// group: it has its own config (packages/app, `npm run test:smoke`).
// A --maxWorkers in the arguments replaces the 4. The Linux machine doesn't use this: its run script sets its own.
import { spawnSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { constants, setPriority } from 'node:os';

const FAST = ['repo', 'zlib-wasm', 'zstd-wasm', 'core-rs', 'tools', 'mcp', 'app'];
const GROUPS = { fast: FAST, perf: ['perf-app'] };
const [group = 'fast', ...rest] = process.argv.slice(2);
const projects = GROUPS[group];
if (!projects) {
  console.error(`vitest-low: the group is one of ${Object.keys(GROUPS).join(', ')}, not "${group}"`);
  process.exit(2);
}
try {
  setPriority(constants.priority.PRIORITY_BELOW_NORMAL);
} catch (e) {
  console.error(`vitest-low: couldn't lower the priority (${e.message}); running at the usual one`);
}
const workers = rest.some((a) => a.startsWith('--maxWorkers')) ? [] : ['--maxWorkers=4'];
// vitest's own entry, run by this node with no shell between (so arguments reach it as given).
const vitest = createRequire(join(process.cwd(), 'package.json')).resolve('vitest/package.json').replace(/package\.json$/, 'vitest.mjs');
const args = [vitest, 'run', ...projects.flatMap((p) => ['--project', p]), ...workers, ...rest];
const r = spawnSync(process.execPath, args, { stdio: 'inherit' });
process.exit(r.status ?? 1);
