// SPDX-License-Identifier: MIT
import { fileURLToPath } from 'node:url';
import { configDefaults, defineConfig } from 'vitest/config';

// The `app` project. The root's vitest config lists it beside tools and mcp, so the fast group (npm test, and the
// build box's fast and all runs) runs these files too; `npm test` here runs them alone. The smoke test launches
// Electron, so it is left out here and runs only through its own config (vitest.smoke.config.ts, `npm run test:smoke`).
// The time budgets (*.perf.test.ts) are left out too: the root's perf-app project runs them, one file at a time.
const at = (p: string): string => fileURLToPath(new URL(p, import.meta.url));
export default defineConfig({
  // The workspace packages by source, as tsconfig.json's paths has them.
  resolve: {
    alias: [
      { find: /^@drydock-soh\/core\/api$/, replacement: at('../core-rs/src/api/index.ts') },
      { find: /^@drydock-soh\/zlib-wasm$/, replacement: at('../zlib-wasm/src/index.ts') },
      { find: /^@drydock-soh\/zstd-wasm$/, replacement: at('../zstd-wasm/src/index.ts') },
      { find: /^@drydock-soh\/core-rs$/, replacement: at('../core-rs/src/index.ts') },
      { find: /^@drydock-soh\/tools$/, replacement: at('../tools/src/index.ts') },
      { find: /^@drydock-soh\/mcp$/, replacement: at('../mcp/src/server.ts') },
    ],
  },
  test: {
    name: 'app',
    // With DRYDOCK_OTHER_WORDS=1 the app's texts are Han characters (test/helpers/other-words.ts): what fails then hangs on the wording, and the wording is the owner's to change.
    setupFiles: process.env.DRYDOCK_OTHER_WORDS ? [at('test/helpers/in-other-words.ts')] : [],
    testTimeout: 30_000,
    maxWorkers: '50%',
    include: ['test/**/*.test.ts'],
    exclude: [...configDefaults.exclude, 'test/smoke/**', 'test/**/*.perf.test.ts'],
  },
});
