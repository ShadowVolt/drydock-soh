// SPDX-License-Identifier: MIT
// Managed mods directory lifecycle, settings persistence, atomic zip archive install, log helpers, and PE/ELF client build readiness reader.
import { createHash, randomUUID } from 'node:crypto';
import { access, appendFile, chmod, copyFile, mkdir, readdir, readFile, rename, rm, stat, writeFile } from 'node:fs/promises';
import { homedir } from 'node:os';
import { join, posix } from 'node:path';
import { inflateRawSync } from 'node:zlib';
import { API_VERSION } from '../shared/mods/layout';
import { compareSemver, parseSemver, type ModManifest } from '../shared/mods/protocol';
import { writeFileAtomic } from './file-guard';
import { checkMod, DISPLAY_KIND_RE, FILE_RE, ID_RE, isModEnabled, MAX_MANIFEST_BYTES, readDisplaysJson, readManifest, readModelsJson, readModFeatureMetadata, sha256Hex, TRUSTED_MOD_KEYS, verifyBytesSignature, verifyBytesSignatureTrusted, VERSION_RE, type TrustedModKey } from './mods';
export { isModEnabled };
import { readCachedIndex, type CuratedHookRelease, type CuratedIndexEntry } from './mods-index';

export interface ManagedModSettings {
  readonly off: readonly string[];
  readonly on?: readonly string[];
  readonly servers: readonly string[];
  readonly options: Readonly<Record<string, Readonly<Record<string, string>>>>;
  readonly devFolders?: readonly string[];
  readonly clientBinaryPath?: string;
  readonly displayOwners?: Readonly<Record<string, string>>;
  readonly hideUnnamedSystems?: boolean;
  readonly useXwayland?: boolean;
}

/** Returns standard OpenShores executable candidate paths for the given platform (read-only lookup). */
export function defaultClientBinaryCandidates(
  env: NodeJS.ProcessEnv = process.env,
  platform: NodeJS.Platform = process.platform,
  home: string = homedir(),
): readonly string[] {
  if (platform === 'win32') {
    const localAppData = env['LOCALAPPDATA'] || join(home, 'AppData', 'Local');
    const programFiles = env['ProgramFiles'] || 'C:\\Program Files';
    const programFilesX86 = env['ProgramFiles(x86)'];
    const out = [
      join(localAppData, 'OpenShores', 'OpenShores.exe'),
      join(localAppData, 'Programs', 'OpenShores', 'OpenShores.exe'),
      join(programFiles, 'OpenShores', 'OpenShores.exe'),
    ];
    if (programFilesX86 && programFilesX86.trim() !== '') {
      out.push(join(programFilesX86, 'OpenShores', 'OpenShores.exe'));
    }
    out.push(join(home, 'OpenShores', 'OpenShores.exe'));
    return out;
  }
  const xdgDataHome = env['XDG_DATA_HOME'] || join(home, '.local', 'share');
  return [
    join(home, 'OpenShores', 'bin', 'OpenShores'),
    join(home, 'OpenShores', 'OpenShores'),
    join(xdgDataHome, 'OpenShores', 'bin', 'OpenShores'),
    join(xdgDataHome, 'OpenShores', 'OpenShores'),
    '/opt/OpenShores/bin/OpenShores',
    '/opt/OpenShores/OpenShores',
    '/usr/local/bin/OpenShores',
    '/usr/bin/OpenShores',
  ];
}

/** Detects the first existing OpenShores executable in standard install locations (read-only). */
export async function detectDefaultClientBinary(
  env: NodeJS.ProcessEnv = process.env,
  platform: NodeJS.Platform = process.platform,
  home: string = homedir(),
): Promise<string | null> {
  for (const candidate of defaultClientBinaryCandidates(env, platform, home)) {
    try {
      const st = await stat(candidate);
      if (st.isFile()) return candidate;
    } catch {
      // Keep checking remaining candidates.
    }
  }
  return null;
}

export interface DevFolderValidationResult {
  readonly folder: string;
  readonly status: 'ok' | 'unsigned' | 'error';
  readonly id?: string;
  readonly name?: string;
  readonly version?: string;
  readonly kind?: ModManifest['kind'];
  readonly pack_type?: ModManifest['pack_type'];
  readonly manifest?: ModManifest;
  readonly errors: readonly string[];
}

export interface ClientBuildInfo {
  readonly platform: 'win32' | 'linux';
  readonly md5: string;
  readonly stampOrBuildId: string;
}

export interface ManagedModItem {
  readonly id: string;
  readonly dir: string;
  readonly manifest: ModManifest | null;
  readonly signed: boolean;
  readonly signer?: string;
  readonly broken: string | null;
  readonly enabled: boolean;
  readonly options: Readonly<Record<string, string>>;
  readonly source?: 'kit' | 'managed' | 'dev';
}

export interface ZipReadLimits {
  readonly maxArchiveBytes?: number;
  readonly maxUnpackedBytes?: number;
  readonly maxEntries?: number;
}

export interface InstallArchiveOptions {
  readonly managedDir?: string;
  readonly publicKey?: string | readonly TrustedModKey[];
  readonly requireSigned?: boolean;
  readonly allowDowngrade?: boolean;
}

export interface InstalledHookMeta {
  readonly version: string;
  readonly sha256: string;
  readonly source: 'bundled' | 'catalog';
}

export interface InstallCatalogEntryOptions {
  readonly managedDir?: string;
  readonly publicKey?: string | readonly TrustedModKey[];
  readonly fetchBytes?: (url: string, maxBytes: number) => Promise<Uint8Array>;
}

export interface InstallCatalogEntryResult {
  readonly ok: boolean;
  readonly id?: string;
  readonly version?: string;
  readonly previousVersion?: string;
  readonly reason?: string;
}

const DEFAULT_MAX_ARCHIVE_BYTES = 25 * 1024 * 1024;
const DEFAULT_MAX_UNPACKED_BYTES = 64 * 1024 * 1024;
const DEFAULT_MAX_ENTRIES = 512;
const MAX_SETTINGS_BYTES = 1024 * 1024;

/** Standard IEEE 802.3 CRC-32 table (polynomial 0xEDB88320). */
const CRC32_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let i = 0; i < 256; i++) {
    let c = i;
    for (let j = 0; j < 8; j++) {
      c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    table[i] = c >>> 0;
  }
  return table;
})();

export function crc32(bytes: Uint8Array): number {
  let c = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) {
    c = CRC32_TABLE[(c ^ bytes[i]!) & 0xff]! ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

/**
 * Resolves Drydock's managed mods store directory:
 * - `DRYDOCK_MODS_DIR` env override when non-empty
 * - `%LOCALAPPDATA%\Drydock\mods` on Windows
 * - `$XDG_DATA_HOME/drydock/mods` (default `~/.local/share/drydock/mods`) on Linux/other
 */
export function managedModsDir(env: NodeJS.ProcessEnv = process.env, platform: NodeJS.Platform = process.platform): string {
  const override = env['DRYDOCK_MODS_DIR'];
  if (override && override.trim() !== '') return override;
  if (platform === 'win32') {
    const base = env['LOCALAPPDATA'] || join(homedir(), 'AppData', 'Local');
    return join(base, 'Drydock', 'mods');
  }
  const base = env['XDG_DATA_HOME'] || join(homedir(), '.local', 'share');
  return join(base, 'drydock', 'mods');
}

export const pluginsDir = (dir = managedModsDir()): string => join(dir, 'plugins', 'generic');
export const managedModsSubdir = (dir = managedModsDir()): string => join(dir, 'mods');
export const archiveCacheDir = (dir = managedModsDir()): string => join(dir, 'cache');
export function archiveCachePath(id: string, version: string, dir = managedModsDir()): string {
  if (!ID_RE.test(id)) throw new Error(`Invalid mod ID for archive cache: "${id}"`);
  if (!VERSION_RE.test(version)) throw new Error(`Invalid mod version for archive cache: "${version}"`);
  return join(archiveCacheDir(dir), `${id}-${version}.zip`);
}
export const modsSettingsPath = (dir = managedModsDir()): string => join(dir, 'mods.json');
export const indexCachePath = (dir = managedModsDir()): string => join(dir, 'index-cache.json');
export const modsLogPath = (dir = managedModsDir()): string => join(dir, 'mods.log');

export function hookPluginFileName(platform: NodeJS.Platform = process.platform): string {
  return platform === 'win32' ? 'drydockmods.dll' : 'libdrydockmods.so';
}

export function hookPluginPath(dir = managedModsDir(), platform: NodeJS.Platform = process.platform): string {
  return join(pluginsDir(dir), hookPluginFileName(platform));
}

export async function hookPluginExists(dir = managedModsDir(), platform: NodeJS.Platform = process.platform): Promise<boolean> {
  try {
    const st = await stat(hookPluginPath(dir, platform));
    return st.isFile() && st.size > 0;
  } catch {
    return false;
  }
}

const MAX_HOOK_BYTES = 52_428_800;
const MAX_CATALOG_ENTRY_BYTES = 26_214_400;
const SHA256_HEX_RE = /^[0-9a-f]{64}$/i;

export const installedHookMetaPath = (dir = managedModsDir()): string => join(pluginsDir(dir), 'loader.json');

/** Returns lowercase SHA-256 of the installed mod loader plugin, or null when missing/empty. */
export async function readHookSha256(dir = managedModsDir(), platform: NodeJS.Platform = process.platform): Promise<string | null> {
  try {
    const data = await readFile(hookPluginPath(dir, platform));
    if (data.byteLength === 0) return null;
    return sha256Hex(new Uint8Array(data));
  } catch {
    return null;
  }
}

/** Reads installed loader metadata from `<dir>/plugins/generic/loader.json`, or null when missing/invalid or binary absent. */
export async function readInstalledHookMeta(
  dir = managedModsDir(),
  platform: NodeJS.Platform = process.platform,
): Promise<InstalledHookMeta | null> {
  if (!(await hookPluginExists(dir, platform))) return null;
  try {
    const text = await readFile(installedHookMetaPath(dir), 'utf8');
    const parsed: unknown = JSON.parse(text);
    if (!isObj(parsed)) return null;
    const version = parsed['version'];
    const sha256 = parsed['sha256'];
    const source = parsed['source'];
    if (typeof version !== 'string' || parseSemver(version) === null) return null;
    if (typeof sha256 !== 'string' || !SHA256_HEX_RE.test(sha256)) return null;
    if (source !== 'bundled' && source !== 'catalog') return null;
    return { version, sha256: sha256.toLowerCase(), source };
  } catch {
    return null;
  }
}

/** Returns the installed mod loader semver string, or null when unversioned or missing. */
export async function readInstalledHookVersion(
  dir = managedModsDir(),
  platform: NodeJS.Platform = process.platform,
): Promise<string | null> {
  const meta = await readInstalledHookMeta(dir, platform);
  return meta?.version ?? null;
}

async function writeInstalledHookMeta(dir: string, meta: InstalledHookMeta): Promise<void> {
  await mkdir(pluginsDir(dir), { recursive: true });
  await writeFileAtomic(installedHookMetaPath(dir), Buffer.from(`${JSON.stringify(meta, null, 2)}\n`, 'utf8'));
}

async function readBundledLoaderVersion(bundledDir: string): Promise<string> {
  try {
    const text = await readFile(join(bundledDir, 'loader.json'), 'utf8');
    const parsed: unknown = JSON.parse(text);
    if (isObj(parsed) && typeof parsed['version'] === 'string' && parseSemver(parsed['version']) !== null) {
      return parsed['version'];
    }
  } catch {
    // Fallback when loader.json sidecar is absent (e.g. standalone unit test fixtures).
  }
  return '0.0.0';
}

/** Reads bundled `supported_builds[platform]` from `<bundledDir>/loader.json`, or empty when absent. */
export async function readBundledSupportedBuilds(
  bundledDir?: string | null,
  platform: NodeJS.Platform = process.platform,
): Promise<readonly string[]> {
  if (!bundledDir || bundledDir.trim() === '') return [];
  try {
    const text = await readFile(join(bundledDir, 'loader.json'), 'utf8');
    const parsed: unknown = JSON.parse(text);
    if (!isObj(parsed) || !isObj(parsed['supported_builds'])) return [];
    const key = platform === 'win32' ? 'win32' : 'linux';
    const raw = parsed['supported_builds'][key];
    if (!Array.isArray(raw)) return [];
    return raw.filter((v): v is string => typeof v === 'string' && v.trim() !== '');
  } catch {
    return [];
  }
}

/**
 * Seeds or upgrades the bundled native mod loader into `<dir>/plugins/generic/`.
 * Installs on first run, upgrades legacy pre-versioned loaders (no `loader.json`), upgrades older versions,
 * and updates same-version bundled dev rebuilds when SHA-256 changes.
 * Never downgrades a newer loader or overwrites a catalog-installed loader of the same or newer version.
 */
export async function ensureBundledHook(
  dir = managedModsDir(),
  bundledDir?: string | null,
  platform: NodeJS.Platform = process.platform,
): Promise<boolean> {
  const existingInstalled = await hookPluginExists(dir, platform);
  if (!bundledDir || bundledDir.trim() === '') return existingInstalled;
  const fileName = hookPluginFileName(platform);
  const src = join(bundledDir, 'plugins', 'generic', fileName);
  let data: Buffer;
  try {
    const st = await stat(src);
    if (!st.isFile() || st.size <= 0 || st.size > MAX_HOOK_BYTES) return existingInstalled;
    data = await readFile(src);
  } catch {
    return existingInstalled;
  }

  const bundledSha = sha256Hex(new Uint8Array(data));
  const bundledVersion = await readBundledLoaderVersion(bundledDir);
  const installedSha = existingInstalled ? await readHookSha256(dir, platform) : null;
  const installedMeta = existingInstalled ? await readInstalledHookMeta(dir, platform) : null;

  let shouldInstall = false;
  let actionLabel = 'Installed';
  if (!existingInstalled || installedSha === null) {
    shouldInstall = true;
  } else if (installedMeta === null) {
    if (installedSha !== bundledSha) {
      shouldInstall = true;
      actionLabel = 'Upgraded legacy';
    } else {
      await writeInstalledHookMeta(dir, { version: bundledVersion, sha256: bundledSha, source: 'bundled' }).catch(() => undefined);
      return true;
    }
  } else {
    const cmp = compareSemver(bundledVersion, installedMeta.version);
    if (cmp > 0) {
      shouldInstall = true;
      actionLabel = 'Upgraded';
    } else if (cmp === 0 && installedMeta.source === 'bundled' && installedSha !== bundledSha) {
      shouldInstall = true;
      actionLabel = 'Updated';
    }
  }

  if (!shouldInstall) return true;

  const dest = hookPluginPath(dir, platform);
  await mkdir(pluginsDir(dir), { recursive: true });
  await writeFileAtomic(dest, data);
  if (platform !== 'win32') await chmod(dest, 0o755).catch(() => undefined);
  await writeInstalledHookMeta(dir, { version: bundledVersion, sha256: bundledSha, source: 'bundled' });
  await appendModsLog(
    `${actionLabel} bundled mod loader v${bundledVersion} (${fileName}, ${bundledSha.slice(0, 12)})`,
    dir,
  ).catch(() => undefined);
  return true;
}

/**
 * Seeds or upgrades bundled kit mods from `kitDir` into `<dir>/mods/<id>/` so Play with Mods works out of the box.
 * Repairs broken managed copies, upgrades strictly newer versions, and refreshes same-version rebuilds when the
 * bundled copy is signed by the same signer (or replacing an unsigned copy) and `mod.json` bytes changed.
 * Never downgrades a newer version, never overwrites a different signer's mod, and never touches `mods.json`.
 */
export async function ensureBundledKitMods(
  dir = managedModsDir(),
  kitDir?: string | null,
  publicKey: string | readonly TrustedModKey[] = TRUSTED_MOD_KEYS,
): Promise<readonly string[]> {
  if (!kitDir || kitDir.trim() === '') return [];
  let entries;
  try {
    entries = await readdir(kitDir, { withFileTypes: true });
  } catch (e) {
    if (isMissing(e)) return [];
    throw e;
  }

  const modsRoot = managedModsSubdir(dir);
  const seeded: string[] = [];

  for (const entry of entries) {
    if (!entry.isDirectory()) continue;
    const srcDir = join(kitDir, entry.name);
    const checked = await checkMod(srcDir, publicKey);
    if (checked.is === 'broken') continue;

    let srcManifestBytes: Buffer;
    let srcManifest: ModManifest;
    try {
      srcManifestBytes = await readFile(join(srcDir, 'mod.json'));
      const parsed = readManifest(srcManifestBytes.toString('utf8'));
      if (typeof parsed === 'string' || parsed.id !== entry.name) continue;
      srcManifest = parsed;
    } catch {
      continue;
    }

    const destDir = join(modsRoot, srcManifest.id);
    let destExists = true;
    try {
      const st = await stat(destDir);
      if (!st.isDirectory()) destExists = false;
    } catch (e) {
      if (isMissing(e)) destExists = false;
      else continue;
    }

    let action: string | null = null;
    if (!destExists) {
      action = `Installed bundled mod "${srcManifest.id}" v${srcManifest.version}`;
    } else {
      const dstChecked = await checkMod(destDir, publicKey);
      let dstManifest: ModManifest | null = null;
      let dstManifestBytes: Buffer | null = null;
      try {
        dstManifestBytes = await readFile(join(destDir, 'mod.json'));
        const parsed = readManifest(dstManifestBytes.toString('utf8'));
        if (typeof parsed !== 'string') dstManifest = parsed;
      } catch {
        dstManifest = null;
      }

      if (dstChecked.is === 'broken' || dstManifest === null) {
        action = `Repaired bundled mod "${srcManifest.id}" v${srcManifest.version}`;
      } else {
        const cmp = compareSemver(srcManifest.version, dstManifest.version);
        if (cmp > 0) {
          action = `Upgraded bundled mod "${srcManifest.id}" v${dstManifest.version} -> v${srcManifest.version}`;
        } else if (
          cmp === 0 &&
          checked.is === 'signed' &&
          (dstChecked.is !== 'signed' || dstChecked.signer === checked.signer) &&
          dstManifestBytes !== null &&
          sha256Hex(new Uint8Array(srcManifestBytes)) !== sha256Hex(new Uint8Array(dstManifestBytes))
        ) {
          action = `Updated bundled mod "${srcManifest.id}" v${srcManifest.version}`;
        }
      }
    }

    if (action === null) continue;

    await mkdir(modsRoot, { recursive: true });
    const stageDir = join(modsRoot, `.seed-${srcManifest.id}-${randomUUID()}`);
    try {
      await mkdir(stageDir, { recursive: true });
      const srcFiles = await readdir(srcDir, { withFileTypes: true });
      for (const f of srcFiles) {
        if (!f.isFile()) continue;
        await copyFile(join(srcDir, f.name), join(stageDir, f.name));
      }
      if (destExists) {
        await rm(destDir, { recursive: true, force: true });
      }
      await rename(stageDir, destDir);
      seeded.push(srcManifest.id);
      await appendModsLog(action, dir).catch(() => undefined);
    } catch {
      await rm(stageDir, { recursive: true, force: true }).catch(() => undefined);
    }
  }

  return seeded;
}

/** Verifies size + SHA-256 of a curated hook release and installs it atomically into `<dir>/plugins/generic/`. */
export async function installHookRelease(
  release: CuratedHookRelease,
  bytes: Uint8Array,
  dir = managedModsDir(),
  platform: NodeJS.Platform = process.platform,
): Promise<{ readonly ok: boolean; readonly sha256?: string; readonly reason?: string }> {
  if (!Number.isInteger(release.size) || release.size <= 0 || release.size > MAX_HOOK_BYTES) {
    return { ok: false, reason: 'Invalid mod loader size in catalog.' };
  }
  if (bytes.byteLength !== release.size) {
    return { ok: false, reason: `Mod loader size mismatch (expected ${release.size} bytes, got ${bytes.byteLength}).` };
  }
  const actual = sha256Hex(bytes);
  const expected = release.sha256.toLowerCase();
  if (actual !== expected) {
    return { ok: false, reason: `Mod loader SHA-256 mismatch (expected ${expected.slice(0, 12)}…, got ${actual.slice(0, 12)}…).` };
  }
  const dest = hookPluginPath(dir, platform);
  await mkdir(pluginsDir(dir), { recursive: true });
  await writeFileAtomic(dest, Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength));
  if (platform !== 'win32') await chmod(dest, 0o755).catch(() => undefined);
  await writeInstalledHookMeta(dir, { version: release.version, sha256: actual, source: 'catalog' });
  await appendModsLog(`Installed mod loader v${release.version} (${hookPluginFileName(platform)}, ${actual.slice(0, 12)})`, dir).catch(() => undefined);
  return { ok: true, sha256: actual };
}

async function defaultFetchDownloadBytes(url: string, maxBytes: number, label: string): Promise<Uint8Array> {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`Download failed (HTTP ${res.status}).`);
  const contentLen = Number(res.headers.get('content-length') ?? '0');
  if (Number.isFinite(contentLen) && contentLen > maxBytes) {
    throw new Error(`Downloaded ${label} exceeds size limit.`);
  }
  const buf = new Uint8Array(await res.arrayBuffer());
  if (buf.byteLength > maxBytes) throw new Error(`Downloaded ${label} exceeds size limit.`);
  return buf;
}

async function defaultFetchHookBytes(url: string, maxBytes: number): Promise<Uint8Array> {
  return defaultFetchDownloadBytes(url, maxBytes, 'mod loader');
}

/** Downloads and SHA-256-verifies the latest signed hook release from the cached curated index. */
export async function downloadAndInstallHook(
  dir = managedModsDir(),
  opts: {
    readonly publicHex?: string;
    readonly platform?: NodeJS.Platform;
    readonly fetchBytes?: (url: string, maxBytes: number) => Promise<Uint8Array>;
  } = {},
): Promise<{ readonly ok: boolean; readonly version?: string; readonly sha256?: string; readonly reason?: string }> {
  const platform = opts.platform ?? process.platform;
  const cached = await readCachedIndex(dir, opts.publicHex ?? TRUSTED_MOD_KEYS[0]!.hex);
  const release = platform === 'win32' ? cached?.hooks.win32 : cached?.hooks.linux;
  if (!release) return { ok: false, reason: 'No mod loader update is listed in the cached catalog.' };
  if (!release.url.startsWith('https://')) return { ok: false, reason: 'Mod loader URL must use HTTPS.' };
  let bytes: Uint8Array;
  try {
    bytes = await (opts.fetchBytes ?? defaultFetchHookBytes)(release.url, MAX_HOOK_BYTES);
  } catch (err) {
    return { ok: false, reason: err instanceof Error ? err.message : String(err) };
  }
  const installed = await installHookRelease(release, bytes, dir, platform);
  if (!installed.ok) return installed;
  return { ok: true, version: release.version, ...(installed.sha256 ? { sha256: installed.sha256 } : {}) };
}

/**
 * Strict RFC1918 IPv4 allowlist check: exact dotted quad (no port, no CIDR, no leading zeros, no whitespace).
 * Allows 10.0.0.0/8, 172.16.0.0/12, and 192.168.0.0/16 only.
 */
export function isRfc1918Ipv4(raw: string): boolean {
  if (typeof raw !== 'string') return false;
  const parts = raw.split('.');
  if (parts.length !== 4) return false;
  const octets: number[] = [];
  for (const p of parts) {
    if (!/^(0|[1-9]\d{0,2})$/.test(p)) return false;
    const n = Number(p);
    if (n < 0 || n > 255) return false;
    octets.push(n);
  }
  const [a, b] = octets;
  if (a === 10) return true;
  if (a === 172 && b! >= 16 && b! <= 31) return true;
  if (a === 192 && b === 168) return true;
  return false;
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
const isMissing = (e: unknown): boolean => typeof e === 'object' && e !== null && (e as { code?: unknown }).code === 'ENOENT';

const KNOWN_SETTINGS_KEYS = new Set([
  'off',
  'on',
  'servers',
  'options',
  'devFolders',
  'clientBinaryPath',
  'display_owners',
  'hide_unnamed_systems',
  'useXwayland',
  // Legacy camelCase aliases: stripped on write so unknown-key preservation never duplicates them.
  'displayOwners',
  'hideUnnamedSystems',
]);

const MAX_OPTION_VALUE_LEN = 4096;
const isValidOptionValue = (v: unknown): v is string =>
  typeof v === 'string' && v.length > 0 && v.length <= MAX_OPTION_VALUE_LEN && !v.includes('\0') && !/[\r\n]/.test(v);

/** Reads `mods.json` from the managed mods directory. Missing file yields defaults. */
export async function readManagedSettings(dir = managedModsDir()): Promise<ManagedModSettings> {
  let rawText: string;
  try {
    const buf = await readFile(modsSettingsPath(dir));
    if (buf.byteLength > MAX_SETTINGS_BYTES) return { off: [], servers: [], options: {} };
    rawText = buf.toString('utf8');
  } catch (e) {
    if (isMissing(e)) return { off: [], servers: [], options: {} };
    throw e;
  }
  if (rawText.charCodeAt(0) === 0xfeff) rawText = rawText.slice(1);
  let parsed: unknown;
  try {
    parsed = JSON.parse(rawText);
  } catch {
    return { off: [], servers: [], options: {} };
  }
  if (!isObj(parsed)) return { off: [], servers: [], options: {} };

  const offSet = new Set<string>();
  if (Array.isArray(parsed['off'])) {
    for (const item of parsed['off']) {
      if (typeof item === 'string' && ID_RE.test(item)) offSet.add(item);
    }
  }

  const onSet = new Set<string>();
  if (Array.isArray(parsed['on'])) {
    for (const item of parsed['on']) {
      if (typeof item === 'string' && ID_RE.test(item)) onSet.add(item);
    }
  }

  const serversSet = new Set<string>();
  if (Array.isArray(parsed['servers'])) {
    for (const item of parsed['servers']) {
      if (typeof item === 'string' && isRfc1918Ipv4(item)) serversSet.add(item);
    }
  }

  const options: Record<string, Record<string, string>> = {};
  if (isObj(parsed['options'])) {
    for (const [modId, rawOpts] of Object.entries(parsed['options'])) {
      if (!ID_RE.test(modId) || !isObj(rawOpts)) continue;
      const clean: Record<string, string> = {};
      for (const [optId, optVal] of Object.entries(rawOpts)) {
        if (ID_RE.test(optId) && isValidOptionValue(optVal)) clean[optId] = optVal;
      }
      if (Object.keys(clean).length > 0) options[modId] = clean;
    }
  }

  const devFolders: string[] = [];
  const devSeen = new Set<string>();
  if (Array.isArray(parsed['devFolders'])) {
    for (const item of parsed['devFolders']) {
      if (typeof item !== 'string') continue;
      const trimmed = item.trim();
      if (trimmed === '' || trimmed.includes('\0') || devSeen.has(trimmed)) continue;
      devSeen.add(trimmed);
      devFolders.push(trimmed);
      if (devFolders.length >= 64) break;
    }
  }

  const rawClient = parsed['clientBinaryPath'];
  const clientBinaryPath =
    typeof rawClient === 'string' && rawClient.trim() !== '' && !rawClient.includes('\0')
      ? rawClient.trim()
      : undefined;

  const rawDisplayOwners = isObj(parsed['display_owners'])
    ? parsed['display_owners']
    : isObj(parsed['displayOwners'])
      ? parsed['displayOwners']
      : undefined;
  const displayOwners: Record<string, string> = {};
  if (rawDisplayOwners) {
    for (const [kind, ownerId] of Object.entries(rawDisplayOwners)) {
      if (DISPLAY_KIND_RE.test(kind) && typeof ownerId === 'string' && ID_RE.test(ownerId)) {
        displayOwners[kind] = ownerId;
      }
    }
  }

  const rawHideUnnamed = typeof parsed['hide_unnamed_systems'] === 'boolean'
    ? parsed['hide_unnamed_systems']
    : typeof parsed['hideUnnamedSystems'] === 'boolean'
      ? parsed['hideUnnamedSystems']
      : undefined;
  const hideUnnamedSystems = rawHideUnnamed === true ? true : undefined;
  const useXwayland = parsed['useXwayland'] === true ? true : undefined;

  return {
    off: [...offSet],
    ...(onSet.size > 0 ? { on: [...onSet] } : {}),
    servers: [...serversSet],
    options,
    ...(devFolders.length > 0 ? { devFolders } : {}),
    ...(clientBinaryPath !== undefined ? { clientBinaryPath } : {}),
    ...(Object.keys(displayOwners).length > 0 ? { displayOwners } : {}),
    ...(hideUnnamedSystems !== undefined ? { hideUnnamedSystems } : {}),
    ...(useXwayland !== undefined ? { useXwayland } : {}),
  };
}

/** Validates and atomically writes `mods.json`, preserving unknown top-level keys. Rejects non-RFC1918 server addresses and invalid IDs. */
export async function writeManagedSettings(settings: ManagedModSettings, dir = managedModsDir()): Promise<void> {
  const off: string[] = [];
  const offSeen = new Set<string>();
  for (const id of settings.off) {
    if (!ID_RE.test(id)) throw new Error(`Invalid mod ID in off list: "${id}"`);
    if (!offSeen.has(id)) {
      offSeen.add(id);
      off.push(id);
    }
  }

  const on: string[] = [];
  if (settings.on !== undefined) {
    const onSeen = new Set<string>();
    for (const id of settings.on) {
      if (!ID_RE.test(id)) throw new Error(`Invalid mod ID in on list: "${id}"`);
      if (!onSeen.has(id)) {
        onSeen.add(id);
        on.push(id);
      }
    }
  }

  const servers: string[] = [];
  const serverSeen = new Set<string>();
  for (const ip of settings.servers) {
    if (!isRfc1918Ipv4(ip)) {
      throw new Error(`Server allowlist only accepts RFC1918 private IPv4 addresses (10.x, 172.16-31.x, 192.168.x): "${ip}"`);
    }
    if (!serverSeen.has(ip)) {
      serverSeen.add(ip);
      servers.push(ip);
    }
  }

  const options: Record<string, Record<string, string>> = {};
  for (const [modId, rawOpts] of Object.entries(settings.options)) {
    if (!ID_RE.test(modId)) throw new Error(`Invalid mod ID in options: "${modId}"`);
    const clean: Record<string, string> = {};
    for (const [optId, val] of Object.entries(rawOpts)) {
      if (!ID_RE.test(optId)) throw new Error(`Invalid option ID "${optId}" for mod "${modId}"`);
      if (val === '') continue;
      if (!isValidOptionValue(val)) throw new Error(`Invalid option value "${val}" for "${modId}.${optId}"`);
      clean[optId] = val;
    }
    if (Object.keys(clean).length > 0) options[modId] = clean;
  }

  const devFolders: string[] = [];
  if (settings.devFolders !== undefined) {
    const devSeen = new Set<string>();
    for (const raw of settings.devFolders) {
      if (typeof raw !== 'string') throw new Error('devFolders entries must be strings');
      const trimmed = raw.trim();
      if (trimmed === '' || trimmed.includes('\0')) throw new Error(`Invalid dev folder path: "${raw}"`);
      if (!devSeen.has(trimmed)) {
        devSeen.add(trimmed);
        devFolders.push(trimmed);
      }
    }
    if (devFolders.length > 64) throw new Error('devFolders cannot exceed 64 entries');
  }

  let clientBinaryPath: string | undefined;
  if (settings.clientBinaryPath !== undefined) {
    const trimmed = settings.clientBinaryPath.trim();
    if (trimmed.includes('\0')) throw new Error('Invalid clientBinaryPath');
    if (trimmed !== '') clientBinaryPath = trimmed;
  }

  const displayOwners: Record<string, string> = {};
  if (settings.displayOwners !== undefined) {
    for (const [kind, ownerId] of Object.entries(settings.displayOwners)) {
      if (!DISPLAY_KIND_RE.test(kind)) throw new Error(`Invalid display kind in displayOwners: "${kind}"`);
      if (!ID_RE.test(ownerId)) throw new Error(`Invalid mod ID "${ownerId}" for display owner "${kind}"`);
      displayOwners[kind] = ownerId;
    }
  }

  const hideUnnamedSystems = settings.hideUnnamedSystems === true ? true : undefined;
  const useXwayland = settings.useXwayland === true ? true : undefined;

  // Preserve unknown top-level keys written by the in-game settings tab or newer hosts.
  const preserved: Record<string, unknown> = {};
  try {
    const existingBuf = await readFile(modsSettingsPath(dir));
    if (existingBuf.byteLength <= MAX_SETTINGS_BYTES) {
      let existingText = existingBuf.toString('utf8');
      if (existingText.charCodeAt(0) === 0xfeff) existingText = existingText.slice(1);
      const parsed: unknown = JSON.parse(existingText);
      if (isObj(parsed)) {
        for (const [k, v] of Object.entries(parsed)) {
          if (!KNOWN_SETTINGS_KEYS.has(k)) preserved[k] = v;
        }
      }
    }
  } catch {
    // Ignore missing or unreadable existing settings file.
  }

  await mkdir(dir, { recursive: true });
  const body = {
    ...preserved,
    off,
    ...(on.length > 0 ? { on } : {}),
    servers,
    options,
    ...(devFolders.length > 0 ? { devFolders } : {}),
    ...(clientBinaryPath !== undefined ? { clientBinaryPath } : {}),
    ...(Object.keys(displayOwners).length > 0 ? { display_owners: displayOwners } : {}),
    ...(hideUnnamedSystems !== undefined ? { hide_unnamed_systems: hideUnnamedSystems } : {}),
    ...(useXwayland !== undefined ? { useXwayland } : {}),
  };
  const payload = Buffer.from(`${JSON.stringify(body, null, 2)}\n`, 'utf8');
  await writeFileAtomic(modsSettingsPath(dir), payload);
}

/** Validates and normalizes a ZIP entry path, rejecting absolute paths, drive letters, NUL bytes, and `..` traversal. */
function safeZipEntryPath(rawName: string): { path: string; isDir: boolean } {
  if (rawName.includes('\0')) throw new Error('zip entry contains NUL byte');
  const isDir = rawName.endsWith('/') || rawName.endsWith('\\');
  const slashed = rawName.replaceAll('\\', '/');
  if (slashed.startsWith('/') || /^[A-Za-z]:/.test(slashed) || slashed.includes(':')) {
    throw new Error(`zip entry path is unsafe: "${rawName}"`);
  }
  const parts = slashed.split('/');
  const kept: string[] = [];
  for (const part of parts) {
    if (part === '' || part === '.') continue;
    if (part === '..') throw new Error(`zip entry escapes staging directory: "${rawName}"`);
    kept.push(part);
  }
  if (kept.length === 0) return { path: '', isDir: true };
  const normalized = posix.normalize(kept.join('/'));
  if (normalized === '' || normalized === '.' || normalized === '..' || normalized.startsWith('../') || normalized.startsWith('/')) {
    throw new Error(`zip entry escapes staging directory: "${rawName}"`);
  }
  return { path: normalized, isDir };
}

/**
 * Strict, zero-dependency ZIP archive reader supporting stored (0) and deflated (8) entries only.
 * Rejects zip-slip (`../`), absolute paths, symlinks, encrypted entries, CRC mismatches, and size/count bombs.
 */
export function parseZipArchive(zipBytes: Uint8Array, limits: ZipReadLimits = {}): Map<string, Uint8Array> {
  const maxArchiveBytes = limits.maxArchiveBytes ?? DEFAULT_MAX_ARCHIVE_BYTES;
  const maxUnpackedBytes = limits.maxUnpackedBytes ?? DEFAULT_MAX_UNPACKED_BYTES;
  const maxEntries = limits.maxEntries ?? DEFAULT_MAX_ENTRIES;

  if (zipBytes.byteLength > maxArchiveBytes) {
    throw new Error(`archive exceeds maximum size (${maxArchiveBytes} bytes)`);
  }
  if (zipBytes.byteLength < 22) {
    throw new Error('archive is too small to be a valid ZIP file');
  }

  const buf = Buffer.from(zipBytes.buffer, zipBytes.byteOffset, zipBytes.byteLength);

  // Locate End of Central Directory (EOCD) signature 0x06054b50 within last 65557 bytes.
  const minEocd = Math.max(0, buf.length - 65557);
  let eocdOffset = -1;
  for (let i = buf.length - 22; i >= minEocd; i--) {
    if (buf.readUInt32LE(i) === 0x06054b50) {
      const commentLen = buf.readUInt16LE(i + 20);
      if (i + 22 + commentLen === buf.length) {
        eocdOffset = i;
        break;
      }
    }
  }
  if (eocdOffset < 0) throw new Error('ZIP end-of-central-directory record not found');

  const diskNo = buf.readUInt16LE(eocdOffset + 4);
  const cdDisk = buf.readUInt16LE(eocdOffset + 6);
  const entryCount = buf.readUInt16LE(eocdOffset + 10);
  const cdSize = buf.readUInt32LE(eocdOffset + 12);
  const cdOffset = buf.readUInt32LE(eocdOffset + 16);

  if (diskNo !== 0 || cdDisk !== 0) throw new Error('multi-disk ZIP archives are not supported');
  if (entryCount > maxEntries) throw new Error(`ZIP archive has too many entries (${entryCount} > ${maxEntries})`);
  if (cdOffset + cdSize > eocdOffset) throw new Error('ZIP central directory bounds are invalid');

  const files = new Map<string, Uint8Array>();
  let totalUnpacked = 0;
  let pos = cdOffset;

  for (let i = 0; i < entryCount; i++) {
    if (pos + 46 > cdOffset + cdSize || buf.readUInt32LE(pos) !== 0x02014b50) {
      throw new Error('ZIP central directory entry is corrupted');
    }
    const flags = buf.readUInt16LE(pos + 8);
    const method = buf.readUInt16LE(pos + 10);
    const expectedCrc = buf.readUInt32LE(pos + 16);
    const compressedSize = buf.readUInt32LE(pos + 20);
    const uncompressedSize = buf.readUInt32LE(pos + 24);
    const nameLen = buf.readUInt16LE(pos + 28);
    const extraLen = buf.readUInt16LE(pos + 30);
    const commentLen = buf.readUInt16LE(pos + 32);
    const externalAttrs = buf.readUInt32LE(pos + 38);
    const localHeaderOffset = buf.readUInt32LE(pos + 42);
    const nameStart = pos + 46;
    const nameEnd = nameStart + nameLen;
    if (nameEnd + extraLen + commentLen > cdOffset + cdSize) {
      throw new Error('ZIP central directory entry extends past directory end');
    }

    const rawName = buf.subarray(nameStart, nameEnd).toString('utf8');
    pos = nameEnd + extraLen + commentLen;

    const { path: safePath, isDir } = safeZipEntryPath(rawName);
    // Reject symlinks recorded in POSIX file mode bits.
    const unixMode = (externalAttrs >>> 16) & 0o170000;
    if (unixMode === 0o120000) throw new Error(`ZIP archive contains a symbolic link: "${rawName}"`);
    if (isDir) continue;

    if ((flags & 0x01) !== 0) throw new Error(`ZIP entry is encrypted: "${rawName}"`);
    if (method !== 0 && method !== 8) throw new Error(`unsupported ZIP compression method (${method}) for "${rawName}"`);
    if (files.has(safePath)) throw new Error(`duplicate ZIP entry: "${safePath}"`);

    if (localHeaderOffset + 30 > buf.length || buf.readUInt32LE(localHeaderOffset) !== 0x04034b50) {
      throw new Error(`ZIP local header is invalid for "${safePath}"`);
    }
    const localNameLen = buf.readUInt16LE(localHeaderOffset + 26);
    const localExtraLen = buf.readUInt16LE(localHeaderOffset + 28);
    const dataStart = localHeaderOffset + 30 + localNameLen + localExtraLen;
    const dataEnd = dataStart + compressedSize;
    if (dataEnd > cdOffset) throw new Error(`ZIP entry data extends out of bounds: "${safePath}"`);

    totalUnpacked += uncompressedSize;
    if (totalUnpacked > maxUnpackedBytes) {
      throw new Error(`ZIP archive unpacked size exceeds limit (${maxUnpackedBytes} bytes)`);
    }

    const compressed = buf.subarray(dataStart, dataEnd);
    let data: Uint8Array;
    if (method === 0) {
      data = new Uint8Array(compressed);
    } else {
      const remaining = maxUnpackedBytes - (totalUnpacked - uncompressedSize);
      const inflated = inflateRawSync(compressed, { maxOutputLength: Math.min(uncompressedSize + 1, remaining + 1) });
      data = new Uint8Array(inflated);
    }
    if (data.byteLength !== uncompressedSize) {
      throw new Error(`ZIP entry size mismatch for "${safePath}"`);
    }
    if (crc32(data) !== expectedCrc) {
      throw new Error(`ZIP entry CRC-32 mismatch for "${safePath}"`);
    }
    files.set(safePath, data);
  }

  return files;
}

/**
 * Strips an optional single enclosing top-level folder (e.g. `my-mod/mod.json` -> `mod.json`).
 * Rejects archives with nested subdirectories inside the mod folder.
 */
export function normalizeModArchiveEntries(entries: ReadonlyMap<string, Uint8Array>): Map<string, Uint8Array> {
  if (entries.size === 0) throw new Error('archive is empty');
  const keys = [...entries.keys()];
  const hasRootManifest = entries.has('mod.json');
  const out = new Map<string, Uint8Array>();

  if (hasRootManifest) {
    for (const [k, v] of entries) {
      if (k.includes('/')) throw new Error(`unexpected nested path in mod archive: "${k}"`);
      out.set(k, v);
    }
    return out;
  }

  const prefixes = new Set<string>();
  for (const k of keys) {
    const slash = k.indexOf('/');
    if (slash < 0) throw new Error(`missing mod.json at archive root and unexpected file "${k}"`);
    prefixes.add(k.slice(0, slash));
  }
  if (prefixes.size !== 1) throw new Error('mod archive must contain mod.json at root or inside a single folder');
  const prefix = `${[...prefixes][0]!}/`;
  for (const [k, v] of entries) {
    const rel = k.slice(prefix.length);
    if (rel === '' || rel.includes('/')) throw new Error(`unexpected nested path in mod archive: "${k}"`);
    out.set(rel, v);
  }
  if (!out.has('mod.json')) throw new Error('mod archive is missing mod.json');
  return out;
}

/**
 * Installs a mod or asset pack archive atomically into `<managedDir>/mods/<id>`.
 * Verifies SHA-256 (when supplied), rejects zip-slip/symlinks/broken mods, and checks API compatibility.
 */
export async function installArchive(
  zipBytes: Uint8Array,
  expectedSha256: string | null,
  opts: InstallArchiveOptions = {},
): Promise<string> {
  if (expectedSha256 !== null) {
    const normalized = expectedSha256.trim().toLowerCase();
    if (!/^[0-9a-f]{64}$/.test(normalized)) throw new Error('expected SHA-256 must be 64 hex characters');
    const actual = sha256Hex(zipBytes);
    if (actual !== normalized) {
      throw new Error(`archive SHA-256 mismatch (expected ${normalized}, got ${actual})`);
    }
  }

  const rawEntries = parseZipArchive(zipBytes);
  const files = normalizeModArchiveEntries(rawEntries);
  const manifestBytes = files.get('mod.json');
  if (!manifestBytes) throw new Error('archive is missing mod.json');
  const manifest = readManifest(Buffer.from(manifestBytes).toString('utf8'));
  if (typeof manifest === 'string') throw new Error(`invalid mod.json: ${manifest}`);
  if (manifest.api[0] !== API_VERSION[0] || manifest.api[1] > API_VERSION[1]) {
    throw new Error(`API ${manifest.api[0]}.${manifest.api[1]} is not supported (host is ${API_VERSION[0]}.${API_VERSION[1]})`);
  }

  const dir = opts.managedDir ?? managedModsDir();
  const publicKey = opts.publicKey ?? TRUSTED_MOD_KEYS;
  const modsRoot = managedModsSubdir(dir);
  const stageRoot = join(dir, `.staging-${randomUUID()}`);
  const stageMod = join(stageRoot, manifest.id);
  const targetDir = join(modsRoot, manifest.id);
  const backupDir = join(dir, `.backup-${manifest.id}-${randomUUID()}`);

  await mkdir(stageMod, { recursive: true });
  await mkdir(modsRoot, { recursive: true });

  let backedUp = false;
  try {
    for (const [name, data] of files) {
      await writeFile(join(stageMod, name), data);
    }
    const checked = await checkMod(stageMod, publicKey);
    if (checked.is === 'broken') {
      throw new Error(`mod verification failed: ${checked.why}`);
    }
    if (opts.requireSigned && checked.is !== 'signed') {
      throw new Error('unsigned mods cannot be installed in this mode');
    }

    let existingVersion: string | null = null;
    try {
      const existingText = await readFile(join(targetDir, 'mod.json'), 'utf8');
      const existingManifest = readManifest(existingText);
      if (typeof existingManifest !== 'string') {
        existingVersion = existingManifest.version;
      }
    } catch {
      existingVersion = null;
    }

    if (existingVersion !== null && compareSemver(manifest.version, existingVersion) < 0 && !opts.allowDowngrade) {
      throw new Error(`Cannot downgrade "${manifest.id}" from v${existingVersion} to v${manifest.version}`);
    }

    try {
      await stat(targetDir);
      await rename(targetDir, backupDir);
      backedUp = true;
    } catch (e) {
      if (!isMissing(e)) throw e;
    }

    await rename(stageMod, targetDir);
    if (backedUp) await rm(backupDir, { recursive: true, force: true }).catch(() => undefined);

    // Cache original archive bytes for deterministic DRMODPK\x1a bundling.
    const cacheDir = archiveCacheDir(dir);
    await mkdir(cacheDir, { recursive: true });
    await writeFileAtomic(archiveCachePath(manifest.id, manifest.version, dir), zipBytes);

    if (existingVersion !== null && compareSemver(manifest.version, existingVersion) > 0) {
      await rm(archiveCachePath(manifest.id, existingVersion, dir), { force: true }).catch(() => undefined);
    }

    return manifest.id;
  } catch (err) {
    if (backedUp) {
      await rename(backupDir, targetDir).catch(() => undefined);
    }
    throw err;
  } finally {
    await rm(stageRoot, { recursive: true, force: true }).catch(() => undefined);
  }
}

/**
 * Downloads, size- and SHA-256-verifies, and atomically installs a signed catalog entry.
 * Only accepts HTTPS URLs within the 25 MiB cap and requires a valid trusted signature.
 */
export async function installCatalogEntry(
  entry: CuratedIndexEntry,
  opts: InstallCatalogEntryOptions = {},
): Promise<InstallCatalogEntryResult> {
  if (typeof entry.url !== 'string' || !entry.url.startsWith('https://')) {
    return { ok: false, reason: 'Catalog entry URL must use HTTPS.' };
  }
  if (!Number.isInteger(entry.size) || entry.size <= 0 || entry.size > MAX_CATALOG_ENTRY_BYTES) {
    return { ok: false, reason: `Invalid catalog entry size for "${entry.id}".` };
  }
  let buf: Uint8Array;
  try {
    buf = await (opts.fetchBytes ?? ((u, m) => defaultFetchDownloadBytes(u, m, 'mod archive')))(
      entry.url,
      MAX_CATALOG_ENTRY_BYTES,
    );
  } catch (err) {
    return { ok: false, reason: err instanceof Error ? err.message : String(err) };
  }
  if (buf.byteLength !== entry.size) {
    return {
      ok: false,
      reason: `Download size mismatch for "${entry.id}" (expected ${entry.size} bytes, got ${buf.byteLength}).`,
    };
  }

  const dir = opts.managedDir ?? managedModsDir();
  let previousVersion: string | undefined;
  try {
    const existingText = await readFile(join(managedModsSubdir(dir), entry.id, 'mod.json'), 'utf8');
    const existingManifest = readManifest(existingText);
    if (typeof existingManifest !== 'string') previousVersion = existingManifest.version;
  } catch {
    previousVersion = undefined;
  }

  try {
    const id = await installArchive(buf, entry.sha256, {
      managedDir: dir,
      publicKey: opts.publicKey ?? TRUSTED_MOD_KEYS,
      requireSigned: true,
    });
    const logMsg = previousVersion
      ? `Updated "${id}" from v${previousVersion} to v${entry.version} from catalog`
      : `Installed "${id}" v${entry.version} from catalog`;
    await appendModsLog(logMsg, dir).catch(() => undefined);
    return {
      ok: true,
      id,
      version: entry.version,
      ...(previousVersion !== undefined ? { previousVersion } : {}),
    };
  } catch (err) {
    return { ok: false, reason: err instanceof Error ? err.message : String(err) };
  }
}

/**
 * Builds a deterministic, uncompressed (method 0) ZIP archive with sorted entry names and fixed DOS timestamps.
 * Rejects absolute paths, traversal segments, and duplicate names.
 */
export function buildDeterministicZip(entries: ReadonlyMap<string, Uint8Array> | Readonly<Record<string, Uint8Array>>): Uint8Array {
  const list: [string, Uint8Array][] = entries instanceof Map ? [...entries.entries()] : Object.entries(entries);
  list.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));

  const localParts: Buffer[] = [];
  const cdParts: Buffer[] = [];
  const seen = new Set<string>();
  let offset = 0;

  for (const [rawName, data] of list) {
    const { path: name, isDir } = safeZipEntryPath(rawName);
    if (isDir || name === '') continue;
    if (seen.has(name)) throw new Error(`duplicate ZIP entry: "${name}"`);
    seen.add(name);

    const nameBuf = Buffer.from(name, 'utf8');
    const dataBuf = Buffer.from(data.buffer, data.byteOffset, data.byteLength);
    const crc = crc32(dataBuf);

    const lh = Buffer.alloc(30);
    lh.writeUInt32LE(0x04034b50, 0);
    lh.writeUInt16LE(20, 4);
    lh.writeUInt16LE(0x0800, 6); // UTF-8 filename flag
    lh.writeUInt16LE(0, 8); // stored (method 0)
    lh.writeUInt16LE(0, 10); // fixed mod time
    lh.writeUInt16LE(0x0021, 12); // fixed mod date (1980-01-01)
    lh.writeUInt32LE(crc, 14);
    lh.writeUInt32LE(dataBuf.length, 18);
    lh.writeUInt32LE(dataBuf.length, 22);
    lh.writeUInt16LE(nameBuf.length, 26);
    lh.writeUInt16LE(0, 28);
    localParts.push(lh, nameBuf, dataBuf);

    const cd = Buffer.alloc(46);
    cd.writeUInt32LE(0x02014b50, 0);
    cd.writeUInt16LE(20, 4);
    cd.writeUInt16LE(20, 6);
    cd.writeUInt16LE(0x0800, 8); // UTF-8 filename flag
    cd.writeUInt16LE(0, 10); // stored
    cd.writeUInt16LE(0, 12); // fixed mod time
    cd.writeUInt16LE(0x0021, 14); // fixed mod date
    cd.writeUInt32LE(crc, 16);
    cd.writeUInt32LE(dataBuf.length, 20);
    cd.writeUInt32LE(dataBuf.length, 24);
    cd.writeUInt16LE(nameBuf.length, 28);
    cd.writeUInt16LE(0, 30);
    cd.writeUInt16LE(0, 32);
    cd.writeUInt16LE(0, 34);
    cd.writeUInt16LE(0, 36);
    cd.writeUInt32LE(0, 38);
    cd.writeUInt32LE(offset, 42);
    cdParts.push(cd, nameBuf);

    offset += lh.length + nameBuf.length + dataBuf.length;
  }

  const cdBuf = Buffer.concat(cdParts);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(seen.size, 8);
  eocd.writeUInt16LE(seen.size, 10);
  eocd.writeUInt32LE(cdBuf.length, 12);
  eocd.writeUInt32LE(offset, 16);
  return new Uint8Array(Buffer.concat([...localParts, cdBuf, eocd]));
}

/**
 * Reads the cached archive bytes for `<id>-<version>.zip` from `<managedDir>/cache/`, or falls back to
 * building a deterministic ZIP from `<managedDir>/mods/<id>` (for manually placed packs) and caching it.
 */
export async function readOrBuildPackArchive(
  id: string,
  version: string,
  dir = managedModsDir(),
  sourceFolder?: string,
): Promise<{ readonly bytes: Uint8Array; readonly sha256: string; readonly cached: boolean } | null> {
  const cacheFile = archiveCachePath(id, version, dir);
  try {
    const cached = new Uint8Array(await readFile(cacheFile));
    // Sanity-check it parses as a valid archive before returning.
    parseZipArchive(cached);
    return { bytes: cached, sha256: sha256Hex(cached), cached: true };
  } catch {
    // Fall through to deterministic rebuild from installed folder.
  }

  const modDir = sourceFolder ?? join(managedModsSubdir(dir), id);
  let dirents;
  try {
    dirents = await readdir(modDir, { withFileTypes: true });
  } catch (e) {
    if (isMissing(e)) return null;
    throw e;
  }

  const files = new Map<string, Uint8Array>();
  for (const d of dirents) {
    if (!d.isFile()) return null;
    files.set(d.name, new Uint8Array(await readFile(join(modDir, d.name))));
  }
  const manifestBytes = files.get('mod.json');
  if (!manifestBytes) return null;
  const manifest = readManifest(Buffer.from(manifestBytes).toString('utf8'));
  if (typeof manifest === 'string' || manifest.id !== id || manifest.version !== version) return null;

  const built = buildDeterministicZip(files);
  await mkdir(archiveCacheDir(dir), { recursive: true }).catch(() => undefined);
  await writeFileAtomic(cacheFile, built).catch(() => undefined);
  return { bytes: built, sha256: sha256Hex(built), cached: false };
}

/**
 * Validates a development mod/pack folder and returns its status (`ok` | `unsigned` | `error`),
 * manifest summary (when `mod.json` parses), and an actionable error list.
 * Checks `mod.json`, API version, SHA-256 `files`, `displays.json`/`models.json`, and optional `mod.sig`.
 */
export async function validateDevFolder(
  folder: string,
  publicKey: string | readonly TrustedModKey[] = TRUSTED_MOD_KEYS,
): Promise<DevFolderValidationResult> {
  const errors: string[] = [];

  try {
    const st = await stat(folder);
    if (!st.isDirectory()) {
      return { folder, status: 'error', errors: ['Path is not a directory.'] };
    }
  } catch (e) {
    return {
      folder,
      status: 'error',
      errors: [isMissing(e) ? `Folder does not exist: ${folder}` : `Cannot access folder: ${folder}`],
    };
  }

  let manifestBytes: Buffer;
  try {
    manifestBytes = await readFile(join(folder, 'mod.json'));
  } catch {
    return { folder, status: 'error', errors: ['Missing mod.json in folder.'] };
  }

  if (manifestBytes.byteLength > MAX_MANIFEST_BYTES) {
    return { folder, status: 'error', errors: [`mod.json exceeds ${MAX_MANIFEST_BYTES} bytes (${manifestBytes.byteLength} bytes).`] };
  }

  const parsed = readManifest(manifestBytes.toString('utf8'));
  if (typeof parsed === 'string') {
    return { folder, status: 'error', errors: [`Invalid mod.json: ${parsed}`] };
  }

  const summary = {
    id: parsed.id,
    name: parsed.name,
    version: parsed.version,
    ...(parsed.kind !== undefined ? { kind: parsed.kind } : {}),
    ...(parsed.pack_type !== undefined ? { pack_type: parsed.pack_type } : {}),
    manifest: parsed,
  };

  if (parsed.api[0] !== API_VERSION[0] || parsed.api[1] > API_VERSION[1]) {
    errors.push(`API ${parsed.api[0]}.${parsed.api[1]} is not supported (host supports ${API_VERSION[0]}.${API_VERSION[1]}).`);
  }

  const diskFiles = new Set<string>();
  try {
    const entries = await readdir(folder, { withFileTypes: true });
    for (const entry of entries) {
      if (!entry.isFile()) {
        errors.push(`Unexpected non-file entry in mod folder: "${entry.name}".`);
        continue;
      }
      if (entry.name === 'mod.json' || entry.name === 'mod.sig') continue;
      diskFiles.add(entry.name);
    }
  } catch {
    errors.push('Cannot list files in mod folder.');
  }

  for (const name of diskFiles) {
    if (!FILE_RE.test(name)) {
      errors.push(`Invalid filename "${name}".`);
    } else if (!(name in parsed.files)) {
      errors.push(`Unlisted file not declared in mod.json "files": "${name}".`);
    }
  }

  for (const [name, expected] of Object.entries(parsed.files)) {
    if (!diskFiles.has(name)) {
      errors.push(`Missing file declared in mod.json "files": "${name}".`);
      continue;
    }
    try {
      const data = await readFile(join(folder, name));
      const actual = sha256Hex(data);
      if (actual !== expected) {
        errors.push(`SHA-256 mismatch for "${name}" (expected ${expected.slice(0, 12)}…, got ${actual.slice(0, 12)}…).`);
      }
    } catch {
      errors.push(`Cannot read file "${name}".`);
    }
  }

  if (parsed.pack_type === 'displays' || diskFiles.has('displays.json')) {
    try {
      const text = await readFile(join(folder, 'displays.json'), 'utf8');
      const dRes = readDisplaysJson(text);
      if (typeof dRes === 'string') errors.push(`Invalid displays.json: ${dRes}`);
    } catch {
      if (parsed.pack_type === 'displays') errors.push('Missing or unreadable displays.json.');
    }
  }

  if (parsed.pack_type === 'models' || diskFiles.has('models.json')) {
    try {
      const text = await readFile(join(folder, 'models.json'), 'utf8');
      const mRes = readModelsJson(text);
      if (typeof mRes === 'string') errors.push(`Invalid models.json: ${mRes}`);
    } catch {
      if (parsed.pack_type === 'models') errors.push('Missing or unreadable models.json.');
    }
  }

  if (parsed.pack_type === 'displays' || parsed.pack_type === 'models') {
    const meta = await readModFeatureMetadata(folder, parsed);
    if (meta.error && !errors.some((e) => e.includes(meta.error!))) {
      errors.push(meta.error);
    }
  }

  let signed = false;
  try {
    const sigText = await readFile(join(folder, 'mod.sig'), 'utf8');
    if (typeof publicKey === 'string') {
      if (publicKey !== '') {
        const bad = verifyBytesSignature(manifestBytes, sigText, publicKey);
        if (bad !== null) errors.push(`Invalid mod.sig: ${bad}`);
        else signed = true;
      }
    } else if (publicKey.length > 0) {
      const verified = verifyBytesSignatureTrusted(manifestBytes, sigText, publicKey);
      if (!verified.ok) errors.push(`Invalid mod.sig: ${verified.why}`);
      else signed = true;
    }
  } catch (e) {
    if (!isMissing(e)) errors.push('Cannot read mod.sig.');
  }

  if (errors.length > 0) {
    return { folder, status: 'error', ...summary, errors };
  }
  return { folder, status: signed ? 'ok' : 'unsigned', ...summary, errors: [] };
}

/** Reads `NT_GNU_BUILD_ID` from an ELF note section/segment slice. */
function findGnuBuildIdInNotes(notes: Buffer, le: boolean): string | null {
  const readU32 = (off: number) => (le ? notes.readUInt32LE(off) : notes.readUInt32BE(off));
  let pos = 0;
  while (pos + 12 <= notes.length) {
    const namesz = readU32(pos);
    const descsz = readU32(pos + 4);
    const type = readU32(pos + 8);
    const nameOff = pos + 12;
    const nameAligned = (namesz + 3) & ~3;
    const descOff = nameOff + nameAligned;
    const descAligned = (descsz + 3) & ~3;
    if (descOff + descAligned > notes.length) break;
    const name = notes.subarray(nameOff, nameOff + namesz).toString('utf8').replace(/\0+$/, '');
    if (name === 'GNU' && type === 3 && descsz > 0) {
      return notes.subarray(descOff, descOff + descsz).toString('hex');
    }
    pos = descOff + descAligned;
  }
  return null;
}

/**
 * Reads an OpenShores client binary read-only to extract MD5 plus Windows PE `TimeDateStamp` (`0xXXXXXXXX`)
 * or Linux ELF `NT_GNU_BUILD_ID` (lowercase hex). Never modifies the binary.
 */
export async function readClientBuild(binaryPath: string): Promise<ClientBuildInfo> {
  const data = await readFile(binaryPath);
  const md5 = createHash('md5').update(data).digest('hex');

  // Windows PE ("MZ" + PE\0\0 + COFF TimeDateStamp)
  if (data.length >= 0x40 && data[0] === 0x4d && data[1] === 0x5a) {
    const peOffset = data.readUInt32LE(0x3c);
    if (peOffset + 24 <= data.length && data.readUInt32LE(peOffset) === 0x00004550) {
      const stamp = data.readUInt32LE(peOffset + 8);
      return {
        platform: 'win32',
        md5,
        stampOrBuildId: `0x${stamp.toString(16).toUpperCase().padStart(8, '0')}`,
      };
    }
    throw new Error('Windows executable has invalid PE header');
  }

  // Linux ELF (0x7f 'E' 'L' 'F')
  if (data.length >= 52 && data[0] === 0x7f && data[1] === 0x45 && data[2] === 0x4c && data[3] === 0x46) {
    const elfClass = data[4]; // 1 = ELF32, 2 = ELF64
    const elfData = data[5]; // 1 = LE, 2 = BE
    if ((elfClass !== 1 && elfClass !== 2) || (elfData !== 1 && elfData !== 2)) {
      throw new Error('unsupported ELF class or endianness');
    }
    const le = elfData === 1;
    const readU16 = (off: number) => (le ? data.readUInt16LE(off) : data.readUInt16BE(off));
    const readU32 = (off: number) => (le ? data.readUInt32LE(off) : data.readUInt32BE(off));
    const readU64 = (off: number) => Number(le ? data.readBigUInt64LE(off) : data.readBigUInt64BE(off));

    const phoff = elfClass === 2 ? readU64(32) : readU32(28);
    const shoff = elfClass === 2 ? readU64(40) : readU32(32);
    const phentsize = elfClass === 2 ? readU16(54) : readU16(42);
    const phnum = elfClass === 2 ? readU16(56) : readU16(44);
    const shentsize = elfClass === 2 ? readU16(58) : readU16(46);
    const shnum = elfClass === 2 ? readU16(60) : readU16(48);

    // Search PT_NOTE (4) program headers first.
    if (phoff > 0 && phentsize >= (elfClass === 2 ? 56 : 32)) {
      for (let i = 0; i < phnum; i++) {
        const off = phoff + i * phentsize;
        if (off + phentsize > data.length) break;
        const pType = readU32(off);
        if (pType !== 4) continue;
        const nOff = elfClass === 2 ? readU64(off + 8) : readU32(off + 4);
        const nSize = elfClass === 2 ? readU64(off + 32) : readU32(off + 16);
        if (nOff + nSize <= data.length && nSize > 0) {
          const found = findGnuBuildIdInNotes(data.subarray(nOff, nOff + nSize), le);
          if (found) return { platform: 'linux', md5, stampOrBuildId: found };
        }
      }
    }

    // Fallback: search SHT_NOTE (7) section headers.
    if (shoff > 0 && shentsize >= (elfClass === 2 ? 64 : 40)) {
      for (let i = 0; i < shnum; i++) {
        const off = shoff + i * shentsize;
        if (off + shentsize > data.length) break;
        const sType = readU32(off + 4);
        if (sType !== 7) continue;
        const sOff = elfClass === 2 ? readU64(off + 24) : readU32(off + 16);
        const sSize = elfClass === 2 ? readU64(off + 32) : readU32(off + 20);
        if (sOff + sSize <= data.length && sSize > 0) {
          const found = findGnuBuildIdInNotes(data.subarray(sOff, sOff + sSize), le);
          if (found) return { platform: 'linux', md5, stampOrBuildId: found };
        }
      }
    }

    throw new Error('ELF binary does not contain a GNU Build-ID note');
  }

  throw new Error('client binary is neither a valid Windows PE executable nor a Linux ELF binary');
}

/** Case-insensitive check comparing a client build stamp/ID against hook `supported_builds`. */
export function checkBuildSupported(build: ClientBuildInfo, supportedBuilds: readonly string[] | undefined): boolean {
  if (!supportedBuilds || supportedBuilds.length === 0) return false;
  const needle = build.stampOrBuildId.toLowerCase();
  return supportedBuilds.some((s) => s.toLowerCase() === needle);
}

/** Updates `off`/`on` for a single mod toggle, preserving opt-in semantics for `default_enabled: false`. */
export function applyModEnabled(
  settings: ManagedModSettings,
  modId: string,
  enabled: boolean,
  manifest?: Pick<ModManifest, 'default_enabled'> | null,
): ManagedModSettings {
  const { on: curOn, ...rest } = settings;
  const nextOff = enabled
    ? settings.off.filter((id) => id !== modId)
    : settings.off.includes(modId)
      ? [...settings.off]
      : [...settings.off, modId];
  let nextOn: string[];
  if (enabled) {
    const existing = curOn ?? [];
    if (manifest?.default_enabled === false && !existing.includes(modId)) {
      nextOn = [...existing, modId];
    } else {
      nextOn = [...existing];
    }
  } else {
    nextOn = (curOn ?? []).filter((id) => id !== modId);
  }
  return {
    ...rest,
    off: nextOff,
    ...(nextOn.length > 0 ? { on: nextOn } : {}),
  };
}

/** Lists installed mods and asset packs, merging `mods.json`. When `extraDirs` is provided, also discovers bundled `kit` and flat `dev` folders (later source wins on id collision). */
export async function listManagedMods(
  dir = managedModsDir(),
  publicKey: string | readonly TrustedModKey[] = TRUSTED_MOD_KEYS,
  extraDirs?: { readonly kit?: string | null; readonly flat?: string | null; readonly devFolders?: readonly string[] },
): Promise<ManagedModItem[]> {
  const settings = await readManagedSettings(dir);
  const byId = new Map<string, ManagedModItem>();

  const scanOne = async (modDir: string, folderName: string, source: 'kit' | 'managed' | 'dev'): Promise<void> => {
    const checked = await checkMod(modDir, publicKey);
    let manifest: ModManifest | null = null;
    try {
      const text = await readFile(join(modDir, 'mod.json'), 'utf8');
      const parsed = readManifest(text);
      if (typeof parsed !== 'string') manifest = parsed;
    } catch {
      manifest = null;
    }
    const id = manifest?.id ?? folderName;
    const broken = checked.is === 'broken' ? checked.why : manifest && folderName !== manifest.id ? `folder name must match id "${manifest.id}"` : null;
    byId.set(id, {
      id,
      dir: modDir,
      manifest,
      signed: checked.is === 'signed',
      ...(checked.is === 'signed' && checked.signer ? { signer: checked.signer } : {}),
      broken,
      enabled: broken === null && manifest !== null && isModEnabled(manifest, settings),
      options: settings.options[id] ?? {},
      source,
    });
  };

  const scan = async (root: string, source: 'kit' | 'managed' | 'dev', skipNonModDirs: boolean): Promise<void> => {
    let entries;
    try {
      entries = await readdir(root, { withFileTypes: true });
    } catch (e) {
      if (isMissing(e)) return;
      throw e;
    }
    for (const entry of entries) {
      if (!entry.isDirectory()) continue;
      const modDir = join(root, entry.name);
      if (skipNonModDirs) {
        try {
          await access(join(modDir, 'mod.json'));
        } catch {
          continue;
        }
      }
      await scanOne(modDir, entry.name, source);
    }
  };

  if (extraDirs?.kit) await scan(extraDirs.kit, 'kit', false);
  await scan(managedModsSubdir(dir), 'managed', false);
  if (extraDirs?.flat) await scan(extraDirs.flat, 'dev', true);
  const devFolders = extraDirs?.devFolders ?? settings.devFolders ?? [];
  for (const folder of devFolders) {
    try {
      await access(join(folder, 'mod.json'));
      const parts = folder.split(/[\\/]+/).filter(Boolean);
      await scanOne(folder, parts[parts.length - 1] ?? folder, 'dev');
    } catch {
      await scan(folder, 'dev', true);
    }
  }

  const items = [...byId.values()];
  items.sort((a, b) => a.id.localeCompare(b.id));
  return items;
}

/** Removes an installed mod folder from `<dir>/mods/<modId>` and clears it from `off`/`on`/`options`. */
export async function removeManagedMod(modId: string, dir = managedModsDir()): Promise<void> {
  if (!ID_RE.test(modId)) throw new Error(`Invalid mod ID: "${modId}"`);
  await rm(join(managedModsSubdir(dir), modId), { recursive: true, force: true });
  const settings = await readManagedSettings(dir);
  const nextOff = settings.off.filter((id) => id !== modId);
  const curOn = settings.on ?? [];
  const nextOn = curOn.filter((id) => id !== modId);
  const onChanged = nextOn.length !== curOn.length;
  const nextOptions: Record<string, Readonly<Record<string, string>>> = {};
  for (const [k, v] of Object.entries(settings.options)) {
    if (k !== modId) nextOptions[k] = v;
  }
  const nextOwners: Record<string, string> = {};
  let ownersChanged = false;
  if (settings.displayOwners) {
    for (const [kind, ownerId] of Object.entries(settings.displayOwners)) {
      if (ownerId === modId) ownersChanged = true;
      else nextOwners[kind] = ownerId;
    }
  }
  if (nextOff.length !== settings.off.length || onChanged || modId in settings.options || ownersChanged) {
    const { displayOwners: _dropOwners, on: _dropOn, ...restSettings } = settings;
    await writeManagedSettings(
      {
        ...restSettings,
        off: nextOff,
        ...(nextOn.length > 0 ? { on: nextOn } : {}),
        options: nextOptions,
        ...(Object.keys(nextOwners).length > 0 ? { displayOwners: nextOwners } : {}),
      },
      dir,
    );
  }
}

const MAX_MODS_LOG_BYTES = 512 * 1024;
const KEEP_MODS_LOG_BYTES = 256 * 1024;

/** Appends a single timestamped line to `mods.log`, rotating down when the log exceeds 512 KB. */
export async function appendModsLog(line: string, dir = managedModsDir()): Promise<void> {
  await mkdir(dir, { recursive: true });
  const logFile = modsLogPath(dir);
  const stamped = `${new Date().toISOString()} ${line.replace(/[\r\n]+/g, ' ')}\n`;
  await appendFile(logFile, stamped, 'utf8');
  const st = await stat(logFile).catch(() => null);
  if (st && st.size > MAX_MODS_LOG_BYTES) {
    const buf = await readFile(logFile);
    let start = Math.max(0, buf.byteLength - KEEP_MODS_LOG_BYTES);
    const nl = buf.indexOf(0x0a, start);
    if (nl >= 0 && nl + 1 < buf.byteLength) start = nl + 1;
    await writeFileAtomic(logFile, buf.subarray(start));
  }
}

/** Reads the last `maxLines` lines from `mods.log`. */
export async function readModsLog(dir = managedModsDir(), maxLines = 200): Promise<string[]> {
  let text: string;
  try {
    text = await readFile(modsLogPath(dir), 'utf8');
  } catch (e) {
    if (isMissing(e)) return [];
    throw e;
  }
  const lines = text.split(/\r?\n/).filter((l) => l !== '');
  return maxLines > 0 && lines.length > maxLines ? lines.slice(lines.length - maxLines) : lines;
}
