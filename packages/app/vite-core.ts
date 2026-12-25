// SPDX-License-Identifier: MIT
// The core in each bundle: the workspace packages by source, and the core's WebAssembly file beside the bundle.
//
// The core is one WebAssembly file, core-rs.wasm: a copy in dist/main, which the workers and main read, and one
// in dist/renderer, which a page fetches. The bundle holds the file's sha256 and refuses any other content. (The copy in
// dist/main is pinned in main.js too, as the workers are: src/main/worker-pins.ts. The page's copy is inside app.asar,
// where main's check doesn't reach, so the page's own check is the one it has.) In the source tree the loader reads
// packages/core-rs/core-rs.wasm (core-rs/src/where.ts, the file this plugin puts the bundle's answer in place of).
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import type { Alias, Plugin } from 'vite';

/** The bundles that run the core. The page waits for its core (`ready()`, app.ts) before it calls anything of the api. */
export type Bundle = 'check-worker' | 'doc-worker' | 'main' | 'page' | 'preview-worker';

export const CORE_FILE_NAME = 'core-rs.wasm';

const at = (p: string): string => fileURLToPath(new URL(p, import.meta.url));
const WHERE = /[\\/]core-rs[\\/]src[\\/]where\.ts$/;
const HOST_FILES = /[\\/]core-rs[\\/]src[\\/]host-files\.ts$/;

/** The workspace packages by source, as tsconfig.json's paths has them. */
export function workspace(): Alias[] {
  return [
    { find: /^@drydock-soh\/core\/api$/, replacement: at('../core-rs/src/api/index.ts') },
    { find: /^@drydock-soh\/zlib-wasm$/, replacement: at('../zlib-wasm/src/index.ts') },
    { find: /^@drydock-soh\/zstd-wasm$/, replacement: at('../zstd-wasm/src/index.ts') },
    { find: /^@drydock-soh\/core-rs$/, replacement: at('../core-rs/src/index.ts') },
    { find: /^@drydock-soh\/tools$/, replacement: at('../tools/src/index.ts') },
    { find: /^@drydock-soh\/mcp$/, replacement: at('../mcp/src/server.ts') },
  ];
}

/** The committed module, or the one $SOH_CORE_WASM names: for trying Rust that isn't released yet, never for a release. */
function coreBytes(): Buffer {
  const other = process.env['SOH_CORE_WASM'];
  if (other) console.warn(`vite-core: this build takes its core from ${other}, not the committed one: not for a release`);
  return readFileSync(other || at(`../core-rs/${CORE_FILE_NAME}`));
}

/** core-rs/src/where.ts as `bundle` has it: the copy beside it, and the only content the loader takes from there. */
export function whereInBundle(bundle: Bundle, sha256: string): string {
  // Preview's worker is a file of the page's build, in its assets folder. It is handed the module and never reads this.
  const from = bundle === 'page' ? 'document.baseURI' : bundle === 'preview-worker' ? 'self.location.href' : 'import.meta.url';
  const file = bundle === 'preview-worker' ? `../${CORE_FILE_NAME}` : `./${CORE_FILE_NAME}`;
  return `export const CORE_FILE = { at: new URL(${JSON.stringify(file)}, ${from}), sha256: ${JSON.stringify(sha256)} };\n`;
}

/**
 * The switch of the game's planets, `PLANET` in core-rs/rust/src/preview/world.rs, for the Preferences page, which has no core to ask: its row for them is there only when it is on. When the switch goes, this goes with it, and the row stays.
 */
export function planetSwitch(): boolean {
  const on = /^pub const PLANET: bool = (true|false);\r?$/m.exec(readFileSync(at('../core-rs/rust/src/preview/world.rs'), 'utf8'));
  if (!on) throw new Error('vite-core: core-rs/rust/src/preview/world.rs has no switch PLANET any more; take planetSwitch out, and __DRYDOCK_PLANET__ with it');
  return on[1] === 'true';
}

const ASSETS = '`../assets/';
/**
 * core-rs/src/host-files.ts, which reads the textures, pictures, icons, models, bodies, fonts and furniture, for `bundle`: from
 * the same place beside a bundle in dist/main, which is dist/assets, where vite-assets.ts copies them. A page has no files, and
 * the bundler would take the paths there for pictures to ship, so its file answers that there is none.
 */
export function hostFilesInBundle(bundle: Bundle, code: string): string {
  if (bundle === 'page' || bundle === 'preview-worker') return 'export const hostFile = () => null;\nexport const furnitureUrl = () => null;\n';
  if (code.split(ASSETS).length !== 8) throw new Error('vite-core: core-rs/src/host-files.ts no longer reads its seven folders from ../assets/; update vite-core.ts');
  return code;
}

/**
 * The plugin: where.ts and host-files.ts for the bundle, and the file copied beside it. Each worker's build writes dist/main's copy, whether
 * its worker uses it or not, since main pins it; the page's build writes the one the page fetches.
 */
export function bundledCore(bundle: Bundle): Plugin {
  const bytes = coreBytes();
  const sha256 = createHash('sha256').update(bytes).digest('hex');
  return {
    name: 'drydock-bundled-core',
    enforce: 'pre',
    load(id) {
      const file = id.split('?')[0]!;
      if (WHERE.test(file)) return { code: whereInBundle(bundle, sha256), moduleType: 'ts', map: null };
      if (HOST_FILES.test(file)) return { code: hostFilesInBundle(bundle, readFileSync(file, 'utf8')), moduleType: 'ts', map: null };
      return null;
    },
    generateBundle() {
      // Main reads the workers' copy. Preview's worker is built inside the page's build, which writes the file for both.
      if (bundle === 'main' || bundle === 'preview-worker') return;
      this.emitFile({ type: 'asset', fileName: CORE_FILE_NAME, source: bytes });
    },
  };
}
