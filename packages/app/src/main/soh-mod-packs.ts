// SPDX-License-Identifier: MIT
// .SoH DRMODPK\x1a trailing binary pack chunk reader/writer.
// Layout (all integers big-endian, matching DRYDOCK\x1a v1):
//   0..8:   "DRMODPK\x1a"
//   8..12:  version (uint32, 1)
//   12..16: flags (uint32, 0)
//   16..20: payloadLen (uint32)
//   20..20+payloadLen:
//     uint32 entryCount
//     repeat entryCount:
//       uint16 idLen, utf8 id
//       uint16 versionLen, utf8 version
//       32 bytes raw SHA-256 of pack archive
//       uint32 archiveOffset (from start of archive data section)
//       uint32 archiveLen
//     concatenated pack archive bytes
//   end..end+4: CRC-32 of bytes [0..end)
// Sits immediately after the v1 DRYDOCK\x1a block's CRC-32 (or after the .SoH design bytes if no v1 block is present).
// Never modifies v1 companion JSON and never auto-installs or executes packs.
import { ID_RE, MODS_KEY, readManifest, sha256Hex, verifyBytesSignature, VERSION_RE } from './mods';
import { crc32, normalizeModArchiveEntries, parseZipArchive } from './mods-manager';

export const MOD_PACK_MAGIC = 'DRMODPK\x1a';
export const MAX_MOD_PACK_CHUNK_BYTES = 25 * 1024 * 1024;
const MAGIC_BYTES = Buffer.from(MOD_PACK_MAGIC, 'latin1');
const V1_MARK = Buffer.from('DRYDOCK\x1a', 'latin1');
const SOH_FILE_TYPE = 0x24;
const CHUNK_VERSION = 1;
const CHUNK_HEADER_BYTES = 20;
const CHUNK_TRAILER_BYTES = 4;
const V1_HEADER_BYTES = 24;
const MAX_ENTRIES = 64;

export type BundledPackStatus = 'installed' | 'outdated' | 'missing' | 'invalid' | 'unsigned';

export interface BundledPackEntry {
  readonly id: string;
  readonly version: string;
  readonly sha256: string;
  readonly bytes: Uint8Array;
}

export interface InspectedBundledPack {
  readonly id: string;
  readonly version: string;
  readonly sha256: string;
  readonly status: BundledPackStatus;
  readonly why?: string;
}

function designEndOf(buf: Buffer): number | null {
  if (buf.length < 6 || buf[0] !== SOH_FILE_TYPE) return null;
  const end = buf.readUInt32BE(2) + 6;
  return end <= buf.length ? end : null;
}

/** Finds the byte offset immediately after the v1 DRYDOCK\x1a block (if present), or right after design bytes. */
export function findPackChunkOffset(fileBytes: Uint8Array): number | null {
  const buf = Buffer.from(fileBytes.buffer, fileBytes.byteOffset, fileBytes.byteLength);
  const designEnd = designEndOf(buf);
  if (designEnd === null) return null;

  if (designEnd + V1_HEADER_BYTES + 4 <= buf.length && buf.subarray(designEnd, designEnd + 8).equals(V1_MARK)) {
    const packedLen = buf.readUInt32BE(designEnd + 20);
    const v1End = designEnd + V1_HEADER_BYTES + packedLen + 4;
    if (v1End > buf.length) return null;
    return v1End;
  }

  return designEnd;
}

/** Parses a DRMODPK\x1a chunk starting at `offset` in `buf`. Returns null when magic is absent; throws on malformed/oversized/bad-CRC chunks. */
function parseChunkAt(buf: Buffer, offset: number): readonly BundledPackEntry[] | null {
  if (offset + 8 > buf.length || !buf.subarray(offset, offset + 8).equals(MAGIC_BYTES)) {
    return null;
  }
  if (offset + CHUNK_HEADER_BYTES + CHUNK_TRAILER_BYTES > buf.length) {
    throw new Error('DRMODPK chunk is truncated');
  }
  const version = buf.readUInt32BE(offset + 8);
  if (version !== CHUNK_VERSION) {
    throw new Error(`Unsupported DRMODPK version: ${version}`);
  }
  const payloadLen = buf.readUInt32BE(offset + 16);
  const totalChunkBytes = CHUNK_HEADER_BYTES + payloadLen + CHUNK_TRAILER_BYTES;
  if (totalChunkBytes > MAX_MOD_PACK_CHUNK_BYTES) {
    throw new Error(`DRMODPK chunk exceeds ${MAX_MOD_PACK_CHUNK_BYTES} bytes`);
  }
  if (offset + totalChunkBytes > buf.length) {
    throw new Error('DRMODPK chunk is truncated');
  }

  const crcOffset = offset + CHUNK_HEADER_BYTES + payloadLen;
  const expectedCrc = buf.readUInt32BE(crcOffset);
  const actualCrc = crc32(buf.subarray(offset, crcOffset));
  if (actualCrc !== expectedCrc) {
    throw new Error('DRMODPK chunk CRC-32 mismatch');
  }

  const payload = buf.subarray(offset + CHUNK_HEADER_BYTES, crcOffset);
  if (payload.length < 4) throw new Error('DRMODPK payload is too short');
  const entryCount = payload.readUInt32BE(0);
  if (entryCount > MAX_ENTRIES) throw new Error(`DRMODPK has too many entries (${entryCount})`);

  interface Meta {
    id: string;
    version: string;
    sha256: string;
    archiveOffset: number;
    archiveLen: number;
  }
  const metas: Meta[] = [];
  let pos = 4;
  for (let i = 0; i < entryCount; i++) {
    if (pos + 2 > payload.length) throw new Error('DRMODPK entry table is truncated');
    const idLen = payload.readUInt16BE(pos);
    pos += 2;
    if (pos + idLen + 2 > payload.length) throw new Error('DRMODPK entry table is truncated');
    const id = payload.subarray(pos, pos + idLen).toString('utf8');
    pos += idLen;
    const versionLen = payload.readUInt16BE(pos);
    pos += 2;
    if (pos + versionLen + 32 + 8 > payload.length) throw new Error('DRMODPK entry table is truncated');
    const entryVersion = payload.subarray(pos, pos + versionLen).toString('utf8');
    pos += versionLen;
    const sha256 = payload.subarray(pos, pos + 32).toString('hex');
    pos += 32;
    const archiveOffset = payload.readUInt32BE(pos);
    pos += 4;
    const archiveLen = payload.readUInt32BE(pos);
    pos += 4;
    if (!ID_RE.test(id)) throw new Error(`Invalid bundled pack id: "${id}"`);
    if (!VERSION_RE.test(entryVersion)) throw new Error(`Invalid bundled pack version for "${id}": "${entryVersion}"`);
    metas.push({ id, version: entryVersion, sha256, archiveOffset, archiveLen });
  }

  const dataBase = pos;
  const dataLen = payload.length - dataBase;
  const out: BundledPackEntry[] = [];
  const seenIds = new Set<string>();
  for (const m of metas) {
    if (seenIds.has(m.id)) throw new Error(`Duplicate bundled pack id: "${m.id}"`);
    seenIds.add(m.id);
    if (m.archiveOffset + m.archiveLen > dataLen) {
      throw new Error(`Bundled pack "${m.id}" extends past chunk end`);
    }
    const bytes = new Uint8Array(payload.subarray(dataBase + m.archiveOffset, dataBase + m.archiveOffset + m.archiveLen));
    out.push({ id: m.id, version: m.version, sha256: m.sha256, bytes });
  }
  return out;
}

/** Reads the trailing `DRMODPK\x1a` chunk from a `.SoH` buffer. Returns null if absent; throws if corrupted or oversized. */
export function readModPackChunk(fileBytes: Uint8Array): readonly BundledPackEntry[] | null {
  const buf = Buffer.from(fileBytes.buffer, fileBytes.byteOffset, fileBytes.byteLength);
  const offset = findPackChunkOffset(fileBytes);
  if (offset === null) return null;
  return parseChunkAt(buf, offset);
}

/**
 * Extracts the exact raw trailing `DRMODPK\x1a` chunk bytes (header + payload + CRC-32) after verifying CRC-32 and bounds.
 * Returns null if no chunk is present; throws if corrupted or oversized.
 */
export function extractRawModPackChunk(fileBytes: Uint8Array): Uint8Array | null {
  const buf = Buffer.from(fileBytes.buffer, fileBytes.byteOffset, fileBytes.byteLength);
  const offset = findPackChunkOffset(fileBytes);
  if (offset === null || offset + 8 > buf.length || !buf.subarray(offset, offset + 8).equals(MAGIC_BYTES)) {
    return null;
  }
  if (offset + CHUNK_HEADER_BYTES + CHUNK_TRAILER_BYTES > buf.length) {
    throw new Error('DRMODPK chunk is truncated');
  }
  const version = buf.readUInt32BE(offset + 8);
  if (version !== CHUNK_VERSION) {
    throw new Error(`Unsupported DRMODPK version: ${version}`);
  }
  const payloadLen = buf.readUInt32BE(offset + 16);
  const totalChunkBytes = CHUNK_HEADER_BYTES + payloadLen + CHUNK_TRAILER_BYTES;
  if (totalChunkBytes > MAX_MOD_PACK_CHUNK_BYTES) {
    throw new Error(`DRMODPK chunk exceeds ${MAX_MOD_PACK_CHUNK_BYTES} bytes`);
  }
  if (offset + totalChunkBytes > buf.length) {
    throw new Error('DRMODPK chunk is truncated');
  }
  const crcOffset = offset + CHUNK_HEADER_BYTES + payloadLen;
  if (crc32(buf.subarray(offset, crcOffset)) !== buf.readUInt32BE(crcOffset)) {
    throw new Error('DRMODPK chunk CRC-32 mismatch');
  }
  return new Uint8Array(buf.subarray(offset, offset + totalChunkBytes));
}

/**
 * Appends (or replaces) a raw verified `DRMODPK\x1a` chunk verbatim behind a `.SoH` buffer, preserving exact bytes and CRC-32.
 */
export function withRawModPackChunk(sohBytes: Uint8Array, rawChunk: Uint8Array | null): Uint8Array {
  const buf = Buffer.from(sohBytes.buffer, sohBytes.byteOffset, sohBytes.byteLength);
  const baseOffset = findPackChunkOffset(sohBytes);
  const prefix =
    baseOffset !== null && baseOffset + 8 <= buf.length && buf.subarray(baseOffset, baseOffset + 8).equals(MAGIC_BYTES)
      ? buf.subarray(0, baseOffset)
      : buf;
  if (rawChunk === null || rawChunk.byteLength === 0) return new Uint8Array(prefix);
  if (rawChunk.byteLength > MAX_MOD_PACK_CHUNK_BYTES) {
    throw new Error(`DRMODPK chunk exceeds maximum size of ${MAX_MOD_PACK_CHUNK_BYTES} bytes`);
  }
  return new Uint8Array(Buffer.concat([prefix, Buffer.from(rawChunk.buffer, rawChunk.byteOffset, rawChunk.byteLength)]));
}

/** Computes the exact serialized byte size of a `DRMODPK\x1a` chunk for the given entries. */
export function estimateModPackChunkBytes(packs: readonly BundledPackEntry[]): number {
  if (packs.length === 0) return 0;
  let total = CHUNK_HEADER_BYTES + 4 + CHUNK_TRAILER_BYTES;
  for (const pack of packs) {
    total += 2 + Buffer.byteLength(pack.id, 'utf8') + 2 + Buffer.byteLength(pack.version, 'utf8') + 32 + 8 + pack.bytes.byteLength;
  }
  return total;
}

/**
 * Preserves untouched `existing` `BundledPackEntry` objects byte-for-byte (even for packs not installed locally)
 * for IDs remaining in `wantedIds`, drops unchecked IDs, adds newly checked IDs from `available`,
 * and enforces `MAX_MOD_PACK_CHUNK_BYTES` (25 MiB) and `MAX_ENTRIES`.
 */
export function mergeBundledPackEntries(
  existing: readonly BundledPackEntry[],
  wantedIds: readonly string[],
  available: ReadonlyMap<string, BundledPackEntry>,
): { readonly ok: true; readonly entries: readonly BundledPackEntry[]; readonly totalBytes: number } | { readonly ok: false; readonly reason: string; readonly totalBytes: number } {
  const wantedSet = new Set<string>();
  const wantedOrder: string[] = [];
  for (const id of wantedIds) {
    if (!ID_RE.test(id)) {
      return { ok: false, reason: `Invalid pack id: "${id}"`, totalBytes: estimateModPackChunkBytes(existing) };
    }
    if (!wantedSet.has(id)) {
      wantedSet.add(id);
      wantedOrder.push(id);
    }
  }

  const next: BundledPackEntry[] = [];
  const kept = new Set<string>();

  // Preserve untouched existing entries verbatim first (even when not installed locally).
  for (const entry of existing) {
    if (!wantedSet.has(entry.id)) continue;
    next.push(entry);
    kept.add(entry.id);
  }

  // Append newly checked packs from locally available signed entries.
  for (const id of wantedOrder) {
    if (kept.has(id)) continue;
    const candidate = available.get(id);
    if (!candidate) {
      return {
        ok: false,
        reason: `Pack "${id}" is not installed locally or cannot be bundled.`,
        totalBytes: estimateModPackChunkBytes(next),
      };
    }
    next.push(candidate);
    kept.add(id);
  }

  if (next.length > MAX_ENTRIES) {
    return {
      ok: false,
      reason: `Cannot bundle more than ${MAX_ENTRIES} packs.`,
      totalBytes: estimateModPackChunkBytes(next),
    };
  }

  const totalBytes = estimateModPackChunkBytes(next);
  if (totalBytes > MAX_MOD_PACK_CHUNK_BYTES) {
    return {
      ok: false,
      reason: `Bundled packs exceed maximum size of ${MAX_MOD_PACK_CHUNK_BYTES} bytes (${totalBytes} bytes).`,
      totalBytes,
    };
  }

  return { ok: true, entries: next, totalBytes };
}

/**
 * Appends (or replaces) the trailing `DRMODPK\x1a` chunk behind a `.SoH` buffer without modifying design bytes or v1 `DRYDOCK\x1a` JSON.
 * Enforces `MAX_MOD_PACK_CHUNK_BYTES` (25 MiB).
 */
export function writeModPackChunk(sohBytes: Uint8Array, packs: readonly BundledPackEntry[]): Uint8Array {
  const buf = Buffer.from(sohBytes.buffer, sohBytes.byteOffset, sohBytes.byteLength);
  const baseOffset = findPackChunkOffset(sohBytes);
  const prefix = baseOffset !== null && baseOffset + 8 <= buf.length && buf.subarray(baseOffset, baseOffset + 8).equals(MAGIC_BYTES) ? buf.subarray(0, baseOffset) : buf;

  if (packs.length === 0) return new Uint8Array(prefix);
  if (packs.length > MAX_ENTRIES) throw new Error(`Cannot bundle more than ${MAX_ENTRIES} packs`);

  const tableParts: Buffer[] = [];
  const dataParts: Buffer[] = [];
  const countBuf = Buffer.alloc(4);
  countBuf.writeUInt32BE(packs.length, 0);
  tableParts.push(countBuf);

  const seenIds = new Set<string>();
  let dataOffset = 0;
  for (const pack of packs) {
    if (!ID_RE.test(pack.id)) throw new Error(`Invalid bundled pack id: "${pack.id}"`);
    if (!VERSION_RE.test(pack.version)) throw new Error(`Invalid bundled pack version: "${pack.version}"`);
    if (seenIds.has(pack.id)) throw new Error(`Duplicate bundled pack id: "${pack.id}"`);
    seenIds.add(pack.id);

    const actualSha = sha256Hex(pack.bytes);
    const wantedSha = pack.sha256.trim().toLowerCase();
    if (!/^[0-9a-f]{64}$/.test(wantedSha) || actualSha !== wantedSha) {
      throw new Error(`SHA-256 mismatch for bundled pack "${pack.id}"`);
    }

    const idBuf = Buffer.from(pack.id, 'utf8');
    const verBuf = Buffer.from(pack.version, 'utf8');
    const entryBuf = Buffer.alloc(2 + idBuf.length + 2 + verBuf.length + 32 + 8);
    let p = 0;
    entryBuf.writeUInt16BE(idBuf.length, p);
    p += 2;
    idBuf.copy(entryBuf, p);
    p += idBuf.length;
    entryBuf.writeUInt16BE(verBuf.length, p);
    p += 2;
    verBuf.copy(entryBuf, p);
    p += verBuf.length;
    Buffer.from(wantedSha, 'hex').copy(entryBuf, p);
    p += 32;
    entryBuf.writeUInt32BE(dataOffset, p);
    p += 4;
    entryBuf.writeUInt32BE(pack.bytes.byteLength, p);

    tableParts.push(entryBuf);
    dataParts.push(Buffer.from(pack.bytes.buffer, pack.bytes.byteOffset, pack.bytes.byteLength));
    dataOffset += pack.bytes.byteLength;
  }

  const payload = Buffer.concat([...tableParts, ...dataParts]);
  const totalChunkBytes = CHUNK_HEADER_BYTES + payload.length + CHUNK_TRAILER_BYTES;
  if (totalChunkBytes > MAX_MOD_PACK_CHUNK_BYTES) {
    throw new Error(`DRMODPK chunk exceeds maximum size of ${MAX_MOD_PACK_CHUNK_BYTES} bytes`);
  }

  const header = Buffer.alloc(CHUNK_HEADER_BYTES);
  MAGIC_BYTES.copy(header, 0);
  header.writeUInt32BE(CHUNK_VERSION, 8);
  header.writeUInt32BE(0, 12);
  header.writeUInt32BE(payload.length, 16);

  const chunkBody = Buffer.concat([header, payload]);
  const trailer = Buffer.alloc(CHUNK_TRAILER_BYTES);
  trailer.writeUInt32BE(crc32(chunkBody), 0);

  return new Uint8Array(Buffer.concat([prefix, chunkBody, trailer]));
}

function compareSemver(a: string, b: string): number {
  const pa = a.split('.').map(Number);
  const pb = b.split('.').map(Number);
  for (let i = 0; i < 3; i++) {
    const d = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (d !== 0) return d;
  }
  return 0;
}

/**
 * Inspects bundled packs inside a `.SoH` `DRMODPK\x1a` chunk without writing to disk or executing anything.
 * Verifies chunk CRC-32, archive SHA-256, safe ZIP paths, manifest, file hashes, and `mod.sig`.
 */
export function inspectBundledPacks(
  fileBytes: Uint8Array,
  installed: ReadonlyMap<string, string>,
  publicKey = MODS_KEY,
): readonly InspectedBundledPack[] {
  let entries: readonly BundledPackEntry[] | null;
  try {
    entries = readModPackChunk(fileBytes);
  } catch (err) {
    return [
      {
        id: 'chunk',
        version: '0.0.0',
        sha256: '',
        status: 'invalid',
        why: err instanceof Error ? err.message : 'Invalid DRMODPK chunk',
      },
    ];
  }
  if (!entries || entries.length === 0) return [];

  const results: InspectedBundledPack[] = [];
  for (const entry of entries) {
    const actualSha = sha256Hex(entry.bytes);
    if (actualSha !== entry.sha256) {
      results.push({ id: entry.id, version: entry.version, sha256: entry.sha256, status: 'invalid', why: 'archive SHA-256 mismatch' });
      continue;
    }

    let files: Map<string, Uint8Array>;
    try {
      const raw = parseZipArchive(entry.bytes, { maxArchiveBytes: MAX_MOD_PACK_CHUNK_BYTES });
      files = normalizeModArchiveEntries(raw);
    } catch (err) {
      results.push({
        id: entry.id,
        version: entry.version,
        sha256: entry.sha256,
        status: 'invalid',
        why: err instanceof Error ? err.message : 'invalid archive',
      });
      continue;
    }

    const manifestBytes = files.get('mod.json');
    if (!manifestBytes) {
      results.push({ id: entry.id, version: entry.version, sha256: entry.sha256, status: 'invalid', why: 'missing mod.json' });
      continue;
    }
    const manifest = readManifest(Buffer.from(manifestBytes).toString('utf8'));
    if (typeof manifest === 'string') {
      results.push({ id: entry.id, version: entry.version, sha256: entry.sha256, status: 'invalid', why: manifest });
      continue;
    }
    if (manifest.id !== entry.id || manifest.version !== entry.version) {
      results.push({ id: entry.id, version: entry.version, sha256: entry.sha256, status: 'invalid', why: 'manifest id/version mismatch' });
      continue;
    }

    let hashErr: string | null = null;
    for (const name of files.keys()) {
      if (name === 'mod.json' || name === 'mod.sig') continue;
      if (!(name in manifest.files)) {
        hashErr = `unlisted file: ${name}`;
        break;
      }
    }
    if (hashErr === null) {
      for (const [name, expected] of Object.entries(manifest.files)) {
        const data = files.get(name);
        if (!data) {
          hashErr = `missing file: ${name}`;
          break;
        }
        if (sha256Hex(data) !== expected) {
          hashErr = `hash mismatch: ${name}`;
          break;
        }
      }
    }
    if (hashErr !== null) {
      results.push({ id: entry.id, version: entry.version, sha256: entry.sha256, status: 'invalid', why: hashErr });
      continue;
    }

    const sigBytes = files.get('mod.sig');
    if (!sigBytes || publicKey === '') {
      results.push({ id: entry.id, version: entry.version, sha256: entry.sha256, status: 'unsigned' });
      continue;
    }
    const badSig = verifyBytesSignature(manifestBytes, Buffer.from(sigBytes).toString('utf8'), publicKey);
    if (badSig !== null) {
      results.push({ id: entry.id, version: entry.version, sha256: entry.sha256, status: 'invalid', why: badSig });
      continue;
    }

    const existingVer = installed.get(entry.id);
    if (existingVer === undefined) {
      results.push({ id: entry.id, version: entry.version, sha256: entry.sha256, status: 'missing' });
    } else if (compareSemver(existingVer, entry.version) < 0) {
      results.push({ id: entry.id, version: entry.version, sha256: entry.sha256, status: 'outdated' });
    } else {
      results.push({ id: entry.id, version: entry.version, sha256: entry.sha256, status: 'installed' });
    }
  }

  return results;
}
