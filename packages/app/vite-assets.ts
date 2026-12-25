// SPDX-License-Identifier: MIT
// What the core draws with: its two fonts, the 129 library textures, the game's own pictures, design models and
// bodies, Drydock's furniture set and Drydock's icon set (packages/core-rs/assets, each folder with its license and README). The core reads them from
// `../assets/<folder>/` beside its own src folder (core-rs/src/host-files.ts). In a bundle in dist/main that is dist/assets, so
// this plugin copies the folders there, and the package unpacks them beside the unpacked workers (electron-builder.yml),
// which read them with plain Node file calls. The pages name some of them by URL, from dist/renderer.
import { cpSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import type { Plugin } from 'vite';

/** Where the build puts them, from the app's folder. */
export const ASSETS_OUT = 'dist/assets';
export const ASSET_FOLDERS = ['fonts', 'textures', 'pictures', 'models', 'bodies', 'icons', 'furniture'] as const;
const at = (p: string): string => fileURLToPath(new URL(p, import.meta.url));

/** The plugin: the folders copied once the bundle is written. */
export function bundledAssets(): Plugin {
  return {
    name: 'drydock-bundled-assets',
    writeBundle() {
      for (const f of ASSET_FOLDERS) cpSync(at(`../core-rs/assets/${f}`), at(`${ASSETS_OUT}/${f}`), { recursive: true });
    },
  };
}
