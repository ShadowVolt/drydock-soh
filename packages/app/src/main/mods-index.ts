// SPDX-License-Identifier: MIT
// Curated GitHub mod index verification against index.sig (ECDSA P-256) and MODS_KEY, matching api/index.schema.json.
import { mkdir, readFile } from 'node:fs/promises';
import type { ModKind, ModPackType, ModUse } from '../shared/mods/protocol';
import { writeFileAtomic } from './file-guard';
import {
  ID_RE,
  MOD_KINDS,
  MODEL_PACK_ID_RE,
  MODS_KEY,
  PACK_TYPES,
  RESERVED_DISPLAY_PACK_IDS,
  SHA256_RE,
  USES,
  verifyBytesSignature,
  VERSION_RE,
} from './mods';
import { indexCachePath, managedModsDir } from './mods-manager';

export interface CuratedHookRelease {
  readonly version: string;
  readonly sha256: string;
  readonly size: number;
  readonly url: string;
  readonly supported_builds: readonly string[];
}

export interface CuratedIndexEntry {
  readonly id: string;
  readonly name: string;
  readonly description: string;
  readonly kind: ModKind;
  readonly pack_type?: ModPackType;
  readonly category?: 'displays' | 'voice' | 'parts' | 'immersion' | 'utility';
  readonly version: string;
  readonly api: readonly [number, number];
  readonly sha256: string;
  readonly size: number;
  readonly url: string;
  readonly uses: readonly ModUse[];
  readonly preview: boolean;
  readonly icon_url?: string;
  readonly supported_builds?: {
    readonly win32?: readonly string[];
    readonly linux?: readonly string[];
  };
}

export interface CuratedIndex {
  readonly version: number;
  readonly updated: string;
  readonly hooks: {
    readonly win32?: CuratedHookRelease;
    readonly linux?: CuratedHookRelease;
  };
  readonly entries: readonly CuratedIndexEntry[];
}

const MAX_INDEX_BYTES = 2 * 1024 * 1024;
const MAX_HOOK_SIZE = 52_428_800;
const MAX_ENTRY_SIZE = 26_214_400;
const PE_STAMP_RE = /^0x[0-9a-fA-F]{8}$/;
const ELF_BUILD_ID_RE = /^[0-9a-f]{16,64}$/;
const HTTPS_RE = /^https:\/\//;
const CATEGORIES = new Set(['displays', 'voice', 'parts', 'immersion', 'utility']);

const isObj = (x: unknown): x is Record<string, unknown> => typeof x === 'object' && x !== null && !Array.isArray(x);
const isInt = (x: unknown, min: number, max: number): x is number => typeof x === 'number' && Number.isInteger(x) && x >= min && x <= max;

function hasOnlyKeys(obj: Record<string, unknown>, allowed: ReadonlySet<string>): boolean {
  for (const k of Object.keys(obj)) {
    if (!allowed.has(k)) return false;
  }
  return true;
}

const TOP_KEYS = new Set(['version', 'updated', 'hooks', 'entries']);
const HOOK_PLATFORM_KEYS = new Set(['win32', 'linux']);
const HOOK_RELEASE_KEYS = new Set(['version', 'sha256', 'size', 'url', 'supported_builds']);
const ENTRY_KEYS = new Set([
  'id',
  'name',
  'description',
  'kind',
  'pack_type',
  'category',
  'version',
  'api',
  'sha256',
  'size',
  'url',
  'uses',
  'preview',
  'icon_url',
  'supported_builds',
]);

function readHookRelease(raw: unknown, buildRe: RegExp, label: string): CuratedHookRelease | string {
  if (!isObj(raw)) return `invalid ${label} hook release`;
  if (!hasOnlyKeys(raw, HOOK_RELEASE_KEYS)) return `unknown field in ${label} hook release`;
  const version = raw['version'];
  const sha256 = raw['sha256'];
  const size = raw['size'];
  const url = raw['url'];
  const builds = raw['supported_builds'];
  if (typeof version !== 'string' || !VERSION_RE.test(version)) return `invalid ${label} hook version`;
  if (typeof sha256 !== 'string' || !SHA256_RE.test(sha256)) return `invalid ${label} hook sha256`;
  if (!isInt(size, 1, MAX_HOOK_SIZE)) return `invalid ${label} hook size`;
  if (typeof url !== 'string' || !HTTPS_RE.test(url)) return `invalid ${label} hook url`;
  if (!Array.isArray(builds)) return `invalid ${label} hook supported_builds`;
  const seen = new Set<string>();
  const outBuilds: string[] = [];
  for (const b of builds) {
    if (typeof b !== 'string' || !buildRe.test(b) || seen.has(b.toLowerCase())) return `invalid ${label} hook supported_builds entry`;
    seen.add(b.toLowerCase());
    outBuilds.push(b);
  }
  return { version, sha256, size, url, supported_builds: outBuilds };
}

/** Verifies `index.json` bytes against `index.sig` using P-256 `publicHex` and validates against `api/index.schema.json`. */
export function verifyIndex(jsonBytes: Uint8Array, sigText: string, publicHex = MODS_KEY): CuratedIndex | string {
  if (jsonBytes.byteLength > MAX_INDEX_BYTES) return 'index.json exceeds 2 MB';
  const badSig = verifyBytesSignature(jsonBytes, sigText, publicHex);
  if (badSig !== null) return `index signature check failed: ${badSig}`;

  let raw: unknown;
  try {
    raw = JSON.parse(Buffer.from(jsonBytes.buffer, jsonBytes.byteOffset, jsonBytes.byteLength).toString('utf8'));
  } catch {
    return 'index.json is not valid JSON';
  }
  if (!isObj(raw)) return 'index.json must be an object';
  if (!hasOnlyKeys(raw, TOP_KEYS)) return 'unknown field in index.json';

  const version = raw['version'];
  if (!isInt(version, 1, 65535)) return 'invalid index version';

  const updated = raw['updated'];
  if (typeof updated !== 'string' || updated.length < 1 || updated.length > 40) return 'invalid index updated';

  const rawHooks = raw['hooks'];
  if (!isObj(rawHooks) || !hasOnlyKeys(rawHooks, HOOK_PLATFORM_KEYS)) return 'invalid index hooks';
  let win32Hook: CuratedHookRelease | undefined;
  let linuxHook: CuratedHookRelease | undefined;
  if (rawHooks['win32'] !== undefined) {
    const r = readHookRelease(rawHooks['win32'], PE_STAMP_RE, 'win32');
    if (typeof r === 'string') return r;
    win32Hook = r;
  }
  if (rawHooks['linux'] !== undefined) {
    const r = readHookRelease(rawHooks['linux'], ELF_BUILD_ID_RE, 'linux');
    if (typeof r === 'string') return r;
    linuxHook = r;
  }

  const rawEntries = raw['entries'];
  if (!Array.isArray(rawEntries) || rawEntries.length > 256) return 'invalid index entries';
  const entries: CuratedIndexEntry[] = [];
  const seenIds = new Set<string>();

  for (const item of rawEntries) {
    if (!isObj(item)) return 'invalid index entry';
    if (!hasOnlyKeys(item, ENTRY_KEYS)) return 'unknown field in index entry';

    const id = item['id'];
    if (typeof id !== 'string' || !ID_RE.test(id) || seenIds.has(id)) return 'invalid or duplicate entry id';
    seenIds.add(id);

    const name = item['name'];
    if (typeof name !== 'string' || name.length < 1 || name.length > 60) return `invalid name for entry "${id}"`;

    const description = item['description'];
    if (typeof description !== 'string' || description.length < 1 || description.length > 400) return `invalid description for entry "${id}"`;

    const kind = item['kind'];
    if (typeof kind !== 'string' || !MOD_KINDS.has(kind as ModKind)) return `invalid kind for entry "${id}"`;

    let packType: ModPackType | undefined;
    if (item['pack_type'] !== undefined) {
      if (typeof item['pack_type'] !== 'string' || !PACK_TYPES.has(item['pack_type'] as ModPackType)) {
        return `invalid pack_type for entry "${id}"`;
      }
      packType = item['pack_type'] as ModPackType;
    }

    let category: CuratedIndexEntry['category'];
    if (item['category'] !== undefined) {
      if (typeof item['category'] !== 'string' || !CATEGORIES.has(item['category'])) {
        return `invalid category for entry "${id}"`;
      }
      category = item['category'] as CuratedIndexEntry['category'];
    }

    if (packType === 'models' && !MODEL_PACK_ID_RE.test(id)) {
      return `models pack id "${id}" must not contain hyphens`;
    }
    if ((packType === 'displays' || category === 'displays') && RESERVED_DISPLAY_PACK_IDS.has(id)) {
      return `id "${id}" is reserved and cannot be used as a display pack id`;
    }

    const entryVersion = item['version'];
    if (typeof entryVersion !== 'string' || !VERSION_RE.test(entryVersion)) return `invalid version for entry "${id}"`;

    const api = item['api'];
    if (!Array.isArray(api) || api.length !== 2 || !isInt(api[0], 1, 65535) || !isInt(api[1], 0, 65535)) {
      return `invalid api for entry "${id}"`;
    }

    const sha256 = item['sha256'];
    if (typeof sha256 !== 'string' || !SHA256_RE.test(sha256)) return `invalid sha256 for entry "${id}"`;

    const size = item['size'];
    if (!isInt(size, 1, MAX_ENTRY_SIZE)) return `invalid size for entry "${id}"`;

    const url = item['url'];
    if (typeof url !== 'string' || !HTTPS_RE.test(url)) return `invalid url for entry "${id}"`;

    const rawUses = item['uses'];
    if (!Array.isArray(rawUses)) return `invalid uses for entry "${id}"`;
    const uses: ModUse[] = [];
    const seenUses = new Set<string>();
    for (const u of rawUses) {
      if (typeof u !== 'string' || !USES.has(u as ModUse) || seenUses.has(u)) return `invalid uses entry for "${id}"`;
      seenUses.add(u);
      uses.push(u as ModUse);
    }

    const preview = item['preview'];
    if (typeof preview !== 'boolean') return `invalid preview flag for entry "${id}"`;

    let iconUrl: string | undefined;
    if (item['icon_url'] !== undefined) {
      if (typeof item['icon_url'] !== 'string' || !HTTPS_RE.test(item['icon_url'])) return `invalid icon_url for entry "${id}"`;
      iconUrl = item['icon_url'];
    }

    let supportedBuilds: CuratedIndexEntry['supported_builds'];
    if (item['supported_builds'] !== undefined) {
      const sb = item['supported_builds'];
      if (!isObj(sb) || !hasOnlyKeys(sb, HOOK_PLATFORM_KEYS)) return `invalid supported_builds for entry "${id}"`;
      let win32: string[] | undefined;
      let linux: string[] | undefined;
      if (sb['win32'] !== undefined) {
        if (!Array.isArray(sb['win32']) || !sb['win32'].every((b) => typeof b === 'string' && PE_STAMP_RE.test(b))) {
          return `invalid supported_builds.win32 for entry "${id}"`;
        }
        win32 = [...sb['win32']];
      }
      if (sb['linux'] !== undefined) {
        if (!Array.isArray(sb['linux']) || !sb['linux'].every((b) => typeof b === 'string' && ELF_BUILD_ID_RE.test(b))) {
          return `invalid supported_builds.linux for entry "${id}"`;
        }
        linux = [...sb['linux']];
      }
      supportedBuilds = {
        ...(win32 !== undefined ? { win32 } : {}),
        ...(linux !== undefined ? { linux } : {}),
      };
    }

    entries.push({
      id,
      name,
      description,
      kind: kind as ModKind,
      ...(packType !== undefined ? { pack_type: packType } : {}),
      ...(category !== undefined ? { category } : {}),
      version: entryVersion,
      api: [api[0]!, api[1]!],
      sha256,
      size,
      url,
      uses,
      preview,
      ...(iconUrl !== undefined ? { icon_url: iconUrl } : {}),
      ...(supportedBuilds !== undefined ? { supported_builds: supportedBuilds } : {}),
    });
  }

  return {
    version,
    updated,
    hooks: {
      ...(win32Hook !== undefined ? { win32: win32Hook } : {}),
      ...(linuxHook !== undefined ? { linux: linuxHook } : {}),
    },
    entries,
  };
}

/** Reads and re-verifies the cached curated index from `index-cache.json`. Returns null when absent or invalid. */
export async function readCachedIndex(dir = managedModsDir(), publicHex = MODS_KEY): Promise<CuratedIndex | null> {
  let text: string;
  try {
    text = await readFile(indexCachePath(dir), 'utf8');
  } catch {
    return null;
  }
  try {
    const raw = JSON.parse(text) as { jsonBase64?: unknown; sig?: unknown };
    if (typeof raw.jsonBase64 !== 'string' || typeof raw.sig !== 'string') return null;
    const jsonBytes = new Uint8Array(Buffer.from(raw.jsonBase64, 'base64'));
    const verified = verifyIndex(jsonBytes, raw.sig, publicHex);
    return typeof verified === 'string' ? null : verified;
  } catch {
    return null;
  }
}

/** Writes verified curated index bytes and signature atomically to `index-cache.json`. */
export async function writeCachedIndex(jsonBytes: Uint8Array, sigText: string, dir = managedModsDir()): Promise<void> {
  await mkdir(dir, { recursive: true });
  const payload = JSON.stringify({
    jsonBase64: Buffer.from(jsonBytes.buffer, jsonBytes.byteOffset, jsonBytes.byteLength).toString('base64'),
    sig: sigText.trim(),
  });
  await writeFileAtomic(indexCachePath(dir), Buffer.from(`${payload}\n`, 'utf8'));
}
