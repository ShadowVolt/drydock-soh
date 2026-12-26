// SPDX-License-Identifier: MIT
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import { bundledCore, planetSwitch, workspace } from './vite-core';
import { bundledPackages } from './vite-licenses';

// The renderer pages: index.html (a design tab's page), shell.html (a window's tab strip), prefs.html (the
// Preferences window), about.html (Help › About Drydock, with the logo it names), update.html (Help › Check for Updates),
// and question.html (a question main asks, drawn over its window: main/question-overlay.ts) and claude.html (the Claude pane: main/claude-pane.ts), and what they import, into
// dist/renderer. The windows load them from files, so asset paths are relative (base './'). There is no dev server and
// no hot reload: `npm start` builds, then starts Electron.
const at = (p: string): string => fileURLToPath(new URL(p, import.meta.url));
export default defineConfig({
  root: at('.'),
  base: './',
  publicDir: false,
  define: { __DRYDOCK_PLANET__: JSON.stringify(planetSwitch()) },
  plugins: [bundledCore('page'), bundledPackages('renderer')],
  resolve: { alias: workspace() },
  // Preview's worker (src/worker/preview-worker.ts) and its sky's (sky-worker.ts), which preview-link.ts and sky.ts name by `new Worker(new URL(..))`: one ES module each in
  // dist/renderer/assets. Each must stay a file: the page's rule (index.html, script-src 'self') lets it start that, and no blob or data address.
  worker: {
    format: 'es',
    plugins: () => [bundledCore('preview-worker'), bundledPackages(null)],
    rolldownOptions: { output: { codeSplitting: false } },
  },
  build: {
    outDir: 'dist/renderer',
    emptyOutDir: true,
    rolldownOptions: { input: { index: at('index.html'), shell: at('shell.html'), prefs: at('prefs.html'), about: at('about.html'), update: at('update.html'), question: at('question.html'), reader: at('reader.html'), claude: at('claude.html') } },
  },
});
