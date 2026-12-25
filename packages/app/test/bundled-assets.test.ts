// SPDX-License-Identifier: MIT
// The fonts, textures, pictures, models and icons that the core draws with: every folder it reads is one the build copies
// beside the bundles and the package unpacks, and the pages' own addresses lead to the same copies.
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { expect, it } from 'vitest';
import { moduleIconUrl } from '../src/renderer/systems/module-icons';
import { ASSET_FOLDERS, ASSETS_OUT } from '../vite-assets';
import { hostFilesInBundle } from '../vite-core';

const appDir = fileURLToPath(new URL('..', import.meta.url));
const read = (f: string): string => readFileSync(join(appDir, f), 'utf8');

it('the folders the core reads are those the build copies beside dist/main, and the package unpacks each', () => {
  const code = hostFilesInBundle('doc-worker', read('../core-rs/src/host-files.ts'));
  const folders = [...code.matchAll(/new URL\(`([^`$]*)\$\{/g)].map((m) => join(appDir, 'dist', 'main', m[1]!, '.'));
  expect(folders.sort()).toEqual(ASSET_FOLDERS.map((f) => join(appDir, ASSETS_OUT, f, '.')).sort());
  for (const f of ASSET_FOLDERS) {
    expect(existsSync(join(appDir, '../core-rs/assets', f)), f).toBe(true);
    expect(read('electron-builder.yml')).toContain(`- ${ASSETS_OUT}/${f}/**`);
  }
  for (const cfg of ['vite.main.config.ts', 'vite.worker.config.ts']) expect(read(cfg), cfg).toMatch(/bundledAssets\(\)/);
});

it('a core that reads its files from another place stops the build', () => {
  expect(() => hostFilesInBundle('main', 'new URL(`./elsewhere/${f}`, import.meta.url)')).toThrow(/vite-core/);
});

it("the page's @font-face names the Inter the build copies, at weights 400 to 600", () => {
  const face = /@font-face\s*\{([^}]*)\}/.exec(read('index.html'))?.[1] ?? '';
  expect(face).toMatch(/font-family:\s*'Inter'/);
  expect(face).toMatch(/font-weight:\s*400 600/);
  const src = /src:\s*url\('([^']+)'\)/.exec(face)?.[1];
  // From the built page, dist/renderer/index.html, the address is the copied font.
  expect(join(appDir, 'dist', 'renderer', src!)).toBe(join(appDir, ASSETS_OUT, 'fonts', 'Inter.ttf'));
  expect(existsSync(join(appDir, '../core-rs/assets/fonts/Inter.ttf'))).toBe(true);
});

it("the Systems tab's module pictures are read from the copied pictures, from the page's own folder", () => {
  const url = moduleIconUrl(234)!;
  expect(url).toBe('../assets/pictures/c_CommandAndControlModule.png');
  expect(dirname(join(appDir, 'dist', 'renderer', url))).toBe(join(appDir, ASSETS_OUT, 'pictures'));
  expect(moduleIconUrl(1)).toBeNull();
  expect(moduleIconUrl(null)).toBeNull();
});
