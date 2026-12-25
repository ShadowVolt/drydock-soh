// SPDX-License-Identifier: MIT
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

// The `core-rs` project. The root's vitest config lists it beside zlib-wasm and zstd-wasm, so the fast group (npm test, and the
// build box's fast and all runs) runs these files too; `npm test` here runs them alone. The crate's own tests
// (`cargo test`, `cargo clippy`) are the box's `rust` project, not a vitest one.
export default defineConfig({
  resolve: {
    alias: {
      '@drydock-soh/zlib-wasm': fileURLToPath(new URL('../zlib-wasm/src/index.ts', import.meta.url)),
      '@drydock-soh/zstd-wasm': fileURLToPath(new URL('../zstd-wasm/src/index.ts', import.meta.url)),
    },
  },
  test: { name: 'core-rs', maxWorkers: '50%', testTimeout: 120_000, include: ['test/**/*.test.ts'] },
});
