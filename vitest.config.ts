// SPDX-License-Identifier: MIT
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';
import app from './packages/app/vitest.config';

// Every test project of the repository. `npm test` runs the fast ones (tools/vitest-low.mjs has the groups), `npm test` in a
// package that package's alone. The crate's own tests (`cargo test`) and the app's smoke test, which launches Electron, are
// in none of them.
const at = (p: string): string => fileURLToPath(new URL(p, import.meta.url));

export default defineConfig({
  test: {
    // Half the processor's threads: vitest takes nearly every one otherwise, and the machine may be in use. The npm scripts
    // and the Linux machine's run script set it.
    maxWorkers: '50%',
    projects: [
      // The repository's own rules: citations of the game's source, and which projects the Linux machine runs for a diff.
      { test: { name: 'repo', include: ['tools/test/**/*.test.ts'] } },
      // The two compressors: libraries in WebAssembly.
      'packages/zstd-wasm',
      'packages/zlib-wasm',
      // The core's loader, its module and its api.
      'packages/core-rs',
      'packages/tools',
      'packages/mcp',
      'packages/app',
      {
        // The app's time budgets, one file at a time. For a quiet machine, before a release. Not by `extends`: that adds the app's `exclude` to this one, which leaves out
        // the very files.
        ...app,
        root: at('packages/app'),
        test: { ...app.test, name: 'perf-app', include: ['test/**/*.perf.test.ts'], exclude: ['**/node_modules/**'], fileParallelism: false },
      },
    ],
  },
});
