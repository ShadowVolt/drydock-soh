// SPDX-License-Identifier: MIT
// Bundles the native mod loader (drydockmods.dll / libdrydockmods.so) from the sibling drydock-mods repo
// (or DRYDOCK_MODS_REPO) into packages/app/resources/mod-loader/plugins/generic/, and mirrors it into
// dist/mod-loader/plugins/generic/ when dist/ exists. Gracefully skips with a notice when no loader binary
// is present so standalone CI builds never fail.
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const scriptDir = dirname(fileURLToPath(import.meta.url));
const appDir = resolve(scriptDir, '..');
const repoRoot = resolve(appDir, '..', '..');
const parentDir = resolve(repoRoot, '..');
const targetSubdir = join('plugins', 'generic');
const resourcesRoot = join(appDir, 'resources', 'mod-loader');
const targetDir = join(resourcesRoot, targetSubdir);
const distRoot = join(appDir, 'dist', 'mod-loader');
const distDir = join(distRoot, targetSubdir);
const loaderNames = ['drydockmods.dll', 'libdrydockmods.so'];

function findSourcePluginDir() {
  const candidates = [
    process.env.DRYDOCK_MODS_REPO ? join(resolve(process.env.DRYDOCK_MODS_REPO), 'hook', 'build', targetSubdir) : null,
    join(parentDir, 'w3-mods-outline', 'hook', 'build', targetSubdir),
    join(parentDir, 'drydock-mods', 'hook', 'build', targetSubdir),
  ].filter(Boolean);
  for (const dir of candidates) {
    if (existsSync(dir) && loaderNames.some((n) => existsSync(join(dir, n)))) {
      return dir;
    }
  }
  return null;
}

function readAppVersion() {
  const pkg = JSON.parse(readFileSync(join(appDir, 'package.json'), 'utf8'));
  return typeof pkg.version === 'string' ? pkg.version : '0.0.0';
}

const defaultSupportedBuilds = {
  win32: ['0x6B2B0B16'],
  linux: [],
};

function readSupportedBuilds() {
  const parseList = (raw, fallback) =>
    raw !== undefined
      ? raw
          .split(',')
          .map((s) => s.trim())
          .filter(Boolean)
      : fallback;
  return {
    win32: parseList(process.env.DRYDOCK_SUPPORTED_WIN32_BUILDS, defaultSupportedBuilds.win32),
    linux: parseList(process.env.DRYDOCK_SUPPORTED_LINUX_BUILDS, defaultSupportedBuilds.linux),
  };
}

function writeLoaderSidecar(pluginDir, sidecarRoot) {
  const sha256 = {};
  for (const name of loaderNames) {
    const file = join(pluginDir, name);
    if (existsSync(file)) {
      sha256[name] = createHash('sha256').update(readFileSync(file)).digest('hex');
    }
  }
  const meta = {
    version: readAppVersion(),
    api: [1, 3],
    sha256,
    supported_builds: readSupportedBuilds(),
  };
  writeFileSync(join(sidecarRoot, 'loader.json'), `${JSON.stringify(meta, null, 2)}\n`, 'utf8');
}

const sourceDir = findSourcePluginDir();
const copied = [];

if (sourceDir) {
  rmSync(resourcesRoot, { recursive: true, force: true });
  mkdirSync(targetDir, { recursive: true });
  for (const name of loaderNames) {
    const src = join(sourceDir, name);
    if (existsSync(src)) {
      copyFileSync(src, join(targetDir, name));
      copied.push(name);
    }
  }
  console.log(`bundle-mod-loader: copied ${copied.join(', ')} from ${sourceDir} to ${targetDir}`);
} else if (existsSync(targetDir) && loaderNames.some((n) => existsSync(join(targetDir, n)))) {
  console.log(`bundle-mod-loader: no sibling drydock-mods loader found; reusing ${targetDir}`);
} else {
  console.log('bundle-mod-loader: no drydockmods.dll / libdrydockmods.so found; skipping.');
  process.exit(0);
}

writeLoaderSidecar(targetDir, resourcesRoot);

if (existsSync(join(appDir, 'dist'))) {
  rmSync(distRoot, { recursive: true, force: true });
  mkdirSync(distDir, { recursive: true });
  for (const name of loaderNames) {
    const src = join(targetDir, name);
    if (existsSync(src)) copyFileSync(src, join(distDir, name));
  }
  writeLoaderSidecar(distDir, distRoot);
  console.log(`bundle-mod-loader: synced ${targetDir} to ${distDir}`);
}
