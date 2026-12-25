// SPDX-License-Identifier: MIT
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

// The `mcp` project. The root's vitest config lists it beside tools, so the fast group (npm test, and the build
// box's fast and all runs) runs these files too; `npm test` here runs them alone.
export default defineConfig({
  // The workspace packages by source, as tsconfig.json's paths has them.
  resolve: {
    alias: {
      '@drydock-soh/tools': fileURLToPath(new URL('../tools/src/index.ts', import.meta.url)),
      '@drydock-soh/core/api': fileURLToPath(new URL('../core-rs/src/api/index.ts', import.meta.url)),
      '@drydock-soh/zlib-wasm': fileURLToPath(new URL('../zlib-wasm/src/index.ts', import.meta.url)),
      '@drydock-soh/zstd-wasm': fileURLToPath(new URL('../zstd-wasm/src/index.ts', import.meta.url)),
      '@drydock-soh/core-rs': fileURLToPath(new URL('../core-rs/src/index.ts', import.meta.url)),
    },
  },
  test: { name: 'mcp', testTimeout: 30_000, maxWorkers: '50%', include: ['test/**/*.test.ts'] },
});
