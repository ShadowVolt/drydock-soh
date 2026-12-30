// SPDX-License-Identifier: MIT
// Sandboxed per-mod persistent key-value store under `<userData>/mod-storage/<modId>/`.
// Enforces flat key validation, 512 KB/key, 1024 keys/mod, 8 MB/mod limits, net-delta
// overwrite accounting, path-traversal guards, and atomic temp+fsync+rename writes.
import type { Stats } from 'node:fs';
import { lstat, mkdir, readFile } from 'node:fs/promises';
import { join, resolve, sep } from 'node:path';
import { MAX_STORE_KEY_BYTES, MAX_STORE_KEYS, MAX_STORE_TOTAL_BYTES } from '../shared/mods/limits';
import { MOD_STORAGE_CHANNELS, type ModStorageDelta } from '../shared/mods/protocol';
import { writeFileAtomic } from './file-guard';
import { ID_RE } from './mods';

export { MOD_STORAGE_CHANNELS };

export const STORE_KEY_RE = /^[A-Za-z0-9_.:-]{1,96}$/;
const STORE_PREFIX_RE = /^[A-Za-z0-9_.:-]{0,96}$/;
const STORE_FILE_NAME = 'store.json';
/** Upper bound on serialized JSON (`store.json`): base64(8 MiB) + 1024 keys overhead. */
const MAX_STORE_JSON_BYTES = 16 * 1024 * 1024;

function isMissing(e: unknown): boolean {
  return typeof e === 'object' && e !== null && (e as { code?: unknown }).code === 'ENOENT';
}

async function assertNotSymlink(target: string, label: string, expectDir?: boolean): Promise<boolean> {
  let st: Stats;
  try {
    st = await lstat(target);
  } catch (e) {
    if (isMissing(e)) return false;
    throw e;
  }
  if (st.isSymbolicLink()) {
    throw new Error(`Refusing symlink for mod storage ${label}: "${target}"`);
  }
  if (expectDir === true && !st.isDirectory()) {
    throw new Error(`Mod storage ${label} is not a directory: "${target}"`);
  }
  if (expectDir === false && !st.isFile()) {
    throw new Error(`Mod storage ${label} is not a regular file: "${target}"`);
  }
  return true;
}

function isObj(v: unknown): v is Record<string, unknown> {
  return typeof v === 'object' && v !== null && !Array.isArray(v);
}

function assertValidModId(modId: string): void {
  if (
    typeof modId !== 'string' ||
    modId.includes('\0') ||
    modId.includes('/') ||
    modId.includes('\\') ||
    modId.includes('..') ||
    !ID_RE.test(modId)
  ) {
    throw new Error(`Invalid mod ID for storage: "${String(modId)}"`);
  }
}

function assertValidKey(key: string): void {
  if (
    typeof key !== 'string' ||
    key.includes('\0') ||
    key.includes('/') ||
    key.includes('\\') ||
    key.includes('..') ||
    !STORE_KEY_RE.test(key)
  ) {
    throw new Error(`Invalid storage key: "${String(key)}"`);
  }
}

function assertValidPrefix(prefix: string): void {
  if (
    typeof prefix !== 'string' ||
    prefix.includes('\0') ||
    prefix.includes('/') ||
    prefix.includes('\\') ||
    prefix.includes('..') ||
    !STORE_PREFIX_RE.test(prefix)
  ) {
    throw new Error(`Invalid storage prefix: "${String(prefix)}"`);
  }
}

function totalBytesOf(store: ReadonlyMap<string, Uint8Array>): number {
  let total = 0;
  for (const val of store.values()) total += val.byteLength;
  return total;
}

function cloneBytes(bytes: Uint8Array): Uint8Array {
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);
  return copy;
}

/**
 * Sandboxed persistent KV store isolated per mod under `<baseDir>/<modId>/store.json`.
 * All mutating operations validate the full batch before committing and persist atomically.
 */
export class ModStorage {
  private readonly baseDir: string;
  private readonly caches = new Map<string, Map<string, Uint8Array>>();
  private readonly loadPromises = new Map<string, Promise<Map<string, Uint8Array>>>();
  private readonly writeChains = new Map<string, Promise<void>>();

  constructor(baseDir: string) {
    this.baseDir = resolve(baseDir);
  }

  private modDir(modId: string): string {
    assertValidModId(modId);
    const dir = resolve(this.baseDir, modId);
    const rootPrefix = this.baseDir.endsWith(sep) ? this.baseDir : `${this.baseDir}${sep}`;
    if (!dir.startsWith(rootPrefix)) {
      throw new Error(`Storage path escapes sandbox for mod "${modId}"`);
    }
    return dir;
  }

  private storePath(modId: string): string {
    return join(this.modDir(modId), STORE_FILE_NAME);
  }

  private async ensureLoaded(modId: string): Promise<Map<string, Uint8Array>> {
    assertValidModId(modId);
    const cached = this.caches.get(modId);
    if (cached) return cached;
    const inflight = this.loadPromises.get(modId);
    if (inflight) return inflight;

    const promise = (async (): Promise<Map<string, Uint8Array>> => {
      const dir = this.modDir(modId);
      const filePath = join(dir, STORE_FILE_NAME);
      const map = new Map<string, Uint8Array>();
      if (!(await assertNotSymlink(this.baseDir, 'root', true))) {
        this.caches.set(modId, map);
        return map;
      }
      if (!(await assertNotSymlink(dir, `directory for "${modId}"`, true))) {
        this.caches.set(modId, map);
        return map;
      }
      if (!(await assertNotSymlink(filePath, `file for "${modId}"`, false))) {
        this.caches.set(modId, map);
        return map;
      }
      let buf: Buffer;
      try {
        buf = await readFile(filePath);
      } catch (e) {
        if (isMissing(e)) {
          this.caches.set(modId, map);
          return map;
        }
        throw e;
      }
      if (buf.byteLength > MAX_STORE_JSON_BYTES) {
        console.warn(
          `[mod-storage] Ignoring oversized store.json for "${modId}" (${buf.byteLength} > ${MAX_STORE_JSON_BYTES} bytes)`,
        );
      } else {
        let parsed: unknown;
        try {
          parsed = JSON.parse(buf.toString('utf8'));
        } catch (err) {
          const msg = err instanceof Error ? err.message : String(err);
          console.warn(`[mod-storage] Ignoring corrupt store.json for "${modId}": ${msg}`);
          parsed = undefined;
        }
        if (parsed !== undefined && !isObj(parsed)) {
          console.warn(`[mod-storage] Ignoring invalid store.json for "${modId}": root value must be an object`);
        } else if (isObj(parsed)) {
          let total = 0;
          for (const [k, v] of Object.entries(parsed)) {
            if (map.size >= MAX_STORE_KEYS) break;
            if (!STORE_KEY_RE.test(k) || k.includes('..') || typeof v !== 'string') continue;
            const raw = Buffer.from(v, 'base64');
            if (raw.byteLength > MAX_STORE_KEY_BYTES) continue;
            if (total + raw.byteLength > MAX_STORE_TOTAL_BYTES) break;
            total += raw.byteLength;
            map.set(k, new Uint8Array(raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.byteLength)));
          }
        }
      }
      this.caches.set(modId, map);
      return map;
    })();

    this.loadPromises.set(modId, promise);
    try {
      return await promise;
    } finally {
      this.loadPromises.delete(modId);
    }
  }

  private enqueueMutation(modId: string, fn: () => Promise<void>): Promise<void> {
    const prev = this.writeChains.get(modId) ?? Promise.resolve();
    const next = prev.catch(() => undefined).then(fn);
    const tracked = next.catch(() => undefined);
    this.writeChains.set(modId, tracked);
    return next.finally(() => {
      if (this.writeChains.get(modId) === tracked) {
        this.writeChains.delete(modId);
      }
    });
  }

  private async persistSnapshot(modId: string, snapshot: Map<string, Uint8Array>): Promise<void> {
    const dir = this.modDir(modId);
    await assertNotSymlink(this.baseDir, 'root', true);
    await assertNotSymlink(dir, `directory for "${modId}"`, true);
    await mkdir(dir, { recursive: true });
    const obj: Record<string, string> = Object.create(null) as Record<string, string>;
    const keys = [...snapshot.keys()].sort();
    for (const k of keys) {
      const bytes = snapshot.get(k)!;
      obj[k] = Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength).toString('base64');
    }
    const payload = Buffer.from(`${JSON.stringify(obj)}\n`, 'utf8');
    await writeFileAtomic(join(dir, STORE_FILE_NAME), payload);
  }

  /** Returns a fresh map copy of all stored KV pairs (<= 8 MB) for worker pre-loading. */
  async loadAll(modId: string): Promise<Record<string, Uint8Array>> {
    const store = await this.ensureLoaded(modId);
    const out: Record<string, Uint8Array> = {};
    for (const [k, v] of store) {
      Object.defineProperty(out, k, {
        value: cloneBytes(v),
        enumerable: true,
        writable: true,
        configurable: true,
      });
    }
    return out;
  }

  /** Reads a single key, returning a cloned buffer or `null` when absent. */
  async get(modId: string, key: string): Promise<Uint8Array | null> {
    assertValidKey(key);
    const store = await this.ensureLoaded(modId);
    const val = store.get(key);
    return val ? cloneBytes(val) : null;
  }

  /** Lists all stored keys beginning with `prefix`, sorted lexicographically. */
  async list(modId: string, prefix = ''): Promise<string[]> {
    assertValidPrefix(prefix);
    const store = await this.ensureLoaded(modId);
    const out: string[] = [];
    for (const k of store.keys()) {
      if (k.startsWith(prefix)) out.push(k);
    }
    out.sort();
    return out;
  }

  /** Sets a single key atomically with net-delta accounting. */
  async set(modId: string, key: string, data: Uint8Array): Promise<void> {
    await this.applyDeltas(modId, [{ op: 'set', key, data }]);
  }

  /** Deletes a single key atomically if present. */
  async del(modId: string, key: string): Promise<void> {
    await this.applyDeltas(modId, [{ op: 'del', key }]);
  }

  /** Validates and atomically applies a batch of `set`/`del` deltas with proper net-delta accounting. Cache updates only after disk commit succeeds. */
  async applyDeltas(modId: string, deltas: readonly ModStorageDelta[]): Promise<void> {
    assertValidModId(modId);
    if (deltas.length === 0) return;

    await this.enqueueMutation(modId, async () => {
      const store = await this.ensureLoaded(modId);
      const staged = new Map<string, Uint8Array>(store);
      let total = totalBytesOf(staged);
      let changed = false;

      for (const delta of deltas) {
        if (!delta || typeof delta !== 'object') {
          throw new Error('Invalid storage delta entry');
        }
        if (delta.op === 'del') {
          assertValidKey(delta.key);
          const existing = staged.get(delta.key);
          if (existing) {
            total -= existing.byteLength;
            staged.delete(delta.key);
            changed = true;
          }
          continue;
        }
        if (delta.op === 'set') {
          assertValidKey(delta.key);
          if (!(delta.data instanceof Uint8Array)) {
            throw new Error(`Storage value for "${delta.key}" must be a Uint8Array`);
          }
          if (delta.data.byteLength > MAX_STORE_KEY_BYTES) {
            throw new Error(
              `Storage value for "${delta.key}" exceeds ${MAX_STORE_KEY_BYTES} bytes (got ${delta.data.byteLength})`,
            );
          }
          const existing = staged.get(delta.key);
          const nextCount = existing ? staged.size : staged.size + 1;
          if (nextCount > MAX_STORE_KEYS) {
            throw new Error(`Mod storage key limit exceeded (max ${MAX_STORE_KEYS} keys for "${modId}")`);
          }
          const nextTotal = total - (existing ? existing.byteLength : 0) + delta.data.byteLength;
          if (nextTotal > MAX_STORE_TOTAL_BYTES) {
            throw new Error(
              `Mod storage total limit exceeded (max ${MAX_STORE_TOTAL_BYTES} bytes for "${modId}")`,
            );
          }
          staged.set(delta.key, cloneBytes(delta.data));
          total = nextTotal;
          changed = true;
          continue;
        }
        throw new Error(`Unknown storage delta op: "${String((delta as { op?: unknown }).op)}"`);
      }

      if (!changed) return;
      await this.persistSnapshot(modId, staged);
      this.caches.set(modId, staged);
    });
  }

  /** Awaits all in-flight atomic disk writes. */
  async flushAll(): Promise<void> {
    await Promise.all([...this.writeChains.values()]);
  }
}
