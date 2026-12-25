// SPDX-License-Identifier: BSD-3-Clause
import { defineConfig } from 'vitest/config';

// The `zstd-wasm` project. The root's vitest config lists it, so the fast group (npm test, and the
// build box's fast and all runs) runs these files too; `npm test` here runs them alone.
export default defineConfig({
  test: { name: 'zstd-wasm', maxWorkers: '50%', testTimeout: 120_000, include: ['test/**/*.test.ts'] },
});
