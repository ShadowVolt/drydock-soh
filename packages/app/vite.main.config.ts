// SPDX-License-Identifier: MIT
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import { PINNED_WORKERS } from './src/main/worker-pins';
import { buildId } from './vite-build-id';
import { bundledAssets } from './vite-assets';
import { bundledCore, workspace } from './vite-core';
import { bundledPackages } from './vite-licenses';

// The main process: one ES module, dist/main/main.js (package.json "main"). Electron and Node's own modules stay
// imports; everything else is bundled in, so the packaged app needs no node_modules.
const at = (p: string): string => fileURLToPath(new URL(p, import.meta.url));

/**
 * Each worker's SHA-256, from the workers built just before (package.json "build"), for main.js to pin them
 * (src/main/worker-pins.ts). A worker that isn't built stops this build: main.js must never go out without its pins.
 */
function workerPins(): Record<string, string> {
  const pins: Record<string, string> = {};
  for (const w of PINNED_WORKERS) {
    let bytes: Buffer;
    try {
      bytes = readFileSync(at(`dist/main/${w}`));
    } catch {
      throw new Error(`vite.main.config.ts: dist/main/${w} isn't built; the workers are built before main (npm run build)`);
    }
    pins[w] = createHash('sha256').update(bytes).digest('hex');
  }
  return pins;
}

/** A git command's output, run in this package; throws when git isn't there. */
const git = (...args: string[]): string => execFileSync('git', args, { cwd: at('.'), encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });

export default defineConfig({
  define: {
    __DRYDOCK_WORKER_SHA256__: JSON.stringify(workerPins()),
    // Help › About Drydock's build id: the commit built and the date (vite-build-id.ts).
    __DRYDOCK_BUILD__: JSON.stringify(buildId(() => git('rev-parse', '--short', 'HEAD'), new Date(), () => git('status', '--porcelain', '--untracked-files=no'))),
  },
  publicDir: false,
  // What the core draws with is read from dist/assets (vite-assets.ts).
  plugins: [bundledCore('main'), bundledAssets(), bundledPackages('main')],
  resolve: { alias: workspace() },
  // Built as a server bundle (build.ssr): once main bundles @drydock-soh/tools (through @drydock-soh/mcp), Vite's
  // client-side handling of `new Worker(new URL(...))` would try to bundle the tools' check-worker-boot.mjs as a web
  // worker. Everything is bundled in all the same (noExternal).
  ssr: { noExternal: true, target: 'node' },
  build: {
    ssr: true,
    outDir: 'dist/main',
    // The workers are there already, built first: main.js carries their hashes.
    emptyOutDir: false,
    target: 'node22',
    minify: false,
    lib: { entry: at('src/main/main.ts'), formats: ['es'], fileName: () => 'main.js' },
    // The tools' check-worker-boot.mjs (reached through @drydock-soh/mcp) is for the standalone server; the app never
    // starts it. Dynamic imports are inlined, so main is one file too.
    rolldownOptions: { external: ['electron', /^node:/, /check-worker-boot\.mjs$/], output: { entryFileNames: 'main.js', codeSplitting: false } },
  },
});
