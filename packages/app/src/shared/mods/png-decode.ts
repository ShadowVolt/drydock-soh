// SPDX-License-Identifier: MIT
// Pure-JS bounded RFC 1950/1951 PNG-to-RGBA8 decoder shared across workers and renderer.
// Hard caps match `shared/mods/limits.ts`: 2048x2048 max dimension, 16 MiB RGBA output.
import { MAX_ASSET_PACK_BYTES, MAX_PNG_DIM, MAX_PNG_RGBA_BYTES } from './limits';

const MAX_PNG_IDAT_BYTES = MAX_ASSET_PACK_BYTES;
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
  if (src.length < 6 || expectedBytes < 0 || expectedBytes > MAX_PNG_RGBA_BYTES * 2 + 4096) return null;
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
  if (bitDepth === 16) return row[rowStart + s * 2]!;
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
 * Pure-JS safe PNG-to-RGBA8 decoder (hard cap: 2048x2048 / 16 MiB RGBA).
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
      const type = String.fromCharCode(data[pos + 4]!, data[pos + 5]!, data[pos + 6]!, data[pos + 7]!);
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
        if (width === 0 || height === 0 || width > MAX_PNG_DIM || height > MAX_PNG_DIM) return null;
        if (width * height * 4 > MAX_PNG_RGBA_BYTES) return null;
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
