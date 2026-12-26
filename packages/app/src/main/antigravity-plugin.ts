// SPDX-License-Identifier: MIT
// Manages the toggleable ~/.gemini/config/plugins/drydock/ plugin bundle for Google Antigravity.
// Never edits ~/.gemini/config/config.json: Antigravity auto-discovers plugins in ~/.gemini/config/plugins/<dir>/.
// On Linux AppImages, the 3 launcher files are copied into pluginDir/server/ and mcp_config.json points at APPIMAGE
// so ephemeral /tmp/.mount_... paths never break Antigravity after Drydock exits.
import { createHash, randomBytes } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { mcpJsonEntry, SERVER_NAME } from './mcp-endpoint';

export interface AntigravityPluginOpts {
  readonly home: string;
  readonly packaged: boolean;
  readonly execPath: string;
  readonly launcher: string;
  readonly logoSource: string;
  readonly platform?: NodeJS.Platform;
  readonly appImage?: string | null;
}

export interface AntigravityPluginStatus {
  readonly installed: boolean;
  readonly upToDate: boolean;
  readonly dir: string;
}

const APPIMAGE_FILES = ['drydock-mcp-app.cjs', 'drydock-mcp-app-core.cjs', 'drydock-mcp-app.json'] as const;
const PLUGIN_MANIFEST = {
  name: SERVER_NAME,
  displayName: 'Drydock',
  description: 'Connects Antigravity to the live Drydock spacecraft designer via MCP for modeling hulls, interiors, windows, textures, checks, and renders.',
  logo: 'assets/logo.svg',
  suggestedPrompts: [
    'Inspect the open ship design and run a full readiness check',
    'Render three-quarter and cutaway views of the current spacecraft',
    'Wrap a hull around the current rooms and check for hull issues',
  ],
} as const;

export function antigravityPluginDir(home: string): string {
  return join(home, '.gemini', 'config', 'plugins', SERVER_NAME);
}

function appImagePath(opts: AntigravityPluginOpts): string | null {
  const platform = opts.platform ?? process.platform;
  if (platform !== 'linux') return null;
  const raw = opts.appImage !== undefined ? opts.appImage : process.env.APPIMAGE;
  return raw !== undefined && raw !== null && raw !== '' ? raw : null;
}

function expectedPluginJson(): string {
  return `${JSON.stringify(PLUGIN_MANIFEST, null, 2)}\n`;
}

function expectedMcpConfig(opts: AntigravityPluginOpts): string {
  const dir = antigravityPluginDir(opts.home);
  const img = appImagePath(opts);
  const entry =
    img !== null
      ? mcpJsonEntry({ packaged: true, execPath: img, launcher: join(dir, 'server', 'drydock-mcp-app.cjs') })
      : mcpJsonEntry({ packaged: opts.packaged, execPath: opts.execPath, launcher: opts.launcher });
  return `${entry}\n`;
}

function sha256Of(file: string): string | null {
  try {
    return createHash('sha256').update(readFileSync(file)).digest('hex');
  } catch {
    return null;
  }
}

function readJson(file: string): unknown {
  try {
    return JSON.parse(readFileSync(file, 'utf8'));
  } catch {
    return null;
  }
}

function writeAtomic(file: string, data: string | Buffer): void {
  mkdirSync(dirname(file), { recursive: true });
  const tmp = `${file}.${randomBytes(6).toString('hex')}.tmp`;
  try {
    writeFileSync(tmp, data, { flag: 'wx' });
    renameSync(tmp, file);
  } catch (e) {
    rmSync(tmp, { force: true });
    throw e;
  }
}

function sameJson(actual: unknown, expectedText: string): boolean {
  try {
    return JSON.stringify(actual) === JSON.stringify(JSON.parse(expectedText));
  } catch {
    return false;
  }
}

export function antigravityPluginStatus(opts: AntigravityPluginOpts): AntigravityPluginStatus {
  const dir = antigravityPluginDir(opts.home);
  const manifest = readJson(join(dir, 'plugin.json'));
  if (manifest === null || typeof manifest !== 'object' || Array.isArray(manifest) || (manifest as { name?: unknown }).name !== SERVER_NAME) {
    return { installed: false, upToDate: false, dir };
  }
  const mcp = readJson(join(dir, 'mcp_config.json'));
  if (mcp === null || typeof mcp !== 'object' || Array.isArray(mcp)) {
    return { installed: false, upToDate: false, dir };
  }
  let upToDate = sameJson(manifest, expectedPluginJson()) && sameJson(mcp, expectedMcpConfig(opts));
  if (upToDate) {
    const destLogo = sha256Of(join(dir, 'assets', 'logo.svg'));
    if (destLogo === null) {
      upToDate = false;
    } else {
      const srcLogo = sha256Of(opts.logoSource);
      if (srcLogo !== null && srcLogo !== destLogo) upToDate = false;
    }
  }
  if (upToDate && appImagePath(opts) !== null) {
    const srcDir = dirname(opts.launcher);
    const dstDir = join(dir, 'server');
    for (const file of APPIMAGE_FILES) {
      const srcHash = sha256Of(join(srcDir, file));
      if (srcHash === null) {
        if (file !== 'drydock-mcp-app.json') {
          upToDate = false;
          break;
        }
        continue;
      }
      if (sha256Of(join(dstDir, file)) !== srcHash) {
        upToDate = false;
        break;
      }
    }
  }
  return { installed: true, upToDate, dir };
}

export function installAntigravityPlugin(opts: AntigravityPluginOpts): { dir: string } {
  const dir = antigravityPluginDir(opts.home);
  mkdirSync(dir, { recursive: true });
  if (appImagePath(opts) !== null) {
    const srcDir = dirname(opts.launcher);
    const dstDir = join(dir, 'server');
    mkdirSync(dstDir, { recursive: true });
    for (const file of APPIMAGE_FILES) {
      const src = join(srcDir, file);
      if (!existsSync(src)) {
        if (file !== 'drydock-mcp-app.json') throw new Error(`Missing launcher file for Antigravity plugin: ${file}`);
        continue;
      }
      writeAtomic(join(dstDir, file), readFileSync(src));
    }
  }
  writeAtomic(join(dir, 'assets', 'logo.svg'), readFileSync(opts.logoSource));
  writeAtomic(join(dir, 'plugin.json'), expectedPluginJson());
  writeAtomic(join(dir, 'mcp_config.json'), expectedMcpConfig(opts));
  return { dir };
}

export function removeAntigravityPlugin(opts: { home: string }): boolean {
  const dir = antigravityPluginDir(opts.home);
  const manifest = readJson(join(dir, 'plugin.json'));
  if (manifest === null || typeof manifest !== 'object' || Array.isArray(manifest) || (manifest as { name?: unknown }).name !== SERVER_NAME) {
    return false;
  }
  rmSync(dir, { recursive: true, force: true });
  return true;
}
