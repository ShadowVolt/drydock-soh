// SPDX-License-Identifier: MIT
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { defineConfig, type Plugin } from 'vite';
import { bundledAssets } from './vite-assets';
import { bundledCore, workspace } from './vite-core';
import { bundledPackages } from './vite-licenses';

// The two worker threads, one per build, chosen by --mode: `doc-worker` builds src/worker/doc-worker.ts to
// dist/main/doc-worker.mjs, `check-worker` builds src/worker/check-worker.ts to dist/main/check-worker.mjs. As the main
// config, but before it (main.js carries their hashes, vite.main.config.ts; the doc worker's build empties dist/main
// first) and with dynamic imports inlined, so each worker is one file with no shared
// chunk: electron-builder.yml unpacks exactly these from the asar. They are .mjs so Node reads them as ES modules with
// no package.json in scope.
const at = (p: string): string => fileURLToPath(new URL(p, import.meta.url));

const ENTRIES = {
  'doc-worker': 'src/worker/doc-worker.ts',
  'check-worker': 'src/worker/check-worker.ts',
} as const;

/**
 * The script sandbox's QuickJS loader reads emscripten-module.wasm beside itself (new URL(..., import.meta.url)); once
 * bundled, "itself" is doc-worker.mjs, so the .wasm is copied next to it.
 */
function quickjsWasm(): Plugin {
  const wasm = at('../../node_modules/@jitl/quickjs-wasmfile-release-sync/dist/emscripten-module.wasm');
  return {
    name: 'drydock-quickjs-wasm',
    generateBundle() {
      this.emitFile({ type: 'asset', fileName: 'emscripten-module.wasm', source: readFileSync(wasm) });
    },
  };
}

export default defineConfig(({ mode }) => {
  if (mode !== 'doc-worker' && mode !== 'check-worker') throw new Error(`vite.worker.config.ts: --mode is doc-worker or check-worker, not "${mode}"`);
  const entry = ENTRIES[mode];
  return {
    publicDir: false,
    // What the core draws with is read from dist/assets (vite-assets.ts): the
    // doc worker draws lettering, name plates and renders.
    plugins:
      mode === 'doc-worker'
        ? [bundledCore(mode), quickjsWasm(), bundledAssets(), bundledPackages(mode)]
        : [bundledCore(mode), bundledAssets(), bundledPackages(mode)],
    resolve: { alias: workspace() },
    // Built as a server bundle (build.ssr): Vite's client-side handling of `new Worker(new URL(...))` would try to
    // bundle the tools' check-worker-boot.mjs as a web worker. Everything is bundled in all the same (noExternal), so
    // the packaged app needs no node_modules.
    ssr: { noExternal: true, target: 'node' },
    build: {
      ssr: true,
      // A server build drops emitted assets unless told to keep them; the .wasm files are such.
      ssrEmitAssets: true,
      outDir: 'dist/main',
      emptyOutDir: mode === 'doc-worker',
      target: 'node22',
      minify: false,
      lib: { entry: at(entry), formats: ['es'], fileName: () => `${mode}.mjs` },
      rolldownOptions: {
        // The tools' check-worker-boot.mjs is for the standalone server; the app never starts it.
        external: ['electron', /^node:/, /check-worker-boot\.mjs$/],
        output: { entryFileNames: `${mode}.mjs`, codeSplitting: false },
      },
    },
  };
});
