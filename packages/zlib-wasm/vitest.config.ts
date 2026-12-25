// SPDX-License-Identifier: Zlib
import { defineConfig } from 'vitest/config';

// The `zlib-wasm` project. The root's vitest config lists it beside zstd-wasm, so the fast group (npm test, and the
// build box's fast and all runs) runs these files too; `npm test` here runs them alone.
export default defineConfig({
  test: { name: 'zlib-wasm', maxWorkers: '50%', testTimeout: 120_000, include: ['test/**/*.test.ts'] },
});
