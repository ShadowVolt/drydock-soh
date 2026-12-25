// SPDX-License-Identifier: MIT
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

// The smoke tests alone (`npm run test:smoke`): app.smoke.test.ts launches the built app (dist/, from `npm run build` or
// a dist:* script) under Playwright's Electron driver, and view-probe.smoke.test.ts a tiny probe app of its own (no
// build), so they are left out of the fast group and get long timeouts. Their waits are for events, each with its own
// timeout; these are only the ceilings.
const at = (p: string): string => fileURLToPath(new URL(p, import.meta.url));
export default defineConfig({
  resolve: {
    alias: [
      { find: /^@drydock-soh\/core\/api$/, replacement: at('../core-rs/src/api/index.ts') },
      { find: /^@drydock-soh\/zlib-wasm$/, replacement: at('../zlib-wasm/src/index.ts') },
      { find: /^@drydock-soh\/zstd-wasm$/, replacement: at('../zstd-wasm/src/index.ts') },
      { find: /^@drydock-soh\/core-rs$/, replacement: at('../core-rs/src/index.ts') },
    ],
  },
  test: {
    name: 'app-smoke',
    include: ['test/smoke/*.smoke.test.ts'],
    testTimeout: 120_000,
    hookTimeout: 120_000,
    fileParallelism: false,
    // Passing tests' output too: the view probe's ANSWER lines and the app's render path are read from it, and vitest
    // hides a passing test's output when it detects an agent running it (elsewhere this is its default).
    silent: false,
  },
});
