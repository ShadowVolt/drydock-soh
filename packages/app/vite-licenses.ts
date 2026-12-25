// SPDX-License-Identifier: MIT
// Which node_modules packages each bundle holds, for the third-party notices (scripts/third-party-notices.ts). Each
// build records its own list in dist/licenses/<name>.json; the notices step merges them. Listing what the bundler
// loaded, not everything in node_modules, keeps dev tools that never ship out of the notices.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import type { Plugin } from 'vite';

/** Where the lists go, from the app's folder. */
export const LICENSES_OUT = 'dist/licenses';

const at = (p: string): string => fileURLToPath(new URL(p, import.meta.url));

/**
 * The folder, relative to `nodeModules`, of the package a module id belongs to ("three", "@scope/name",
 * "a/node_modules/b" for a nested copy); null for a module outside node_modules and for virtual modules.
 */
export function packageOf(id: string, nodeModules: string): string | null {
  const file = id.split('?')[0]!.replace(/\\/g, '/');
  const root = nodeModules.replace(/\\/g, '/').replace(/\/+$/, '');
  if (!file.startsWith(`${root}/`)) return null;
  const parts = file.slice(root.length + 1).split('/');
  // The package is the first folder (two when scoped) after the last node_modules segment.
  const nested = parts.lastIndexOf('node_modules');
  const start = nested + 1;
  const first = parts[start];
  if (!first) return null;
  const name = first.startsWith('@') ? parts.slice(start, start + 2) : [first];
  if (name.length === 2 && !name[1]) return null;
  // A file directly in a scope folder or a bare file is no package.
  if (parts.length <= start + name.length) return null;
  return [...parts.slice(0, start), ...name].join('/');
}

/** Records the node_modules packages this bundle holds (name, version, folder) in dist/licenses/<name>.json; workspace packages (@drydock-soh/*) left out. `name` null: its entry's own, for the page's workers, which share one configuration. */
export function bundledPackages(name: string | null, nodeModules: string = at('../../node_modules')): Plugin {
  return {
    name: `drydock-bundled-packages-${name ?? 'workers'}`,
    generateBundle(_options, bundle) {
      const file = name ?? Object.values(bundle).find((c) => c.type === 'chunk' && c.isEntry)?.name;
      if (!file) throw new Error('vite-licenses: a bundle without an entry');
      const found = new Map<string, { name: string; version: string; folder: string }>();
      for (const id of this.getModuleIds()) {
        const folder = packageOf(id, nodeModules);
        if (folder === null || found.has(folder)) continue;
        const json = JSON.parse(readFileSync(join(nodeModules, folder, 'package.json'), 'utf8')) as { name?: string; version?: string };
        if (!json.name || !json.version) throw new Error(`vite-licenses: ${folder}/package.json has no name and version`);
        if (json.name.startsWith('@drydock-soh/')) continue;
        found.set(folder, { name: json.name, version: json.version, folder });
      }
      const packages = [...found.values()].sort((a, b) => a.folder.localeCompare(b.folder));
      const dir = at(LICENSES_OUT);
      mkdirSync(dir, { recursive: true });
      writeFileSync(join(dir, `${file}.json`), `${JSON.stringify({ packages }, null, 2)}\n`);
    },
  };
}
