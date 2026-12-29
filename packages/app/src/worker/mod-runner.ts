// SPDX-License-Identifier: MIT
// One mod at work, wherever it runs: no worker API here and no page's. mod-worker.ts puts it in a worker; the tests run it as it is.
// It is the host of the mod API 1.2 (api/osm.h of the mods' repository): the module's imports are the API's calls, answered from the
// ship that was fed last, and its exports are called as the hook calls them in the game.
//
// The module reaches nothing but these calls and its own memory. A number from it is never trusted: a place outside its memory, a
// count over the limits, a path traversal, or a text without an end refuses the call, not Preview.
import type { Vec3 } from '@drydock-soh/core/api';
import type { DisplayKind, PreviewModShip } from '@drydock-soh/core-rs';
import { eventsBetween } from '../shared/mods/events';
import { inDisplay } from '../shared/mods/frames';
import {
  API_VERSION,
  LAYOUT,
  putContact,
  putDisplayInfo,
  putEvent,
  putMapLane,
  putMapStar,
  putNeed,
  putRoom,
  putShipState,
  putShot,
  putStation,
  putSystem,
  putText,
  putWeapon,
  putWhere,
  type ModMapLaneInput,
  type ModMapStarInput,
  type ModNeedInput,
  type ModRoomInput,
  type ModShotInput,
  type ModWeaponInput,
  type ModWhereInput,
} from '../shared/mods/layout';
import { MOST_CONTACTS, MOST_INDICES, MOST_LOG_LINES, MOST_MEMORY, MOST_PACE, MOST_PIXELS, MOST_POINTS, MOST_STEPS, MOST_TEXT_BYTES, PACE } from '../shared/mods/limits';
import type {
  ModAssetPackData,
  ModAudioChannel,
  ModAudioCmd,
  ModEffects,
  ModLight,
  ModManifest,
  ModMeshCmd,
  ModOption,
  ModParticle,
  ModPictures,
  ModRoomLightScale,
  ModTaggedPartInfo,
  ModUse,
  Piece,
  Scene,
  ShownDisplay,
  StagedFolderData,
  Step,
} from '../shared/mods/protocol';

const MAX_MOD_LIGHTS = 16;
const MAX_PARTICLES = 2_048;
const IS_LITTLE_ENDIAN = new Uint16Array(new Uint8Array([1, 0]).buffer)[0] === 1;

/** Merges consecutive runs of 2+ 'mesh' pieces into one vertex-colored mesh piece preserving painter's order. */
function coalesceScenePieces(pieces: readonly Piece[]): Piece[] {
  const out: Piece[] = [];
  let i = 0;
  while (i < pieces.length) {
    const first = pieces[i]!;
    if (first.kind !== 'mesh') {
      out.push(first);
      i++;
      continue;
    }
    let j = i + 1;
    while (j < pieces.length && pieces[j]!.kind === 'mesh') j++;
    if (j - i === 1) {
      out.push(first);
      i = j;
      continue;
    }
    let totalVerts = 0;
    let totalIdx = 0;
    for (let k = i; k < j; k++) {
      const p = pieces[k] as Extract<Piece, { kind: 'mesh' }>;
      totalVerts += p.xyz.length / 3;
      totalIdx += p.triangles.length;
    }
    const xyz = new Float32Array(totalVerts * 3);
    const triangles = new Uint32Array(totalIdx);
    const vertexColors = new Uint8Array(totalVerts * 4);
    let vOff = 0;
    let idxOff = 0;
    for (let k = i; k < j; k++) {
      const p = pieces[k] as Extract<Piece, { kind: 'mesh' }>;
      const vCount = p.xyz.length / 3;
      xyz.set(p.xyz, vOff * 3);
      for (let t = 0; t < p.triangles.length; t++) {
        triangles[idxOff + t] = p.triangles[t]! + vOff;
      }
      if (p.vertexColors && p.vertexColors.length >= vCount * 4) {
        vertexColors.set(p.vertexColors.subarray(0, vCount * 4), vOff * 4);
      } else {
        const c = p.rgba >>> 0;
        const r = (c >>> 24) & 255;
        const g = (c >>> 16) & 255;
        const b = (c >>> 8) & 255;
        const a = c & 255;
        const base = vOff * 4;
        for (let v = 0; v < vCount; v++) {
          const o = base + v * 4;
          vertexColors[o] = r;
          vertexColors[o + 1] = g;
          vertexColors[o + 2] = b;
          vertexColors[o + 3] = a;
        }
      }
      vOff += vCount;
      idxOff += p.triangles.length;
    }
    out.push({ kind: 'mesh', xyz, triangles, rgba: first.rgba, vertexColors });
    i = j;
  }
  return out;
}
const MAX_CLIP_BYTES = 2 * 1024 * 1024;
const MAX_PACK_BYTES = 16 * 1024 * 1024;
const MAX_MESH_TRIANGLES = 100_000;
const OSM_MESH_DESC_BYTES = 48;
const PART_MESH_HANDLE_BASE = 0x4000_0000;
const MAX_IMAGE_DIM = 1024;
const MAX_IMAGE_RGBA_BYTES = 4 * 1024 * 1024;
const MAX_PNG_IDAT_BYTES = 16 * 1024 * 1024;

const PNG_SIGNATURE = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

const CRC32_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let i = 0; i < 256; i++) {
    let c = i;
    for (let k = 0; k < 8; k++) c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[i] = c >>> 0;
  }
  return table;
})();

function crc32Range(data: Uint8Array, start: number, end: number): number {
  let c = 0xffffffff;
  for (let i = start; i < end; i++) {
    c = CRC32_TABLE[(c ^ data[i]!) & 0xff]! ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function adler32(data: Uint8Array): number {
  let s1 = 1;
  let s2 = 0;
  for (let i = 0; i < data.length; i++) {
    s1 = (s1 + data[i]!) % 65521;
    s2 = (s2 + s1) % 65521;
  }
  return ((s2 << 16) | s1) >>> 0;
}

interface HuffTable {
  readonly counts: Int32Array;
  readonly symbols: Int32Array;
  readonly maxBits: number;
}

function buildHuffTable(lengths: ArrayLike<number>, start: number, count: number): HuffTable | null {
  const MAX_BITS = 15;
  const counts = new Int32Array(MAX_BITS + 1);
  let maxBits = 0;
  for (let i = 0; i < count; i++) {
    const len = lengths[start + i]!;
    if (len < 0 || len > MAX_BITS) return null;
    if (len > 0) {
      counts[len] = counts[len]! + 1;
      if (len > maxBits) maxBits = len;
    }
  }
  if (maxBits === 0) return { counts, symbols: new Int32Array(0), maxBits: 0 };
  let left = 1;
  for (let len = 1; len <= MAX_BITS; len++) {
    left = (left << 1) - counts[len]!;
    if (left < 0) return null; // over-subscribed
  }
  const offsets = new Int32Array(MAX_BITS + 1);
  for (let len = 1; len < MAX_BITS; len++) offsets[len + 1] = offsets[len]! + counts[len]!;
  const symbols = new Int32Array(count);
  for (let i = 0; i < count; i++) {
    const len = lengths[start + i]!;
    if (len > 0) {
      const idx = offsets[len]!;
      symbols[idx] = i;
      offsets[len] = idx + 1;
    }
  }
  return { counts, symbols, maxBits };
}

const FIXED_LIT_TABLE = (() => {
  const lens = new Uint8Array(288);
  for (let i = 0; i <= 143; i++) lens[i] = 8;
  for (let i = 144; i <= 255; i++) lens[i] = 9;
  for (let i = 256; i <= 279; i++) lens[i] = 7;
  for (let i = 280; i <= 287; i++) lens[i] = 8;
  return buildHuffTable(lens, 0, 288)!;
})();

const FIXED_DIST_TABLE = (() => {
  const lens = new Uint8Array(32).fill(5);
  return buildHuffTable(lens, 0, 32)!;
})();

const LEN_BASE = new Int32Array([3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258]);
const LEN_EXTRA = new Uint8Array([0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0]);
const DIST_BASE = new Int32Array([1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577]);
const DIST_EXTRA = new Uint8Array([0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13]);
const CLEN_ORDER = new Uint8Array([16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15]);

/** Safe, bounded, pure-JS RFC 1950/1951 zlib inflater (works in Node and browser Web Workers). */
function inflateZlib(src: Uint8Array, expectedBytes: number): Uint8Array | null {
  if (src.length < 6 || expectedBytes < 0 || expectedBytes > MAX_IMAGE_RGBA_BYTES * 2 + 4096) return null;
  const cmf = src[0]!;
  const flg = src[1]!;
  if ((cmf & 0x0f) !== 8 || (cmf >> 4) > 7) return null;
  if (((cmf << 8) | flg) % 31 !== 0) return null;
  if ((flg & 0x20) !== 0) return null; // preset dictionary forbidden in PNG

  const endPos = src.length - 4;
  let bytePos = 2;
  let bitBuf = 0;
  let bitCount = 0;

  const ensureBits = (n: number): boolean => {
    while (bitCount < n) {
      if (bytePos >= endPos) return false;
      bitBuf |= src[bytePos++]! << bitCount;
      bitCount += 8;
    }
    return true;
  };
  const readBits = (n: number): number => {
    if (n === 0) return 0;
    if (!ensureBits(n)) return -1;
    const v = bitBuf & ((1 << n) - 1);
    bitBuf >>>= n;
    bitCount -= n;
    return v;
  };
  const decodeSym = (t: HuffTable): number => {
    let code = 0;
    let first = 0;
    let index = 0;
    for (let len = 1; len <= t.maxBits; len++) {
      if (!ensureBits(1)) return -1;
      code |= bitBuf & 1;
      bitBuf >>>= 1;
      bitCount--;
      const count = t.counts[len]!;
      if (code - count < first) return t.symbols[index + (code - first)]!;
      index += count;
      first = (first + count) << 1;
      code <<= 1;
    }
    return -1;
  };

  const out = new Uint8Array(expectedBytes);
  let outPos = 0;
  let bfinal = 0;

  while (bfinal === 0) {
    bfinal = readBits(1);
    const btype = readBits(2);
    if (bfinal < 0 || btype < 0 || btype === 3) return null;

    if (btype === 0) {
      // Align to byte boundary
      const drop = bitCount & 7;
      bitBuf >>>= drop;
      bitCount -= drop;
      if (bitCount > 0) {
        bytePos -= bitCount >> 3;
        bitBuf = 0;
        bitCount = 0;
      }
      if (bytePos + 4 > endPos) return null;
      const len = src[bytePos]! | (src[bytePos + 1]! << 8);
      const nlen = src[bytePos + 2]! | (src[bytePos + 3]! << 8);
      bytePos += 4;
      if ((len ^ nlen) !== 0xffff) return null;
      if (bytePos + len > endPos || outPos + len > expectedBytes) return null;
      out.set(src.subarray(bytePos, bytePos + len), outPos);
      bytePos += len;
      outPos += len;
      continue;
    }

    let litTable: HuffTable;
    let distTable: HuffTable;
    if (btype === 1) {
      litTable = FIXED_LIT_TABLE;
      distTable = FIXED_DIST_TABLE;
    } else {
      const hlit = readBits(5) + 257;
      const hdist = readBits(5) + 1;
      const hclen = readBits(4) + 4;
      if (hlit < 257 || hlit > 286 || hdist < 1 || hdist > 30 || hclen < 4 || hclen > 19) return null;
      const clens = new Uint8Array(19);
      for (let i = 0; i < hclen; i++) {
        const v = readBits(3);
        if (v < 0) return null;
        clens[CLEN_ORDER[i]!] = v;
      }
      const codeTable = buildHuffTable(clens, 0, 19);
      if (!codeTable || codeTable.maxBits === 0) return null;
      const total = hlit + hdist;
      const lens = new Uint8Array(total);
      let idx = 0;
      while (idx < total) {
        const sym = decodeSym(codeTable);
        if (sym < 0) return null;
        if (sym < 16) {
          lens[idx++] = sym;
        } else {
          let rep = 0;
          let val = 0;
          if (sym === 16) {
            if (idx === 0) return null;
            const e = readBits(2);
            if (e < 0) return null;
            rep = e + 3;
            val = lens[idx - 1]!;
          } else if (sym === 17) {
            const e = readBits(3);
            if (e < 0) return null;
            rep = e + 3;
          } else if (sym === 18) {
            const e = readBits(7);
            if (e < 0) return null;
            rep = e + 11;
          } else {
            return null;
          }
          if (idx + rep > total) return null;
          lens.fill(val, idx, idx + rep);
          idx += rep;
        }
      }
      const lt = buildHuffTable(lens, 0, hlit);
      const dt = buildHuffTable(lens, hlit, hdist);
      if (!lt || !dt) return null;
      litTable = lt;
      distTable = dt;
    }

    while (true) {
      const sym = decodeSym(litTable);
      if (sym < 0) return null;
      if (sym < 256) {
        if (outPos >= expectedBytes) return null;
        out[outPos++] = sym;
      } else if (sym === 256) {
        break;
      } else {
        const li = sym - 257;
        if (li >= LEN_BASE.length) return null;
        const lextra = readBits(LEN_EXTRA[li]!);
        if (lextra < 0) return null;
        const length = LEN_BASE[li]! + lextra;
        const dsym = decodeSym(distTable);
        if (dsym < 0 || dsym >= DIST_BASE.length) return null;
        const dextra = readBits(DIST_EXTRA[dsym]!);
        if (dextra < 0) return null;
        const dist = DIST_BASE[dsym]! + dextra;
        if (dist <= 0 || dist > outPos || outPos + length > expectedBytes) return null;
        for (let k = 0; k < length; k++) {
          out[outPos] = out[outPos - dist]!;
          outPos++;
        }
      }
    }
  }

  if (outPos !== expectedBytes) return null;
  const wantAdler =
    ((src[endPos]! << 24) | (src[endPos + 1]! << 16) | (src[endPos + 2]! << 8) | src[endPos + 3]!) >>> 0;
  if (adler32(out) !== wantAdler) return null;
  return out;
}

function paeth(a: number, b: number, c: number): number {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  if (pb <= pc) return b;
  return c;
}

function unfilterRows(raw: Uint8Array, rawOffset: number, width: number, height: number, bpp: number, rowBytes: number): Uint8Array | null {
  const out = new Uint8Array(height * rowBytes);
  let pos = rawOffset;
  for (let y = 0; y < height; y++) {
    if (pos + 1 + rowBytes > raw.length) return null;
    const filter = raw[pos++]!;
    const rowStart = y * rowBytes;
    const prevStart = (y - 1) * rowBytes;
    if (filter === 0) {
      out.set(raw.subarray(pos, pos + rowBytes), rowStart);
    } else if (filter === 1) {
      for (let x = 0; x < rowBytes; x++) {
        const left = x >= bpp ? out[rowStart + x - bpp]! : 0;
        out[rowStart + x] = (raw[pos + x]! + left) & 0xff;
      }
    } else if (filter === 2) {
      for (let x = 0; x < rowBytes; x++) {
        const up = y > 0 ? out[prevStart + x]! : 0;
        out[rowStart + x] = (raw[pos + x]! + up) & 0xff;
      }
    } else if (filter === 3) {
      for (let x = 0; x < rowBytes; x++) {
        const left = x >= bpp ? out[rowStart + x - bpp]! : 0;
        const up = y > 0 ? out[prevStart + x]! : 0;
        out[rowStart + x] = (raw[pos + x]! + ((left + up) >> 1)) & 0xff;
      }
    } else if (filter === 4) {
      for (let x = 0; x < rowBytes; x++) {
        const left = x >= bpp ? out[rowStart + x - bpp]! : 0;
        const up = y > 0 ? out[prevStart + x]! : 0;
        const upLeft = y > 0 && x >= bpp ? out[prevStart + x - bpp]! : 0;
        out[rowStart + x] = (raw[pos + x]! + paeth(left, up, upLeft)) & 0xff;
      }
    } else {
      return null;
    }
    pos += rowBytes;
  }
  return out;
}

function readSample(row: Uint8Array, rowStart: number, x: number, bitDepth: number, sampleIdx: number, channels: number): number {
  const s = x * channels + sampleIdx;
  if (bitDepth === 8) return row[rowStart + s]!;
  if (bitDepth === 16) return row[rowStart + s * 2]!; // high byte
  const perByte = 8 / bitDepth;
  const byteIdx = rowStart + Math.floor(s / perByte);
  const shift = 8 - bitDepth * ((s % perByte) + 1);
  const mask = (1 << bitDepth) - 1;
  return (row[byteIdx]! >> shift) & mask;
}

function scaleTo8(val: number, bitDepth: number): number {
  if (bitDepth === 8 || bitDepth === 16) return val;
  const maxVal = (1 << bitDepth) - 1;
  return Math.round((val * 255) / maxVal);
}

/**
 * Pure-JS safe PNG-to-RGBA8 decoder (hard cap: 1024x1024 / 4 MB RGBA).
 * Returns null without throwing on any invalid, truncated, corrupt, or oversized input.
 */
export function decodePngToRgba(data: Uint8Array, dimsOnly = false): { readonly width: number; readonly height: number; readonly rgba: Uint8Array } | null {
  try {
    if (data.byteLength < 33) return null;
    for (let i = 0; i < 8; i++) {
      if (data[i] !== PNG_SIGNATURE[i]) return null;
    }
    const view = new DataView(data.buffer, data.byteOffset, data.byteLength);
    let pos = 8;
    let sawIhdr = false;
    let sawIend = false;
    let width = 0;
    let height = 0;
    let bitDepth = 0;
    let colorType = 0;
    let interlace = 0;
    let plte: Uint8Array | null = null;
    let trns: Uint8Array | null = null;
    const idatChunks: Uint8Array[] = [];
    let idatTotal = 0;

    while (pos + 12 <= data.byteLength) {
      const len = view.getUint32(pos, false);
      if (len > 0x7fffffff || pos + 12 + len > data.byteLength) return null;
      const type =
        String.fromCharCode(data[pos + 4]!, data[pos + 5]!, data[pos + 6]!, data[pos + 7]!);
      const dataStart = pos + 8;
      const dataEnd = dataStart + len;
      const storedCrc = view.getUint32(dataEnd, false);
      if (crc32Range(data, pos + 4, dataEnd) !== storedCrc) return null;
      pos = dataEnd + 4;

      if (!sawIhdr) {
        if (type !== 'IHDR' || len !== 13) return null;
        width = view.getUint32(dataStart, false);
        height = view.getUint32(dataStart + 4, false);
        bitDepth = data[dataStart + 8]!;
        colorType = data[dataStart + 9]!;
        const compression = data[dataStart + 10]!;
        const filter = data[dataStart + 11]!;
        interlace = data[dataStart + 12]!;
        if (width === 0 || height === 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM) return null;
        if (width * height * 4 > MAX_IMAGE_RGBA_BYTES) return null;
        if (compression !== 0 || filter !== 0 || (interlace !== 0 && interlace !== 1)) return null;
        const validDepth =
          (colorType === 0 && (bitDepth === 1 || bitDepth === 2 || bitDepth === 4 || bitDepth === 8 || bitDepth === 16)) ||
          (colorType === 2 && (bitDepth === 8 || bitDepth === 16)) ||
          (colorType === 3 && (bitDepth === 1 || bitDepth === 2 || bitDepth === 4 || bitDepth === 8)) ||
          (colorType === 4 && (bitDepth === 8 || bitDepth === 16)) ||
          (colorType === 6 && (bitDepth === 8 || bitDepth === 16));
        if (!validDepth) return null;
        sawIhdr = true;
      } else if (type === 'IHDR') {
        return null;
      } else if (type === 'PLTE') {
        if (len === 0 || len > 768 || len % 3 !== 0) return null;
        plte = data.subarray(dataStart, dataEnd);
      } else if (type === 'tRNS') {
        trns = data.subarray(dataStart, dataEnd);
      } else if (type === 'IDAT') {
        if (idatTotal + len > MAX_PNG_IDAT_BYTES) return null;
        idatChunks.push(data.subarray(dataStart, dataEnd));
        idatTotal += len;
      } else if (type === 'IEND') {
        if (len !== 0) return null;
        sawIend = true;
        break;
      }
    }

    if (!sawIhdr || !sawIend || idatTotal === 0) return null;
    if (colorType === 3 && !plte) return null;

    const channels = colorType === 0 ? 1 : colorType === 2 ? 3 : colorType === 3 ? 1 : colorType === 4 ? 2 : 4;
    const bpp = Math.max(1, (channels * bitDepth) >> 3);
    const adam7X0 = [0, 4, 0, 2, 0, 1, 0];
    const adam7Y0 = [0, 0, 4, 0, 2, 0, 1];
    const adam7DX = [8, 8, 4, 4, 2, 2, 1];
    const adam7DY = [8, 8, 8, 4, 4, 2, 2];

    let expectedRawBytes = 0;
    if (interlace === 0) {
      expectedRawBytes = height * (1 + Math.ceil((width * channels * bitDepth) / 8));
    } else {
      for (let p = 0; p < 7; p++) {
        const pw = width > adam7X0[p]! ? Math.floor((width - 1 - adam7X0[p]!) / adam7DX[p]!) + 1 : 0;
        const ph = height > adam7Y0[p]! ? Math.floor((height - 1 - adam7Y0[p]!) / adam7DY[p]!) + 1 : 0;
        if (pw > 0 && ph > 0) expectedRawBytes += ph * (1 + Math.ceil((pw * channels * bitDepth) / 8));
      }
    }

    let compressed: Uint8Array;
    if (idatChunks.length === 1) {
      compressed = idatChunks[0]!;
    } else {
      compressed = new Uint8Array(idatTotal);
      let off = 0;
      for (const ch of idatChunks) {
        compressed.set(ch, off);
        off += ch.byteLength;
      }
    }

    const inflated = inflateZlib(compressed, expectedRawBytes);
    if (!inflated) return null;
    if (dimsOnly) return { width, height, rgba: new Uint8Array(0) };

    const rgba = new Uint8Array(width * height * 4);
    const writePixel = (px: number, py: number, row: Uint8Array, rowStart: number, sx: number): void => {
      const dst = (py * width + px) * 4;
      if (colorType === 6) {
        rgba[dst] = readSample(row, rowStart, sx, bitDepth, 0, 4);
        rgba[dst + 1] = readSample(row, rowStart, sx, bitDepth, 1, 4);
        rgba[dst + 2] = readSample(row, rowStart, sx, bitDepth, 2, 4);
        rgba[dst + 3] = readSample(row, rowStart, sx, bitDepth, 3, 4);
      } else if (colorType === 2) {
        const r = readSample(row, rowStart, sx, bitDepth, 0, 3);
        const g = readSample(row, rowStart, sx, bitDepth, 1, 3);
        const b = readSample(row, rowStart, sx, bitDepth, 2, 3);
        let a = 255;
        if (trns && trns.length >= 6) {
          const tr = bitDepth === 16 ? trns[0]! : trns[1]!;
          const tg = bitDepth === 16 ? trns[2]! : trns[3]!;
          const tb = bitDepth === 16 ? trns[4]! : trns[5]!;
          if (r === tr && g === tg && b === tb) a = 0;
        }
        rgba[dst] = r;
        rgba[dst + 1] = g;
        rgba[dst + 2] = b;
        rgba[dst + 3] = a;
      } else if (colorType === 0) {
        const rawG = readSample(row, rowStart, sx, bitDepth, 0, 1);
        const g = scaleTo8(rawG, bitDepth);
        let a = 255;
        if (trns && trns.length >= 2) {
          const tg = bitDepth === 16 ? trns[0]! : ((trns[0]! << 8) | trns[1]!);
          if (rawG === tg) a = 0;
        }
        rgba[dst] = g;
        rgba[dst + 1] = g;
        rgba[dst + 2] = g;
        rgba[dst + 3] = a;
      } else if (colorType === 4) {
        const g = readSample(row, rowStart, sx, bitDepth, 0, 2);
        const a = readSample(row, rowStart, sx, bitDepth, 1, 2);
        rgba[dst] = g;
        rgba[dst + 1] = g;
        rgba[dst + 2] = g;
        rgba[dst + 3] = a;
      } else if (colorType === 3 && plte) {
        const idx = readSample(row, rowStart, sx, bitDepth, 0, 1);
        if (idx * 3 + 2 < plte.length) {
          rgba[dst] = plte[idx * 3]!;
          rgba[dst + 1] = plte[idx * 3 + 1]!;
          rgba[dst + 2] = plte[idx * 3 + 2]!;
        }
        rgba[dst + 3] = trns && idx < trns.length ? trns[idx]! : 255;
      }
    };

    if (interlace === 0) {
      const rowBytes = Math.ceil((width * channels * bitDepth) / 8);
      const pixels = unfilterRows(inflated, 0, width, height, bpp, rowBytes);
      if (!pixels) return null;
      for (let y = 0; y < height; y++) {
        const rowStart = y * rowBytes;
        for (let x = 0; x < width; x++) writePixel(x, y, pixels, rowStart, x);
      }
    } else {
      let off = 0;
      for (let p = 0; p < 7; p++) {
        const pw = width > adam7X0[p]! ? Math.floor((width - 1 - adam7X0[p]!) / adam7DX[p]!) + 1 : 0;
        const ph = height > adam7Y0[p]! ? Math.floor((height - 1 - adam7Y0[p]!) / adam7DY[p]!) + 1 : 0;
        if (pw === 0 || ph === 0) continue;
        const rowBytes = Math.ceil((pw * channels * bitDepth) / 8);
        const passPixels = unfilterRows(inflated, off, pw, ph, bpp, rowBytes);
        if (!passPixels) return null;
        off += ph * (1 + rowBytes);
        for (let sy = 0; sy < ph; sy++) {
          const py = adam7Y0[p]! + sy * adam7DY[p]!;
          const rowStart = sy * rowBytes;
          for (let sx = 0; sx < pw; sx++) {
            const px = adam7X0[p]! + sx * adam7DX[p]!;
            writePixel(px, py, passPixels, rowStart, sx);
          }
        }
      }
    }

    return { width, height, rgba };
  } catch {
    return null;
  }
}

const HOST_IMPORTS = new Set([
  // API 1.0
  'osm_log',
  'osm_aboard',
  'osm_viewer',
  'osm_ship_state',
  'osm_systems',
  'osm_stations',
  'osm_contacts',
  'osm_contacts_source',
  'osm_ship_triangles',
  'osm_option',
  'osm_pace',
  'osm_panel_begin',
  'osm_panel_rect',
  'osm_panel_line',
  'osm_panel_shape',
  'osm_panel_text',
  'osm_panel_pixels',
  'osm_panel_end',
  'osm_scene_begin',
  'osm_scene_lines',
  'osm_scene_points',
  'osm_scene_mesh',
  'osm_scene_text',
  'osm_scene_panel',
  'osm_scene_end',
  // API 1.1
  'osm_ship_pace',
  'osm_sound_load',
  'osm_sound_play',
  'osm_sound_stop',
  'osm_sound_set',
  'osm_sound_free',
  'osm_audio_mute_stock_alert',
  'osm_particles_emit',
  'osm_ship_scene_begin',
  'osm_ship_scene_lines',
  'osm_ship_scene_points',
  'osm_ship_scene_mesh',
  'osm_ship_scene_text',
  'osm_ship_scene_end',
  'osm_light_set',
  'osm_light_clear',
  'osm_room_light_scale',
  'osm_parts_tagged',
  'osm_part_hide',
  'osm_part_mesh_of',
  'osm_mesh_create',
  'osm_mesh_free',
  'osm_draw_mesh',
  'osm_pack_list',
  'osm_pack_file',
  'osm_image_decode',
  // API 1.2
  'osm_rooms',
  'osm_repair_needs',
  'osm_shots',
  'osm_weapons',
  'osm_where',
  'osm_map_version',
  'osm_map_stars',
  'osm_map_lanes',
  'osm_map_route',
  'osm_map_here',
  'osm_map_galaxy',
  'osm_files',
  'osm_file_read',
  'osm_music_play',
  'osm_music_stop',
  'osm_panel_view',
  'osm_ship_aboard',
  'osm_sound_playing',
]);

const MOD_EXPORTS = [
  '_initialize',
  'osm_mod_scratch',
  'osm_mod_start',
  'osm_mod_stop',
  'osm_display_open',
  'osm_display_close',
  'osm_display_draw',
  'osm_event',
] as const;

const UTF8_DECODER = new TextDecoder();

/** Why a module can't be started: it imports something else than the API's functions, lacks an export, or is for a newer API. In words for the log; null for one that can. */
export function troubleWith(module: WebAssembly.Module, manifest: ModManifest): string | null {
  const [major, minor] = manifest.api;
  if (major !== API_VERSION[0] || minor > API_VERSION[1]) {
    return `API ${major}.${minor} is not supported (host is ${API_VERSION[0]}.${API_VERSION[1]})`;
  }
  for (const imp of WebAssembly.Module.imports(module)) {
    if (imp.module !== 'osm') return `disallowed import module "${imp.module}" (${imp.name})`;
    if (imp.kind !== 'function') return `disallowed import kind "${imp.kind}" for osm.${imp.name}`;
    if (!HOST_IMPORTS.has(imp.name)) return `unknown import osm.${imp.name}`;
  }
  const exports = new Map(WebAssembly.Module.exports(module).map((e) => [e.name, e.kind]));
  if (exports.get('memory') !== 'memory') return 'missing exported memory';
  for (const name of MOD_EXPORTS) {
    if (exports.get(name) !== 'function') return `missing exported function ${name}`;
  }
  return null;
}

interface ModExports {
  readonly memory: WebAssembly.Memory;
  _initialize(): void;
  osm_mod_scratch(bytes: number): number;
  osm_mod_start(): number;
  osm_mod_stop(): void;
  osm_display_open(display: number, infoPtr: number): void;
  osm_display_close(display: number): void;
  osm_display_draw(display: number, seconds: number): void;
  osm_event(ship: number, eventPtr: number): void;
  osm_ship_draw?(ship: number, seconds: number): void;
}

interface OpenEntry {
  readonly display: ShownDisplay;
  readonly kind: DisplayKind;
  opened: boolean;
  pace: number;
  hasDrawn: boolean;
  lastDrawMs: number;
}

interface PanelBuild {
  readonly id: number;
  readonly ground: number;
  readonly steps: Step[];
}

interface SceneBuild {
  readonly id: number;
  readonly pieces: Piece[];
  points: number;
  indices: number;
  readonly isShip: boolean;
}

interface LoadedSoundMeta {
  readonly packId: string;
  readonly bytes: number;
  readonly channel: ModAudioChannel;
}

interface CreatedMeshMeta {
  readonly packKey: string;
  readonly triangles: number;
  readonly bytes: number;
}

const allFinite = (arr: ArrayLike<number>): boolean => {
  for (let i = 0; i < arr.length; i++) if (!Number.isFinite(arr[i]!)) return false;
  return true;
};

const clampFinite = (v: number, lo: number, hi: number): number => {
  if (!Number.isFinite(v)) return lo;
  return Math.max(lo, Math.min(hi, v));
};

function isSafePackFile(file: string): boolean {
  if (file.length === 0 || file.startsWith('/') || file.startsWith('\\')) return false;
  if (file.includes('\\') || file.includes('\0') || /^[a-zA-Z]:/.test(file)) return false;
  const parts = file.split('/');
  return parts.every((seg) => seg.length > 0 && seg !== '.' && seg !== '..');
}

function putVec3(v: DataView, at: number, room: number, offset: number, vec: Vec3 | undefined): void {
  if (!vec || offset + 12 > room) return;
  v.setFloat32(at + offset, vec[0], true);
  v.setFloat32(at + offset + 4, vec[1], true);
  v.setFloat32(at + offset + 8, vec[2], true);
}

export type ModMusicCmd =
  | { readonly op: 'play'; readonly option: string; readonly name: string; readonly gain: number; readonly fadeS: number; readonly loop: boolean }
  | { readonly op: 'stop'; readonly fadeS: number };

export interface ModShotWithAttacker extends ModShotInput {
  readonly attackerId?: number;
  readonly attackerHiding?: boolean;
}

export interface ModRunnerPreviewData {
  readonly rooms?: readonly ModRoomInput[];
  readonly repairNeeds?: readonly ModNeedInput[];
  readonly shots?: readonly ModShotWithAttacker[];
  readonly weapons?: readonly ModWeaponInput[];
  readonly where?: ModWhereInput;
  readonly mapVersion?: number;
  readonly mapStars?: readonly ModMapStarInput[];
  readonly mapLanes?: readonly ModMapLaneInput[];
  readonly mapRoute?: readonly number[];
  readonly mapHere?: { readonly at: Vec3; readonly selectedStar: number };
  readonly panelViewTargetId?: (displayId: number, px: number) => number;
}

const MAX_FILE_READ_BYTES = 4 * 1024 * 1024;
const OSM_CONTACT_PLANET = 8;
const OSM_CONTACT_STAR = 9;
const SYSTEM_CODE_RE = /(?<![A-Za-z0-9])[A-Z0-9]{1,8}'[A-Z0-9]{1,8}'[A-Z0-9]{1,8}'[a-h](?![A-Za-z0-9])/g;
const SYSTEM_CODE_WHOLE_RE = /^[A-Z0-9]{1,8}'[A-Z0-9]{1,8}'[A-Z0-9]{1,8}'[a-h]$/;
const SYSTEM_COORDS_RE = /\(-?[0-9.]+(e[-+]?[0-9]+)?, -?[0-9.]+(e[-+]?[0-9]+)?, -?[0-9.]+(e[-+]?[0-9]+)?\)/g;
const DEFAULT_STUB_STARS: readonly ModMapStarInput[] = [
  { id: 1, flags: 1 | 8, at: [0, 0, 0], name: 'Sol' },
  { id: 2, flags: 0, at: [12, 8, -3], name: 'SYS-0042' },
];
const DEFAULT_STUB_LANES: readonly ModMapLaneInput[] = [{ from: 1, to: 2, explored: 0 }];

/** Port of hook/src/game/privacy.cpp scrubUnnamedSystem(text). */
export function scrubUnnamedSystem(text: string): string {
  if (text.length === 0) return text;
  if (SYSTEM_CODE_WHOLE_RE.test(text.trim())) return '';
  return text.replace(SYSTEM_CODE_RE, 'UNNAMED').replace(SYSTEM_COORDS_RE, '(-, -, -)');
}

function isUnnamedSystem(star: ModMapStarInput): boolean {
  return (star.flags & 1) === 0 || scrubUnnamedSystem(star.name).trim() === '';
}

function scrubStar(star: ModMapStarInput, hideUnnamed: boolean): ModMapStarInput {
  if (!hideUnnamed) return star;
  const scrubbedName = scrubUnnamedSystem(star.name);
  if ((star.flags & 1) === 0 || scrubbedName.trim() === '') {
    return { id: star.id, flags: star.flags, at: [0, 0, 0], name: '' };
  }
  return scrubbedName === star.name ? star : { ...star, name: scrubbedName };
}

function maskShotAttacker(
  shot: ModShotWithAttacker,
  contacts: readonly { readonly id: number; readonly flags: number }[],
): ModShotInput {
  const mask = (): ModShotInput => ({
    id: shot.id,
    by: shot.by,
    from: [shot.to[0], shot.to[1], shot.to[2]],
    to: shot.to,
    age: shot.age,
  });
  if (shot.attackerHiding === true) return mask();
  // Own ship's fired shots (OSM_SHOT_BAY = 1, OSM_SHOT_TURRET = 2) are always visible.
  if (shot.by === 1 || shot.by === 2) return shot;
  if (shot.by === 0) return mask();
  if (shot.attackerId !== undefined) {
    if (shot.attackerId === 0) return mask();
    const attacker = contacts.find((c) => c.id === shot.attackerId);
    if (!attacker || (attacker.flags & 1) !== 0) return mask();
    return shot;
  }
  // Absent attacker on incoming/other shot: mask origin to equal target.
  return mask();
}

export class ModRunner {
  private readonly exports: ModExports;
  private readonly uses: ReadonlySet<ModUse>;
  private readonly kinds: ReadonlyMap<string, DisplayKind>;
  private readonly assetPacks: ReadonlyMap<string, ModAssetPackData>;
  private readonly ownFiles: Readonly<Record<string, Uint8Array>>;
  private readonly shipHandle = 1;
  private readonly displays = new Map<number, OpenEntry>();
  private readonly loggedOnce = new Set<string>();
  private readonly soundHandles = new Map<number, LoadedSoundMeta>();
  private readonly soundPackBytes = new Map<string, number>();
  private readonly meshHandles = new Map<number, CreatedMeshMeta>();
  private readonly meshPackTris = new Map<string, number>();
  private readonly meshPackBytes = new Map<string, number>();
  private readonly partMeshHandles = new Set<number>();
  private stagedFolders: Readonly<Record<string, StagedFolderData>>;
  private hideUnnamedSystems: boolean;
  private playingVoices = new Set<number>();
  private previewData: ModRunnerPreviewData = {};

  private ship: PreviewModShip | null = null;
  private taggedParts: readonly ModTaggedPartInfo[] = [];
  private hullXyz: Float32Array | null = null;
  private eye: Vec3 | null = null;
  private startMs: number | null = null;
  private inCall = 0;

  private shipPace = PACE;
  private shipHasDrawn = false;
  private lastShipDrawMs = -Infinity;
  private nextSoundHandle = 1;
  private nextVoiceHandle = 1;
  private nextMeshHandle = 1;

  private panel: PanelBuild | null = null;
  private scene: SceneBuild | null = null;
  private outPanels: { id: number; steps: { ground: number; steps: Step[] } }[] = [];
  private outScenes: { id: number; scene: Scene }[] = [];
  private outPaces: { id: number; pace: number }[] = [];
  private outLog: string[] = [];

  private outAudio: ModAudioCmd[] = [];
  private outMusic: ModMusicCmd[] = [];
  private outLights: ModLight[] = [];
  private outClearLights: number[] = [];
  private outRoomLightScales: ModRoomLightScale[] = [];
  private outParticles: ModParticle[] = [];
  private outShipScene: Scene | null | undefined = undefined;
  private outMeshes: ModMeshCmd[] = [];
  private outShipPace: number | undefined = undefined;

  /** Starts the mod: `_initialize`, then osm_mod_start. Throws an Error with the reason when `troubleWith` has one or the mod says it can't run. */
  constructor(
    readonly module: WebAssembly.Module,
    readonly manifest: ModManifest,
    readonly options: Readonly<Record<string, string>> = {},
    assetPacks: readonly ModAssetPackData[] = [],
    ownFiles: Readonly<Record<string, Uint8Array>> = {},
    stagedFolders: Readonly<Record<string, StagedFolderData>> = {},
    hideUnnamedSystems = false,
  ) {
    const trouble = troubleWith(module, manifest);
    if (trouble !== null) throw new Error(trouble);

    this.uses = new Set(manifest.uses);
    this.kinds = new Map(manifest.displays.map((d) => [d.kind, d]));
    this.assetPacks = new Map(assetPacks.map((p) => [p.id, p]));
    this.ownFiles = ownFiles;
    this.stagedFolders = stagedFolders;
    this.hideUnnamedSystems = hideUnnamedSystems;

    const instance = new WebAssembly.Instance(module, { osm: this.imports() });
    this.exports = instance.exports as unknown as ModExports;

    if (this.exports.memory.buffer.byteLength > MOST_MEMORY) {
      throw new Error(`memory ${this.exports.memory.buffer.byteLength} exceeds limit of ${MOST_MEMORY} bytes`);
    }

    this.exports._initialize();
    const ok = this.call(() => this.exports.osm_mod_start());
    if (!ok) throw new Error(`${manifest.id} refused to start`);
  }

  /** Whether the module exports the optional API 1.1 `osm_ship_draw` callback. */
  get hasShipDraw(): boolean {
    return typeof this.exports.osm_ship_draw === 'function';
  }

  /** Updates pre-staged sandboxed folder contents for API 1.2 `osm_files` / `osm_file_read`. */
  setStagedFolders(folders: Readonly<Record<string, StagedFolderData>>): void {
    this.stagedFolders = { ...this.stagedFolders, ...folders };
  }

  /** Updates the API 1.2 privacy toggle for scrubbing unnamed system codes/coords in `osm_map_*`. */
  setHideUnnamedSystems(hide: boolean): void {
    this.hideUnnamedSystems = hide;
  }

  /** Updates the snapshot of actively playing audio voice handles from `ModAudio`. */
  setPlayingVoices(voices: readonly number[]): void {
    this.playingVoices = new Set(voices.map((v) => v >>> 0));
  }

  /** Supplies optional API 1.2 preview data (`rooms`, `repairNeeds`, `shots`, `weapons`, `where`, `map*`, `panelViewTargetId`). */
  setPreviewData(data: ModRunnerPreviewData): void {
    this.previewData = { ...this.previewData, ...data };
  }

  /** Drains queued async music commands emitted by `osm_music_play` / `osm_music_stop`. */
  drainMusic(): ModMusicCmd[] {
    if (this.outMusic.length === 0) return [];
    const out = this.outMusic;
    this.outMusic = [];
    return out;
  }

  /** The mod hears of it with the next draw, once a ship was fed. */
  open(d: ShownDisplay): void {
    const kind = this.kinds.get(d.face.kind) ?? { kind: d.face.kind, hologram: d.hologram };
    this.displays.set(d.id, { display: d, kind, opened: false, pace: PACE, hasDrawn: false, lastDrawMs: -Infinity });
  }

  /** The ship as it is now. Gives the mod the events since the feed before (`events` in its uses). */
  feed(ship: PreviewModShip, taggedParts?: readonly ModTaggedPartInfo[]): void {
    const before = this.ship;
    this.ship = ship;
    if (taggedParts !== undefined) this.taggedParts = taggedParts;
    if (before === null || !this.uses.has('events')) return;
    const allowContacts = this.uses.has('contacts');
    for (const ev of eventsBetween(before, ship)) {
      if (!allowContacts && (ev.kind === 7 || ev.kind === 8)) continue;
      const ptr = this.scratch(LAYOUT.OsmEvent.bytes);
      if (ptr === 0) break;
      putEvent(this.view(), ptr, ev);
      this.call(() => this.exports.osm_event(this.shipHandle, ptr));
    }
  }

  /** The triangles of the ship's hull; until then osm_ship_triangles answers 0. */
  hull(xyz: Float32Array): void {
    this.hullXyz = xyz;
  }

  /**
   * Has each open display draw that is due by its pace, and calls optional `osm_ship_draw` even when zero `#osd1-` displays are open.
   * `now`: the page's clock, in ms; the mod's seconds run from its start. `eye`: the viewer's, in the ship's frame.
   * `shipDraw`: pass `false` to skip `osm_ship_draw` (for example on externally viewed cloaked ships).
   */
  draw(now: number, eye: Vec3 | null, shipDraw = true): ModPictures {
    this.eye = eye;
    if (this.startMs === null) this.startMs = now;
    const seconds = Math.max(0, (now - this.startMs) / 1000);

    if (this.ship !== null) {
      for (const entry of this.displays.values()) {
        if (!entry.opened) this.openNow(entry);
        const intervalMs = 1000 / entry.pace;
        if (entry.hasDrawn && now - entry.lastDrawMs < intervalMs - 1e-3) continue;
        this.panel = null;
        this.scene = null;
        this.call(() => this.exports.osm_display_draw(entry.display.id, seconds));
        this.panel = null;
        this.scene = null;
        entry.hasDrawn = true;
        entry.lastDrawMs = now;
      }

      if (shipDraw && this.hasShipDraw && this.uses.has('effects')) {
        const intervalMs = 1000 / this.shipPace;
        if (!this.shipHasDrawn || now - this.lastShipDrawMs >= intervalMs - 1e-3) {
          this.panel = null;
          this.scene = null;
          this.call(() => this.exports.osm_ship_draw!(this.shipHandle, seconds));
          this.panel = null;
          this.scene = null;
          this.shipHasDrawn = true;
          this.lastShipDrawMs = now;
        }
      }
    }

    const effects = this.collectEffects();
    const pictures: ModPictures = {
      panels: this.outPanels,
      scenes: this.outScenes,
      paces: this.outPaces,
      log: this.outLog,
      ...(effects !== undefined ? { effects } : {}),
    };
    this.resetOutputs();
    return pictures;
  }

  private resetOutputs(): void {
    this.outPanels = [];
    this.outScenes = [];
    this.outPaces = [];
    this.outLog = [];
    this.outAudio = [];
    this.outLights = [];
    this.outClearLights = [];
    this.outRoomLightScales = [];
    this.outParticles = [];
    this.outShipScene = undefined;
    this.outMeshes = [];
    this.outShipPace = undefined;
  }

  close(id: number): void {
    const entry = this.displays.get(id);
    if (!entry) return;
    if (entry.opened) this.call(() => this.exports.osm_display_close(id));
    this.displays.delete(id);
  }

  private collectEffects(): ModEffects | undefined {
    const hasAny =
      this.outAudio.length > 0 ||
      this.outLights.length > 0 ||
      this.outClearLights.length > 0 ||
      this.outRoomLightScales.length > 0 ||
      this.outParticles.length > 0 ||
      this.outShipScene !== undefined ||
      this.outMeshes.length > 0 ||
      this.outShipPace !== undefined;
    if (!hasAny) return undefined;
    return {
      ...(this.outAudio.length > 0 ? { audio: this.outAudio } : {}),
      ...(this.outLights.length > 0 ? { lights: this.outLights } : {}),
      ...(this.outClearLights.length > 0 ? { clearLights: this.outClearLights } : {}),
      ...(this.outRoomLightScales.length > 0 ? { roomLightScales: this.outRoomLightScales } : {}),
      ...(this.outParticles.length > 0 ? { particles: this.outParticles } : {}),
      ...(this.outShipScene !== undefined ? { shipScene: this.outShipScene } : {}),
      ...(this.outMeshes.length > 0 ? { meshes: this.outMeshes } : {}),
      ...(this.outShipPace !== undefined ? { shipPace: this.outShipPace } : {}),
    };
  }

  private openNow(entry: OpenEntry): void {
    const ptr = this.scratch(LAYOUT.OsmDisplayInfo.bytes);
    if (ptr === 0) {
      this.logOnce('scratch', 'osm_mod_scratch refused OsmDisplayInfo');
      return;
    }
    const face = entry.display.face as typeof entry.display.face & {
      readonly raise10?: number;
      readonly holo?: boolean;
      readonly building?: number;
      readonly place?: Vec3;
    };
    const mid: Vec3 = [face.toShip[3]!, face.toShip[7]!, face.toShip[11]!];
    putDisplayInfo(this.view(), ptr, this.shipHandle, entry.display, entry.kind, {
      raise10: face.raise10 ?? 0,
      holo: face.holo ?? false,
      building: face.building ?? 0,
      place: face.place ?? mid,
    });
    this.call(() => this.exports.osm_display_open(entry.display.id, ptr));
    entry.opened = true;
  }

  private call<T>(fn: () => T): T {
    this.inCall++;
    try {
      return fn();
    } finally {
      this.inCall--;
    }
  }

  private scratch(bytes: number): number {
    const ptr = this.exports.osm_mod_scratch(bytes) >>> 0;
    if (ptr === 0 || !this.hasBytes(ptr, bytes)) return 0;
    return ptr;
  }

  private view(): DataView {
    const buf = this.exports.memory.buffer;
    if (buf.byteLength > MOST_MEMORY) {
      throw new Error(`memory ${buf.byteLength} exceeds limit of ${MOST_MEMORY} bytes`);
    }
    return new DataView(buf);
  }

  private hasBytes(ptr: number, bytes: number): boolean {
    const p = ptr >>> 0;
    if (!Number.isFinite(bytes) || bytes < 0) return false;
    return p + bytes <= this.view().byteLength;
  }

  private readCString(ptr: number, most = MOST_TEXT_BYTES): string | null {
    const p = ptr >>> 0;
    const v = this.view();
    if (p >= v.byteLength) return null;
    const limit = Math.min(most, v.byteLength - p);
    let end = 0;
    while (end < limit && v.getUint8(p + end) !== 0) end++;
    if (end === limit && p + end < v.byteLength) {
      while (end > 0 && (v.getUint8(p + end) & 0xc0) === 0x80) end--;
    }
    return UTF8_DECODER.decode(new Uint8Array(v.buffer, v.byteOffset + p, end));
  }

  private readFloats(ptr: number, count: number): Float32Array | null {
    const p = ptr >>> 0;
    const bytes = count * 4;
    if (!this.hasBytes(p, bytes)) return null;
    if (IS_LITTLE_ENDIAN) return new Float32Array(this.exports.memory.buffer.slice(p, p + bytes));
    const v = this.view();
    const out = new Float32Array(count);
    for (let i = 0; i < count; i++) out[i] = v.getFloat32(p + i * 4, true);
    return out;
  }

  private readU32s(ptr: number, count: number): Uint32Array | null {
    const p = ptr >>> 0;
    const bytes = count * 4;
    if (!this.hasBytes(p, bytes)) return null;
    if (IS_LITTLE_ENDIAN) return new Uint32Array(this.exports.memory.buffer.slice(p, p + bytes));
    const v = this.view();
    const out = new Uint32Array(count);
    for (let i = 0; i < count; i++) out[i] = v.getUint32(p + i * 4, true);
    return out;
  }

  private readU8s(ptr: number, count: number): Uint8Array | null {
    const p = ptr >>> 0;
    if (!this.hasBytes(p, count)) return null;
    const buf = this.exports.memory.buffer;
    return new Uint8Array(buf.slice(p, p + count));
  }

  private logLine(line: string): void {
    if (this.outLog.length < MOST_LOG_LINES) this.outLog.push(line);
  }

  private logOnce(key: string, line: string): void {
    if (this.loggedOnce.has(key)) return;
    this.loggedOnce.add(key);
    this.logLine(line);
  }

  private allow(use: ModUse, callName: string): boolean {
    if (this.uses.has(use)) return true;
    this.logOnce(`use:${use}`, `call to ${callName} ignored: "${use}" is not in uses`);
    return false;
  }

  private canStep(b: PanelBuild): boolean {
    if (b.steps.length < MOST_STEPS) return true;
    this.logOnce('steps', `panel exceeds ${MOST_STEPS} steps`);
    return false;
  }

  private sceneLinesInto(xyzPtr: number, points: number, widthPx: number, rgba: number): void {
    const b = this.scene;
    if (!b || !Number.isFinite(widthPx)) return;
    const wanted = Math.floor((points >>> 0) / 2) * 2;
    if (wanted === 0) return;
    const room = Math.floor((MOST_POINTS - b.points) / 2) * 2;
    if (wanted > room) this.logOnce('points', `scene exceeds ${MOST_POINTS} points`);
    const take = Math.min(wanted, room);
    if (take < 2) return;
    const xyz = this.readFloats(xyzPtr, take * 3);
    if (!xyz || !allFinite(xyz)) return;
    b.points += take;
    b.pieces.push({ kind: 'lines', xyz, widthPx, rgba: rgba >>> 0 });
  }

  private scenePointsInto(xyzPtr: number, points: number, sizePx: number, rgba: number): void {
    const b = this.scene;
    if (!b || !Number.isFinite(sizePx)) return;
    const wanted = points >>> 0;
    if (wanted === 0) return;
    const room = MOST_POINTS - b.points;
    if (wanted > room) this.logOnce('points', `scene exceeds ${MOST_POINTS} points`);
    const take = Math.min(wanted, room);
    if (take < 1) return;
    const xyz = this.readFloats(xyzPtr, take * 3);
    if (!xyz || !allFinite(xyz)) return;
    b.points += take;
    b.pieces.push({ kind: 'points', xyz, sizePx, rgba: rgba >>> 0 });
  }

  private sceneMeshInto(xyzPtr: number, points: number, triPtr: number, indices: number, rgba: number): void {
    const b = this.scene;
    if (!b) return;
    const pts = points >>> 0;
    const idx = Math.floor((indices >>> 0) / 3) * 3;
    if (pts === 0 || idx === 0) return;
    if (pts > MOST_POINTS - b.points) {
      this.logOnce('points', `scene exceeds ${MOST_POINTS} points`);
      return;
    }
    if (idx > MOST_INDICES - b.indices) {
      this.logOnce('indices', `scene exceeds ${MOST_INDICES} indices`);
      return;
    }
    const xyz = this.readFloats(xyzPtr, pts * 3);
    if (!xyz || !allFinite(xyz)) return;
    const triangles = this.readU32s(triPtr, idx);
    if (!triangles) return;
    for (let i = 0; i < triangles.length; i++) {
      if (triangles[i]! >= pts) return;
    }
    b.points += pts;
    b.indices += idx;
    b.pieces.push({ kind: 'mesh', xyz, triangles, rgba: rgba >>> 0 });
  }

  private sceneTextInto(x: number, y: number, z: number, sizeFt: number, align: number, rgba: number, textPtr: number): void {
    const b = this.scene;
    if (!b) return;
    if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(z) || !Number.isFinite(sizeFt)) return;
    if (b.points >= MOST_POINTS) {
      this.logOnce('points', `scene exceeds ${MOST_POINTS} points`);
      return;
    }
    const text = this.readCString(textPtr, MOST_TEXT_BYTES);
    if (text === null) return;
    b.points += 1;
    b.pieces.push({ kind: 'text', at: [x, y, z], sizeFt, align: align >>> 0, rgba: rgba >>> 0, text });
  }

  private imports(): Record<string, (...args: number[]) => number | void> {
    return {
      // ---- API 1.0 ----
      osm_log: (textPtr) => {
        const text = this.readCString(textPtr, MOST_TEXT_BYTES);
        if (text !== null) this.logLine(text);
      },
      osm_aboard: (display) => {
        const id = display >>> 0;
        return this.ship !== null && this.ship.aboard && this.displays.has(id) ? 1 : 0;
      },
      osm_viewer: (display, eyePtr) => {
        const id = display >>> 0;
        if (!this.hasBytes(eyePtr, 12)) return 0;
        const v = this.view();
        const p = eyePtr >>> 0;
        const entry = this.displays.get(id);
        if (!entry || this.eye === null) {
          v.setFloat32(p, 0, true);
          v.setFloat32(p + 4, 0, true);
          v.setFloat32(p + 8, 0, true);
          return 0;
        }
        const local = inDisplay(entry.display.face, this.eye);
        v.setFloat32(p, local[0], true);
        v.setFloat32(p + 4, local[1], true);
        v.setFloat32(p + 8, local[2], true);
        return 1;
      },
      osm_ship_state: (ship, outPtr) => {
        if (!this.allow('ship', 'osm_ship_state')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null) return 0;
        if (!this.hasBytes(outPtr, 4)) return 0;
        const p = outPtr >>> 0;
        const v = this.view();
        const size = v.getUint32(p, true);
        if (size < 4 || !this.hasBytes(p, size)) return 0;
        const room = Math.min(size, LAYOUT.OsmShipState.bytes);
        new Uint8Array(v.buffer, v.byteOffset + p, room).fill(0);
        v.setUint32(p, size, true);
        if (this.hideUnnamedSystems) {
          const shipWithPlace = this.ship as PreviewModShip & { readonly place?: string };
          putShipState(v, p, room, {
            ...this.ship,
            ftlDest: scrubUnnamedSystem(this.ship.ftlDest ?? ''),
            ...(shipWithPlace.place !== undefined ? { place: scrubUnnamedSystem(shipWithPlace.place) } : {}),
          });
        } else {
          putShipState(v, p, room, this.ship);
        }
        return 1;
      },
      osm_systems: (ship, outPtr, stride, most) => {
        if (!this.allow('ship', 'osm_systems')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null) return 0;
        const list = this.ship.systems;
        const st = stride >>> 0;
        const m = most >>> 0;
        if (m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          const p = outPtr >>> 0;
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putSystem(v, p + i * st, st, list[i]!);
          }
        }
        return list.length;
      },
      osm_stations: (ship, outPtr, stride, most) => {
        if (!this.allow('ship', 'osm_stations')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null) return 0;
        const list = this.ship.stations;
        const st = stride >>> 0;
        const m = most >>> 0;
        if (m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          const p = outPtr >>> 0;
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putStation(v, p + i * st, st, list[i]!);
          }
        }
        return list.length;
      },
      osm_contacts: (ship, outPtr, stride, most) => {
        if (!this.allow('contacts', 'osm_contacts')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null) return 0;
        const all = this.ship.contacts;
        if (all.length > MOST_CONTACTS) this.logOnce('contacts', `contacts truncated to ${MOST_CONTACTS}`);
        const count = Math.min(all.length, MOST_CONTACTS);
        const st = stride >>> 0;
        const m = most >>> 0;
        if (m > 0 && st > 0 && count > 0) {
          const n = Math.min(count, m);
          const p = outPtr >>> 0;
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) {
              const c = all[i]!;
              const scrubbed =
                this.hideUnnamedSystems && (c.kind === OSM_CONTACT_STAR || c.kind === OSM_CONTACT_PLANET)
                  ? { ...c, name: scrubUnnamedSystem(c.name) }
                  : c;
              putContact(v, p + i * st, st, scrubbed);
            }
          }
        }
        return count;
      },
      osm_contacts_source: (ship) => {
        if (!this.allow('contacts', 'osm_contacts_source')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null) return 0;
        return this.ship.source;
      },
      osm_ship_triangles: (ship, first, xyzPtr, most) => {
        if (!this.allow('shape', 'osm_ship_triangles')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.hullXyz === null || this.hullXyz.length < 9) return 0;
        const total = Math.floor(this.hullXyz.length / 9);
        const f = first >>> 0;
        const m = most >>> 0;
        if (m > 0 && f < total) {
          const n = Math.min(m, total - f);
          const p = xyzPtr >>> 0;
          if (this.hasBytes(p, n * 36)) {
            const src = f * 9;
            if (IS_LITTLE_ENDIAN) {
              if ((p & 3) === 0) {
                new Float32Array(this.exports.memory.buffer, p, n * 9).set(this.hullXyz.subarray(src, src + n * 9));
              } else {
                new Uint8Array(this.exports.memory.buffer, p, n * 36).set(
                  new Uint8Array(this.hullXyz.buffer, this.hullXyz.byteOffset + src * 4, n * 36),
                );
              }
            } else {
              const v = this.view();
              for (let i = 0; i < n * 9; i++) v.setFloat32(p + i * 4, this.hullXyz[src + i]!, true);
            }
          }
        }
        return total;
      },
      osm_option: (idPtr, outPtr, most) => {
        const id = this.readCString(idPtr, 128);
        if (id === null) return 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        const opt = this.manifest.options.find((o) => o.id === id);
        if (!opt) {
          if (m > 0 && this.hasBytes(p, 1)) this.view().setUint8(p, 0);
          return 0;
        }
        const optType = opt.type ?? 'choice';
        if (optType === 'folder') {
          const configured = Object.hasOwn(this.stagedFolders, id) || this.options[id] === '1';
          if (m > 0 && this.hasBytes(p, m)) putText(this.view(), p, m, configured ? '1' : '');
          return configured ? 1 : 0;
        }
        if (optType === 'pack-ref') {
          const packOpt = opt as Extract<ModOption, { type: 'pack-ref' }>;
          const chosen = this.options[id];
          const value = chosen !== undefined && chosen !== '' ? chosen : (packOpt.default ?? '');
          if (m > 0 && this.hasBytes(p, m)) putText(this.view(), p, m, value);
          return value !== '' ? 1 : 0;
        }
        const choiceOpt = opt as Extract<ModOption, { choices: readonly { value: string; name: string }[]; default: string }>;
        const chosen = this.options[id];
        const value = chosen !== undefined && choiceOpt.choices.some((c) => c.value === chosen) ? chosen : choiceOpt.default;
        if (m > 0 && this.hasBytes(p, m)) putText(this.view(), p, m, value);
        return 1;
      },
      osm_pace: (display, times) => {
        const entry = this.displays.get(display >>> 0);
        if (!entry) return;
        const pace = Math.max(1, Math.min(MOST_PACE, Math.round(times >>> 0)));
        if (pace === entry.pace) return;
        entry.pace = pace;
        this.outPaces.push({ id: entry.display.id, pace });
      },
      osm_panel_begin: (display, rgba) => {
        if (this.inCall === 0) return;
        if (!this.allow('panels', 'osm_panel_begin')) return;
        const id = display >>> 0;
        if (!this.displays.has(id)) return;
        this.panel = { id, ground: rgba >>> 0, steps: [] };
      },
      osm_panel_rect: (x, y, w, h, radius, rgba) => {
        const b = this.panel;
        if (!b || !this.canStep(b)) return;
        if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(w) || !Number.isFinite(h) || !Number.isFinite(radius)) return;
        b.steps.push({ kind: 'rect', x, y, w, h, radius, rgba: rgba >>> 0 });
      },
      osm_panel_line: (x1, y1, x2, y2, width, rgba) => {
        const b = this.panel;
        if (!b || !this.canStep(b)) return;
        if (!Number.isFinite(x1) || !Number.isFinite(y1) || !Number.isFinite(x2) || !Number.isFinite(y2) || !Number.isFinite(width)) return;
        b.steps.push({ kind: 'line', x1, y1, x2, y2, width, rgba: rgba >>> 0 });
      },
      osm_panel_shape: (xyPtr, points, rgba) => {
        const b = this.panel;
        if (!b || !this.canStep(b)) return;
        const n = points >>> 0;
        if (n < 3) return;
        if (n > MOST_POINTS) {
          this.logOnce('points', `scene or shape exceeds ${MOST_POINTS} points`);
          return;
        }
        const xy = this.readFloats(xyPtr, n * 2);
        if (!xy || !allFinite(xy)) return;
        b.steps.push({ kind: 'shape', xy, rgba: rgba >>> 0 });
      },
      osm_panel_text: (x, y, size, align, rgba, textPtr) => {
        const b = this.panel;
        if (!b || !this.canStep(b)) return;
        if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(size)) return;
        const text = this.readCString(textPtr, MOST_TEXT_BYTES);
        if (text === null) return;
        b.steps.push({ kind: 'text', x, y, size, align: align >>> 0, rgba: rgba >>> 0, text });
      },
      osm_panel_pixels: (w, h, rgbaPtr) => {
        const b = this.panel;
        if (!b || !this.canStep(b)) return;
        const width = w >>> 0;
        const height = h >>> 0;
        if (width === 0 || height === 0) return;
        if (width > MOST_PIXELS || height > MOST_PIXELS) {
          this.logOnce('pixels', `panel pixels exceed ${MOST_PIXELS} a side`);
          return;
        }
        const px = this.readU8s(rgbaPtr, width * height * 4);
        if (!px) return;
        b.steps.push({ kind: 'pixels', w: width, h: height, px });
      },
      osm_panel_end: () => {
        const b = this.panel;
        if (!b) return;
        this.panel = null;
        const idx = this.outPanels.findIndex((p) => p.id === b.id);
        const item = { id: b.id, steps: { ground: b.ground, steps: b.steps } };
        if (idx >= 0) this.outPanels[idx] = item;
        else this.outPanels.push(item);
      },
      osm_scene_begin: (display) => {
        if (this.inCall === 0) return;
        if (!this.allow('holograms', 'osm_scene_begin')) return;
        const id = display >>> 0;
        if (!this.displays.has(id)) return;
        this.scene = { id, pieces: [], points: 0, indices: 0, isShip: false };
      },
      osm_scene_lines: (xyzPtr, points, widthPx, rgba) => {
        if (this.scene && !this.scene.isShip) this.sceneLinesInto(xyzPtr, points, widthPx, rgba);
      },
      osm_scene_points: (xyzPtr, points, sizePx, rgba) => {
        if (this.scene && !this.scene.isShip) this.scenePointsInto(xyzPtr, points, sizePx, rgba);
      },
      osm_scene_mesh: (xyzPtr, points, triPtr, indices, rgba) => {
        if (this.scene && !this.scene.isShip) this.sceneMeshInto(xyzPtr, points, triPtr, indices, rgba);
      },
      osm_scene_text: (x, y, z, sizeFt, align, rgba, textPtr) => {
        if (this.scene && !this.scene.isShip) this.sceneTextInto(x, y, z, sizeFt, align, rgba, textPtr);
      },
      osm_scene_panel: (cornerPtr, rightPtr, upPtr) => {
        if (!this.allow('panels', 'osm_scene_panel')) return;
        const b = this.scene;
        if (!b || b.isShip) return;
        if (b.points >= MOST_POINTS) {
          this.logOnce('points', `scene exceeds ${MOST_POINTS} points`);
          return;
        }
        const corner = this.readFloats(cornerPtr, 3);
        const right = this.readFloats(rightPtr, 3);
        const up = this.readFloats(upPtr, 3);
        if (!corner || !right || !up || !allFinite(corner) || !allFinite(right) || !allFinite(up)) return;
        b.points += 1;
        b.pieces.push({
          kind: 'panel',
          corner: [corner[0]!, corner[1]!, corner[2]!],
          right: [right[0]!, right[1]!, right[2]!],
          up: [up[0]!, up[1]!, up[2]!],
        });
      },
      osm_scene_end: () => {
        const b = this.scene;
        if (!b || b.isShip) return;
        this.scene = null;
        const idx = this.outScenes.findIndex((s) => s.id === b.id);
        const item = { id: b.id, scene: { pieces: coalesceScenePieces(b.pieces) } };
        if (idx >= 0) this.outScenes[idx] = item;
        else this.outScenes.push(item);
      },

      // ---- API 1.1: Ship pace & effects ----
      osm_ship_pace: (ship, times) => {
        if (!this.allow('effects', 'osm_ship_pace')) return;
        if ((ship >>> 0) !== this.shipHandle) return;
        const pace = Math.max(1, Math.min(MOST_PACE, Math.round(times >>> 0)));
        if (pace === this.shipPace) return;
        this.shipPace = pace;
        this.outShipPace = pace;
      },
      osm_particles_emit: (ship, listPtr, count) => {
        if (!this.allow('effects', 'osm_particles_emit')) return;
        if ((ship >>> 0) !== this.shipHandle) return;
        const wanted = count >>> 0;
        const room = MAX_PARTICLES - this.outParticles.length;
        if (wanted === 0 || room <= 0) return;
        const take = Math.min(wanted, room);
        if (wanted > room) this.logOnce('particles', `particles capped at ${MAX_PARTICLES}`);
        const stride = LAYOUT.OsmParticle.bytes;
        const p = listPtr >>> 0;
        if (!this.hasBytes(p, take * stride)) return;
        const v = this.view();
        for (let i = 0; i < take; i++) {
          const base = p + i * stride;
          const ax = v.getFloat32(base, true);
          const ay = v.getFloat32(base + 4, true);
          const az = v.getFloat32(base + 8, true);
          const vx = v.getFloat32(base + 12, true);
          const vy = v.getFloat32(base + 16, true);
          const vz = v.getFloat32(base + 20, true);
          const sizeStart = v.getFloat32(base + 24, true);
          const sizeEnd = v.getFloat32(base + 28, true);
          const rgbaStart = v.getUint32(base + 32, true);
          const rgbaEnd = v.getUint32(base + 36, true);
          const lifetime = v.getFloat32(base + 40, true);
          const drag = v.getFloat32(base + 44, true);
          const gravity = v.getFloat32(base + 48, true);
          const styleRaw = v.getUint32(base + 52, true);
          if (!allFinite([ax, ay, az, vx, vy, vz, sizeStart, sizeEnd, lifetime, drag, gravity])) continue;
          if (lifetime <= 0) continue;
          const style = (styleRaw <= 3 ? styleRaw : 0) as 0 | 1 | 2 | 3;
          this.outParticles.push({
            at: [ax, ay, az],
            vel: [vx, vy, vz],
            sizeStart: Math.max(0, sizeStart),
            sizeEnd: Math.max(0, sizeEnd),
            rgbaStart,
            rgbaEnd,
            lifetime,
            drag: Math.max(0, drag),
            gravity,
            style,
          });
        }
      },
      osm_ship_scene_begin: (ship) => {
        if (this.inCall === 0) return;
        if (!this.allow('effects', 'osm_ship_scene_begin')) return;
        if ((ship >>> 0) !== this.shipHandle) return;
        this.scene = { id: this.shipHandle, pieces: [], points: 0, indices: 0, isShip: true };
      },
      osm_ship_scene_lines: (xyzPtr, points, widthPx, rgba) => {
        if (this.scene && this.scene.isShip) this.sceneLinesInto(xyzPtr, points, widthPx, rgba);
      },
      osm_ship_scene_points: (xyzPtr, points, sizePx, rgba) => {
        if (this.scene && this.scene.isShip) this.scenePointsInto(xyzPtr, points, sizePx, rgba);
      },
      osm_ship_scene_mesh: (xyzPtr, points, triPtr, indices, rgba) => {
        if (this.scene && this.scene.isShip) this.sceneMeshInto(xyzPtr, points, triPtr, indices, rgba);
      },
      osm_ship_scene_text: (x, y, z, sizeFt, align, rgba, textPtr) => {
        if (this.scene && this.scene.isShip) this.sceneTextInto(x, y, z, sizeFt, align, rgba, textPtr);
      },
      osm_ship_scene_end: () => {
        const b = this.scene;
        if (!b || !b.isShip) return;
        this.scene = null;
        this.outShipScene = b.pieces.length > 0 ? { pieces: coalesceScenePieces(b.pieces) } : null;
      },

      // ---- API 1.1: Audio ----
      osm_sound_load: (packIdPtr, filePtr, channelRaw) => {
        if (!this.allow('audio', 'osm_sound_load')) return 0;
        const rawPackId = (packIdPtr >>> 0) === 0 ? '' : (this.readCString(packIdPtr, 64) ?? '');
        const file = this.readCString(filePtr, 256);
        const channel = channelRaw >>> 0;
        if (!file || !isSafePackFile(file) || channel > 2) return 0;
        const isOwn = rawPackId === '' || rawPackId === this.manifest.id;
        const bytes =
          isOwn && Object.hasOwn(this.ownFiles, file)
            ? this.ownFiles[file]
            : rawPackId !== ''
              ? this.assetPacks.get(rawPackId)?.files[file]
              : undefined;
        if (!bytes || bytes.byteLength === 0 || bytes.byteLength > MAX_CLIP_BYTES) return 0;
        const packId = rawPackId || this.manifest.id;
        const used = this.soundPackBytes.get(packId) ?? 0;
        if (used + bytes.byteLength > MAX_PACK_BYTES) return 0;
        const handle = this.nextSoundHandle++;
        this.soundHandles.set(handle, { packId, bytes: bytes.byteLength, channel: channel as ModAudioChannel });
        this.soundPackBytes.set(packId, used + bytes.byteLength);
        this.outAudio.push({ op: 'load', handle, packId, file, channel: channel as ModAudioChannel, bytes: bytes.slice() });
        return handle;
      },
      osm_sound_play: (sound, ship, atPtr, gain, pitch, loop) => {
        if (!this.allow('audio', 'osm_sound_play')) return 0;
        if ((ship >>> 0) !== this.shipHandle) return 0;
        const handle = sound >>> 0;
        if (!this.soundHandles.has(handle)) return 0;
        let at: Vec3 | null = null;
        if ((atPtr >>> 0) !== 0) {
          const xyz = this.readFloats(atPtr, 3);
          if (!xyz || !allFinite(xyz)) return 0;
          at = [xyz[0]!, xyz[1]!, xyz[2]!];
        }
        const voice = this.nextVoiceHandle++;
        this.outAudio.push({
          op: 'play',
          voice,
          handle,
          ship: this.shipHandle,
          at,
          gain: clampFinite(gain, 0, 4),
          pitch: clampFinite(pitch, 0.1, 4),
          loop: (loop >>> 0) !== 0,
        });
        return voice;
      },
      osm_sound_stop: (voice) => {
        if (!this.allow('audio', 'osm_sound_stop')) return;
        const id = voice >>> 0;
        if (id === 0) return;
        this.playingVoices.delete(id);
        this.outAudio.push({ op: 'stop', voice: id });
      },
      osm_sound_set: (voice, gain, pitch) => {
        if (!this.allow('audio', 'osm_sound_set')) return;
        const id = voice >>> 0;
        if (id === 0) return;
        this.outAudio.push({ op: 'set', voice: id, gain: clampFinite(gain, 0, 4), pitch: clampFinite(pitch, 0.1, 4) });
      },
      osm_sound_free: (sound) => {
        if (!this.allow('audio', 'osm_sound_free')) return;
        const handle = sound >>> 0;
        const meta = this.soundHandles.get(handle);
        if (!meta) return;
        this.soundHandles.delete(handle);
        const left = (this.soundPackBytes.get(meta.packId) ?? 0) - meta.bytes;
        if (left > 0) this.soundPackBytes.set(meta.packId, left);
        else this.soundPackBytes.delete(meta.packId);
        this.outAudio.push({ op: 'free', handle });
      },
      osm_audio_mute_stock_alert: (ship, mask) => {
        if (!this.allow('audio', 'osm_audio_mute_stock_alert')) return;
        if ((ship >>> 0) !== this.shipHandle) return;
        this.outAudio.push({ op: 'muteAlert', ship: this.shipHandle, mask: (mask >>> 0) & 0x7 });
      },

      // ---- API 1.1: Lights ----
      osm_light_set: (ship, slot, lightPtr) => {
        if (!this.allow('lights', 'osm_light_set')) return;
        if ((ship >>> 0) !== this.shipHandle) return;
        const s = slot >>> 0;
        if (s >= MAX_MOD_LIGHTS) {
          this.logOnce('lights', `light slot ${s} exceeds limit ${MAX_MOD_LIGHTS}`);
          return;
        }
        const p = lightPtr >>> 0;
        if (!this.hasBytes(p, LAYOUT.OsmLight.bytes)) return;
        const v = this.view();
        const at: Vec3 = [v.getFloat32(p, true), v.getFloat32(p + 4, true), v.getFloat32(p + 8, true)];
        const dir: Vec3 = [v.getFloat32(p + 12, true), v.getFloat32(p + 16, true), v.getFloat32(p + 20, true)];
        const r = clampFinite(v.getFloat32(p + 24, true), 0, 4);
        const g = clampFinite(v.getFloat32(p + 28, true), 0, 4);
        const b = clampFinite(v.getFloat32(p + 32, true), 0, 4);
        const rangeFt = v.getFloat32(p + 36, true);
        const cosInner = v.getFloat32(p + 40, true);
        const cosOuter = v.getFloat32(p + 44, true);
        const aboardOnly = v.getUint32(p + 48, true) !== 0;
        if (!allFinite([...at, ...dir, rangeFt, cosInner, cosOuter])) return;
        this.outLights.push({ slot: s, at, dir, rgb: [r, g, b], rangeFt: Math.max(rangeFt, 1), cosInner, cosOuter, aboardOnly });
      },
      osm_light_clear: (ship, slot) => {
        if (!this.allow('lights', 'osm_light_clear')) return;
        if ((ship >>> 0) !== this.shipHandle) return;
        const s = slot >>> 0;
        if (s >= MAX_MOD_LIGHTS) return;
        this.outClearLights.push(s);
      },
      osm_room_light_scale: (ship, roomNamePtr, r, g, b) => {
        if (!this.allow('lights', 'osm_room_light_scale')) return;
        if ((ship >>> 0) !== this.shipHandle) return;
        const roomName = (roomNamePtr >>> 0) === 0 ? '' : (this.readCString(roomNamePtr, 128) ?? '');
        this.outRoomLightScales.push({
          roomName,
          rgb: [clampFinite(r, 0, 2), clampFinite(g, 0, 2), clampFinite(b, 0, 2)],
        });
      },

      // ---- API 1.1: Animated & custom 3D parts ----
      osm_parts_tagged: (ship, prefixPtr, outPtr, stride, most) => {
        if (!this.allow('parts', 'osm_parts_tagged')) return 0;
        if ((ship >>> 0) !== this.shipHandle) return 0;
        const prefix = (prefixPtr >>> 0) === 0 ? '' : (this.readCString(prefixPtr, 128) ?? '');
        const matching = prefix.length === 0 ? this.taggedParts : this.taggedParts.filter((tp) => tp.group.includes(prefix));
        const st = stride >>> 0;
        const m = most >>> 0;
        if (m > 0 && st > 0 && matching.length > 0) {
          const n = Math.min(matching.length, m);
          const p = outPtr >>> 0;
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            const layout = LAYOUT.OsmTaggedPart;
            for (let i = 0; i < n; i++) {
              const tp = matching[i]!;
              const base = p + i * st;
              if (layout.part[0] + 4 <= st) v.setUint32(base + layout.part[0], tp.part >>> 0, true);
              if (layout.part_type[0] + 4 <= st) v.setUint32(base + layout.part_type[0], tp.partType >>> 0, true);
              if (layout.is_room[0] + 4 <= st) v.setUint32(base + layout.is_room[0], tp.isRoom ? 1 : 0, true);
              putVec3(v, base, st, layout.min[0], tp.min);
              putVec3(v, base, st, layout.max[0], tp.max);
              const groupRoom = st > layout.group[0] ? Math.min(layout.group[2], st - layout.group[0]) : 0;
              if (groupRoom > 0) putText(v, base + layout.group[0], groupRoom, tp.group);
            }
          }
        }
        return matching.length;
      },
      osm_part_hide: (ship, partId, hidden) => {
        if (!this.allow('parts', 'osm_part_hide')) return;
        if ((ship >>> 0) !== this.shipHandle) return;
        this.outMeshes.push({ op: 'hide', partId: partId & 0xffff, hidden: (hidden >>> 0) !== 0 });
      },
      osm_part_mesh_of: (ship, partId) => {
        if (!this.allow('parts', 'osm_part_mesh_of')) return 0;
        if ((ship >>> 0) !== this.shipHandle) return 0;
        const pid = partId & 0xffff;
        const handle = (PART_MESH_HANDLE_BASE | pid) >>> 0;
        this.partMeshHandles.add(handle);
        return handle;
      },
      osm_mesh_create: (descPtr) => {
        if (!this.allow('parts', 'osm_mesh_create')) return 0;
        const p = descPtr >>> 0;
        if (!this.hasBytes(p, OSM_MESH_DESC_BYTES)) return 0;
        const v = this.view();
        const posPtr = v.getUint32(p, true);
        const normPtr = v.getUint32(p + 4, true);
        const uvPtr = v.getUint32(p + 8, true);
        const vertexCount = v.getUint32(p + 12, true);
        const idxPtr = v.getUint32(p + 16, true);
        const indexCount = v.getUint32(p + 20, true);
        const texPtr = v.getUint32(p + 24, true);
        const texW = v.getUint32(p + 28, true);
        const texH = v.getUint32(p + 32, true);
        const emissive = clampFinite(v.getFloat32(p + 36, true), 0, 4);
        const doubleSided = v.getUint32(p + 40, true) !== 0;
        const packIdPtr = v.getUint32(p + 44, true);
        const packKey = packIdPtr !== 0 ? (this.readCString(packIdPtr, 64) ?? '') : '';

        if (vertexCount === 0 || indexCount < 3 || indexCount % 3 !== 0) return 0;
        const tris = indexCount / 3;
        const usedTris = this.meshPackTris.get(packKey) ?? 0;
        if (usedTris + tris > MAX_MESH_TRIANGLES) {
          this.logOnce('meshTris', `mesh pack exceeds ${MAX_MESH_TRIANGLES} triangles`);
          return 0;
        }
        const texBytes = texPtr !== 0 && texW > 0 && texH > 0 ? texW * texH * 4 : 0;
        if (texW > MOST_PIXELS || texH > MOST_PIXELS) return 0;
        const totalBytes = vertexCount * 12 + (normPtr !== 0 ? vertexCount * 12 : 0) + (uvPtr !== 0 ? vertexCount * 8 : 0) + indexCount * 4 + texBytes;
        const usedBytes = this.meshPackBytes.get(packKey) ?? 0;
        if (usedBytes + totalBytes > MAX_PACK_BYTES) return 0;

        const positions = this.readFloats(posPtr, vertexCount * 3);
        const indices = this.readU32s(idxPtr, indexCount);
        if (!positions || !indices || !allFinite(positions)) return 0;
        for (let i = 0; i < indices.length; i++) if (indices[i]! >= vertexCount) return 0;
        const normals = normPtr !== 0 ? this.readFloats(normPtr, vertexCount * 3) : null;
        if (normPtr !== 0 && (!normals || !allFinite(normals))) return 0;
        const uvs = uvPtr !== 0 ? this.readFloats(uvPtr, vertexCount * 2) : null;
        if (uvPtr !== 0 && (!uvs || !allFinite(uvs))) return 0;
        const textureRgba = texBytes > 0 ? this.readU8s(texPtr, texBytes) : null;
        if (texBytes > 0 && !textureRgba) return 0;

        const mesh = this.nextMeshHandle++;
        this.meshHandles.set(mesh, { packKey, triangles: tris, bytes: totalBytes });
        this.meshPackTris.set(packKey, usedTris + tris);
        this.meshPackBytes.set(packKey, usedBytes + totalBytes);
        this.outMeshes.push({
          op: 'create',
          mesh,
          positions,
          normals,
          uvs,
          indices,
          textureRgba,
          textureW: texBytes > 0 ? texW : 0,
          textureH: texBytes > 0 ? texH : 0,
          emissive,
          doubleSided,
        });
        return mesh;
      },
      osm_mesh_free: (mesh) => {
        if (!this.allow('parts', 'osm_mesh_free')) return;
        const id = mesh >>> 0;
        const meta = this.meshHandles.get(id);
        if (!meta) return;
        this.meshHandles.delete(id);
        const trisLeft = (this.meshPackTris.get(meta.packKey) ?? 0) - meta.triangles;
        const bytesLeft = (this.meshPackBytes.get(meta.packKey) ?? 0) - meta.bytes;
        if (trisLeft > 0) this.meshPackTris.set(meta.packKey, trisLeft);
        else this.meshPackTris.delete(meta.packKey);
        if (bytesLeft > 0) this.meshPackBytes.set(meta.packKey, bytesLeft);
        else this.meshPackBytes.delete(meta.packKey);
        this.outMeshes.push({ op: 'free', mesh: id });
      },
      osm_draw_mesh: (ship, mesh, mat4Ptr, tintRgba, emissive) => {
        if (!this.allow('parts', 'osm_draw_mesh')) return;
        if ((ship >>> 0) !== this.shipHandle) return;
        const id = mesh >>> 0;
        if (!this.meshHandles.has(id) && !this.partMeshHandles.has(id)) return;
        const mat4 = this.readFloats(mat4Ptr, 16);
        if (!mat4 || !allFinite(mat4)) return;
        this.outMeshes.push({ op: 'draw', mesh: id, mat4, tintRgba: tintRgba >>> 0, emissive: clampFinite(emissive, 0, 4) });
      },

      // ---- API 1.1: Read-only asset packs ----
      osm_pack_list: (packTypePtr, outPtr, stride, most) => {
        if (!this.allow('packs', 'osm_pack_list')) return 0;
        const wantedType = (packTypePtr >>> 0) === 0 ? '' : (this.readCString(packTypePtr, 32) ?? '');
        const matching: string[] = [];
        for (const pack of this.assetPacks.values()) {
          if (wantedType.length === 0 || pack.packType === wantedType) matching.push(pack.id);
        }
        matching.sort();
        const st = stride >>> 0;
        const m = most >>> 0;
        if (m > 0 && st > 0 && matching.length > 0) {
          const n = Math.min(matching.length, m);
          const p = outPtr >>> 0;
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putText(v, p + i * st, st, matching[i]!);
          }
        }
        return matching.length;
      },
      osm_pack_file: (packIdPtr, filePtr, outPtr, most) => {
        if (!this.allow('packs', 'osm_pack_file')) return 0;
        const rawPackId = (packIdPtr >>> 0) === 0 ? '' : (this.readCString(packIdPtr, 64) ?? '');
        const file = this.readCString(filePtr, 256);
        if (!file || !isSafePackFile(file)) return 0;
        const isOwn = rawPackId === '' || rawPackId === this.manifest.id;
        const bytes =
          isOwn && Object.hasOwn(this.ownFiles, file)
            ? this.ownFiles[file]
            : rawPackId !== ''
              ? this.assetPacks.get(rawPackId)?.files[file]
              : undefined;
        if (!bytes) return 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (m > 0 && p !== 0) {
          const n = Math.min(bytes.byteLength, m);
          if (this.hasBytes(p, n)) {
            const dst = new Uint8Array(this.exports.memory.buffer, p, n);
            dst.set(bytes.subarray(0, n));
          }
        }
        return bytes.byteLength;
      },

      // ---- API 1.1: Safe PNG decode (available to every mod; hard cap 1024x1024 / 4 MB RGBA) ----
      osm_image_decode: (dataPtr, len, outWPtr, outHPtr, outRgbaPtr, maxBytes) => {
        const dp = dataPtr >>> 0;
        const dataLen = len >>> 0;
        const wp = outWPtr >>> 0;
        const hp = outHPtr >>> 0;
        const rp = outRgbaPtr >>> 0;
        const maxOut = maxBytes >>> 0;
        if (dp === 0 || dataLen === 0 || !this.hasBytes(dp, dataLen)) return 0;
        if (wp !== 0 && !this.hasBytes(wp, 4)) return 0;
        if (hp !== 0 && !this.hasBytes(hp, 4)) return 0;
        const src = new Uint8Array(this.exports.memory.buffer, dp, dataLen);
        const decoded = decodePngToRgba(src, rp === 0);
        if (!decoded) return 0;
        const needBytes = decoded.width * decoded.height * 4;
        if (needBytes > MAX_IMAGE_RGBA_BYTES) return 0;
        if (rp !== 0) {
          if (needBytes > maxOut || !this.hasBytes(rp, needBytes)) return 0;
          new Uint8Array(this.exports.memory.buffer, rp, needBytes).set(decoded.rgba);
        }
        const v = this.view();
        if (wp !== 0) v.setUint32(wp, decoded.width, true);
        if (hp !== 0) v.setUint32(hp, decoded.height, true);
        return 1;
      },

      // ---- API 1.2 ----
      osm_rooms: (ship, outPtr, stride, most) => {
        if (!this.allow('ship', 'osm_rooms')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null || !this.ship.aboard) return 0;
        const shipRooms = (this.ship as { rooms?: readonly ModRoomInput[] }).rooms;
        const list = shipRooms ?? this.previewData.rooms ?? [];
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putRoom(v, p + i * st, st, list[i]!);
          }
        }
        return list.length;
      },
      osm_repair_needs: (ship, outPtr, stride, most) => {
        if (!this.allow('ship', 'osm_repair_needs')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null || !this.ship.aboard) return 0;
        const shipNeeds = (this.ship as { repairNeeds?: readonly ModNeedInput[] }).repairNeeds;
        const list = shipNeeds ?? this.previewData.repairNeeds ?? [];
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putNeed(v, p + i * st, st, list[i]!);
          }
        }
        return list.length;
      },
      osm_shots: (ship, outPtr, stride, most) => {
        if (!this.allow('combat', 'osm_shots')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null || !this.ship.aboard) return 0;
        const shipShots = (this.ship as { shots?: readonly ModShotWithAttacker[] }).shots;
        const list = shipShots ?? this.previewData.shots ?? [];
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) {
              putShot(v, p + i * st, st, maskShotAttacker(list[i]!, this.ship.contacts));
            }
          }
        }
        return list.length;
      },
      osm_weapons: (ship, outPtr, stride, most) => {
        if (!this.allow('combat', 'osm_weapons')) return 0;
        if ((ship >>> 0) !== this.shipHandle || this.ship === null) return 0;
        // Aboard + seated gated (OSM_THIS_PLAYER = 3).
        if (!this.ship.aboard || !this.ship.stations.some((st) => st.who === 3)) return 0;
        const shipWeapons = (this.ship as { weapons?: readonly ModWeaponInput[] }).weapons;
        const list = shipWeapons ?? this.previewData.weapons ?? [];
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putWeapon(v, p + i * st, st, list[i]!);
          }
        }
        return list.length;
      },
      osm_where: (outPtr) => {
        if (!this.hasBytes(outPtr, 4)) return 0;
        const p = outPtr >>> 0;
        const v = this.view();
        const size = v.getUint32(p, true);
        if (size < 4 || !this.hasBytes(p, size)) return 0;
        const where: ModWhereInput | undefined =
          this.previewData.where ??
          (this.ship !== null
            ? {
                at: 1, // OSM_AT_SPACE
                aboard: this.ship.aboard ? this.shipHandle : 0,
                breathable: this.ship.aboard ? 1 : 0,
                night: 0,
              }
            : undefined);
        if (!where) return 0;
        const room = Math.min(size, LAYOUT.OsmWhere.bytes);
        new Uint8Array(v.buffer, v.byteOffset + p, room).fill(0);
        putWhere(v, p, room, where);
        v.setUint32(p, size, true);
        return 1;
      },
      osm_map_version: () => {
        if (!this.allow('starmap', 'osm_map_version')) return 0;
        return (this.previewData.mapVersion ?? 1) >>> 0;
      },
      osm_map_stars: (outPtr, stride, most) => {
        if (!this.allow('starmap', 'osm_map_stars')) return 0;
        const list = this.previewData.mapStars ?? DEFAULT_STUB_STARS;
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putMapStar(v, p + i * st, st, scrubStar(list[i]!, this.hideUnnamedSystems));
          }
        }
        return list.length;
      },
      osm_map_lanes: (outPtr, stride, most) => {
        if (!this.allow('starmap', 'osm_map_lanes')) return 0;
        const list = this.previewData.mapLanes ?? (this.previewData.mapStars !== undefined ? [] : DEFAULT_STUB_LANES);
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putMapLane(v, p + i * st, st, list[i]!);
          }
        }
        return list.length;
      },
      osm_map_route: (ship, starIdsPtr, most) => {
        if (!this.allow('starmap', 'osm_map_route')) return 0;
        if ((ship >>> 0) !== this.shipHandle) return 0;
        const list = this.previewData.mapRoute ?? [];
        const m = most >>> 0;
        const p = starIdsPtr >>> 0;
        if (p !== 0 && m > 0 && list.length > 0) {
          const n = Math.min(list.length, m);
          if (this.hasBytes(p, n * 4)) {
            const v = this.view();
            for (let i = 0; i < n; i++) v.setUint32(p + i * 4, list[i]! >>> 0, true);
          }
        }
        return list.length;
      },
      osm_map_here: (ship, atPtr, selectedStarPtr) => {
        if (!this.allow('starmap', 'osm_map_here')) return 0;
        if ((ship >>> 0) !== this.shipHandle) return 0;
        if (this.ship === null && this.previewData.mapHere === undefined) return 0;
        const here = this.previewData.mapHere ?? { at: [0, 0, 0] as Vec3, selectedStar: 0 };
        let at: Vec3 = here.at;
        if (this.hideUnnamedSystems && here.selectedStar !== 0) {
          const stars = this.previewData.mapStars ?? DEFAULT_STUB_STARS;
          const star = stars.find((s) => s.id === here.selectedStar);
          if (star && isUnnamedSystem(star)) at = [0, 0, 0];
        }
        const ap = atPtr >>> 0;
        const sp = selectedStarPtr >>> 0;
        if (ap !== 0 && !this.hasBytes(ap, 12)) return 0;
        if (sp !== 0 && !this.hasBytes(sp, 4)) return 0;
        const v = this.view();
        if (ap !== 0) {
          v.setFloat32(ap, at[0], true);
          v.setFloat32(ap + 4, at[1], true);
          v.setFloat32(ap + 8, at[2], true);
        }
        if (sp !== 0) v.setUint32(sp, here.selectedStar >>> 0, true);
        return 1;
      },
      osm_map_galaxy: (wPtr, hPtr, radiusPtr, corePtr, rgbaPtr, maxBytes) => {
        if (!this.allow('starmap', 'osm_map_galaxy')) return 0;
        const wp = wPtr >>> 0;
        const hp = hPtr >>> 0;
        const rp = radiusPtr >>> 0;
        const cp = corePtr >>> 0;
        const bp = rgbaPtr >>> 0;
        if (wp !== 0 && !this.hasBytes(wp, 4)) return 0;
        if (hp !== 0 && !this.hasBytes(hp, 4)) return 0;
        if (rp !== 0 && !this.hasBytes(rp, 4)) return 0;
        if (cp !== 0 && !this.hasBytes(cp, 4)) return 0;
        const w = 1;
        const h = 1;
        if (bp !== 0) {
          if ((maxBytes >>> 0) < 4 || !this.hasBytes(bp, 4)) return 0;
          const dst = new Uint8Array(this.exports.memory.buffer, bp, 4);
          dst[0] = 0;
          dst[1] = 0;
          dst[2] = 0;
          dst[3] = 255;
        }
        const v = this.view();
        if (wp !== 0) v.setUint32(wp, w, true);
        if (hp !== 0) v.setUint32(hp, h, true);
        if (rp !== 0) v.setFloat32(rp, 50_000, true);
        if (cp !== 0) v.setFloat32(cp, 10_000, true);
        return 1;
      },
      osm_files: (optionPtr, namesPtr, stride, most) => {
        if (!this.allow('files', 'osm_files')) return 0;
        const optionId = this.readCString(optionPtr, 128);
        if (!optionId) return 0;
        const opt = this.manifest.options.find((o) => o.id === optionId);
        if (!opt || opt.type !== 'folder') return 0;
        if (!Object.hasOwn(this.stagedFolders, optionId)) return 0;
        const staged = this.stagedFolders[optionId]!;
        const safeNames = staged.names.filter((n) => isSafePackFile(n));
        const st = stride >>> 0;
        const m = most >>> 0;
        const p = namesPtr >>> 0;
        if (p !== 0 && m > 0 && st > 0 && safeNames.length > 0) {
          const n = Math.min(safeNames.length, m);
          if (this.hasBytes(p, n * st)) {
            const v = this.view();
            for (let i = 0; i < n; i++) putText(v, p + i * st, st, safeNames[i]!);
          }
        }
        return safeNames.length;
      },
      osm_file_read: (optionPtr, namePtr, offset, outPtr, most) => {
        if (!this.allow('files', 'osm_file_read')) return 0;
        const optionId = this.readCString(optionPtr, 128);
        const name = this.readCString(namePtr, 512);
        if (!optionId || !name || !isSafePackFile(name)) return 0;
        const opt = this.manifest.options.find((o) => o.id === optionId);
        if (!opt || opt.type !== 'folder') return 0;
        if (!Object.hasOwn(this.stagedFolders, optionId)) return 0;
        const staged = this.stagedFolders[optionId]!;
        if (!Object.hasOwn(staged.files, name)) return 0;
        const bytes = staged.files[name]!;
        const off = offset >>> 0;
        if (off >= bytes.byteLength) return 0;
        const available = bytes.byteLength - off;
        const m = most >>> 0;
        const p = outPtr >>> 0;
        if (p === 0 || m === 0) return available;
        const n = Math.min(available, m, MAX_FILE_READ_BYTES);
        if (!this.hasBytes(p, n)) return 0;
        new Uint8Array(this.exports.memory.buffer, p, n).set(bytes.subarray(off, off + n));
        return n;
      },
      osm_music_play: (optionPtr, namePtr, gain, fadeS, loop) => {
        if (!this.allow('music', 'osm_music_play')) return 0;
        const optionId = this.readCString(optionPtr, 128);
        const name = this.readCString(namePtr, 512);
        if (!optionId || !name || !isSafePackFile(name)) return 0;
        const opt = this.manifest.options.find((o) => o.id === optionId);
        if (!opt || opt.type !== 'folder') return 0;
        if (!Object.hasOwn(this.stagedFolders, optionId) && this.options[optionId] !== '1') return 0;
        this.outMusic.push({
          op: 'play',
          option: optionId,
          name,
          gain: clampFinite(gain, 0, 4),
          fadeS: clampFinite(fadeS, 0, 60),
          loop: (loop >>> 0) !== 0,
        });
        return 1;
      },
      osm_music_stop: (fadeS) => {
        if (!this.allow('music', 'osm_music_stop')) return;
        this.outMusic.push({ op: 'stop', fadeS: clampFinite(fadeS, 0, 60) });
      },
      osm_panel_view: (display, px) => {
        if (!this.allow('view', 'osm_panel_view')) return 0;
        const id = display >>> 0;
        if (!this.displays.has(id)) return 0;
        const size = Math.max(128, Math.min(1024, px >>> 0));
        return this.previewData.panelViewTargetId ? this.previewData.panelViewTargetId(id, size) | 0 : 0;
      },
      osm_ship_aboard: (ship) => {
        return (ship >>> 0) === this.shipHandle && this.ship !== null && this.ship.aboard ? 1 : 0;
      },
      osm_sound_playing: (voice) => {
        if (!this.allow('audio', 'osm_sound_playing')) return 0;
        const id = voice >>> 0;
        if (id === 0) return 0;
        return this.playingVoices.has(id) ? 1 : 0;
      },
    };
  }
}

function addSceneBuffers(scene: Scene, add: (v: ArrayBufferView) => void): void {
  for (const piece of scene.pieces) {
    if (piece.kind === 'lines' || piece.kind === 'points') add(piece.xyz);
    else if (piece.kind === 'mesh') {
      add(piece.xyz);
      add(piece.triangles);
      if (piece.vertexColors) add(piece.vertexColors);
    }
  }
}

/** The arrays in the pictures, which can go over to another thread whole. */
export function arraysOf(p: ModPictures): readonly ArrayBuffer[] {
  const seen = new Set<ArrayBuffer>();
  const add = (view: ArrayBufferView): void => {
    if (view.buffer instanceof ArrayBuffer) seen.add(view.buffer);
  };
  for (const panel of p.panels) {
    for (const step of panel.steps.steps) {
      if (step.kind === 'shape') add(step.xy);
      else if (step.kind === 'pixels') add(step.px);
    }
  }
  for (const scene of p.scenes) {
    addSceneBuffers(scene.scene, add);
  }
  if (p.effects) {
    if (p.effects.audio) {
      for (const cmd of p.effects.audio) {
        if (cmd.op === 'load') add(cmd.bytes);
      }
    }
    if (p.effects.shipScene) {
      addSceneBuffers(p.effects.shipScene, add);
    }
    if (p.effects.meshes) {
      for (const cmd of p.effects.meshes) {
        if (cmd.op === 'create') {
          add(cmd.positions);
          if (cmd.normals) add(cmd.normals);
          if (cmd.uvs) add(cmd.uvs);
          add(cmd.indices);
          if (cmd.textureRgba) add(cmd.textureRgba);
        } else if (cmd.op === 'draw') {
          add(cmd.mat4);
        }
      }
    }
  }
  return [...seen];
}
