// SPDX-License-Identifier: MIT
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import { workspace } from './vite-core';
import { bundledPackages } from './vite-licenses';

// The four preload scripts, CommonJS as a sandboxed renderer's preload must be, one per build chosen by --mode:
// `preload` builds src/preload/preload.ts (the design tabs') to dist/preload/preload.cjs, `prefs-preload` builds
// src/preload/prefs-preload.ts (the Preferences window's) to dist/preload/prefs-preload.cjs, and `shell-preload`
// builds src/preload/shell-preload.ts (each window's tab strip) to dist/preload/shell-preload.cjs, and
// `about-preload` builds src/preload/about-preload.ts (Help › About Drydock's window) to dist/preload/about-preload.cjs,
// and `update-preload` builds src/preload/update-preload.ts (Help › Check for Updates' window) to dist/preload/update-preload.cjs.
// One config, a build each: a sandboxed preload can't require a chunk beside it, and one build with several entries puts their shared code
// in one (Rolldown refuses codeSplitting: false with several inputs). The first build empties dist/preload, the others
// don't, so they can't delete it; scripts/check-preloads.mjs checks all of them are there after the build. Electron and
// Node's own modules stay requires.
const at = (p: string): string => fileURLToPath(new URL(p, import.meta.url));

const ENTRIES: Readonly<Record<string, string>> = {
  preload: 'src/preload/preload.ts',
  'prefs-preload': 'src/preload/prefs-preload.ts',
  'shell-preload': 'src/preload/shell-preload.ts',
  'about-preload': 'src/preload/about-preload.ts',
  'update-preload': 'src/preload/update-preload.ts',
  'reader-preload': 'src/preload/reader-preload.ts',
  'claude-preload': 'src/preload/claude-preload.ts',
};

export default defineConfig(({ mode }) => {
  const entry = ENTRIES[mode];
  if (!entry) throw new Error(`vite.preload.config.ts: --mode is preload, prefs-preload, shell-preload, about-preload, update-preload, reader-preload or claude-preload, not "${mode}"`);
  return {
    publicDir: false,
    plugins: [bundledPackages(mode)],
    resolve: { alias: workspace() },
    build: {
      outDir: 'dist/preload',
      emptyOutDir: mode === 'preload',
      target: 'node22',
      minify: false,
      lib: { entry: at(entry), formats: ['cjs'], fileName: () => `${mode}.cjs` },
      rolldownOptions: { external: ['electron', /^node:/], output: { codeSplitting: false } },
    },
  };
});
