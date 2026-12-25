// SPDX-License-Identifier: MIT
// PNG files for tests and made ships: written, and read back to their pixels, with Node's zlib and nothing of the core, so
// that a test's picture owes nothing to what it tests.
import { crc32, deflateSync, inflateSync } from 'node:zlib';

const SIGNATURE = Uint8Array.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
/** How many samples a pixel has, by color type. */
const CHANNELS: Readonly<Record<number, number>> = { 0: 1, 2: 3, 3: 1, 4: 2, 6: 4 };

function chunk(type: string, data: Uint8Array): Uint8Array {
  const out = new Uint8Array(12 + data.length), v = new DataView(out.buffer);
  v.setUint32(0, data.length);
  for (let i = 0; i < 4; i++) out[4 + i] = type.charCodeAt(i);
  out.set(data, 8);
  v.setUint32(8 + data.length, crc32(out.subarray(4, 8 + data.length)));
  return out;
}

/** A PNG file of rows without a filter: `stride` bytes a row. */
function file(width: number, height: number, colorType: number, bitDepth: number, px: Uint8Array, stride: number, extra: readonly Uint8Array[] = []): Uint8Array {
  if (!(Number.isInteger(width) && Number.isInteger(height) && width > 0 && height > 0) || px.length !== stride * height) throw new RangeError(`${px.length} bytes is not a ${width}×${height} image`);
  const raw = new Uint8Array((stride + 1) * height), head = new Uint8Array(13), v = new DataView(head.buffer);
  for (let y = 0; y < height; y++) raw.set(px.subarray(y * stride, (y + 1) * stride), y * (stride + 1) + 1);
  v.setUint32(0, width);
  v.setUint32(4, height);
  head[8] = bitDepth;
  head[9] = colorType;
  return new Uint8Array(Buffer.concat([SIGNATURE, chunk('IHDR', head), ...extra, chunk('IDAT', deflateSync(raw)), chunk('IEND', new Uint8Array(0))]));
}

/** A PNG file of `rgb`, three bytes a pixel, the top row first. */
export const encodePng = (width: number, height: number, rgb: Uint8Array): Uint8Array => file(width, height, 2, 8, rgb, 3 * width);
/** A PNG file of `rgba`, four bytes a pixel, the top row first. */
export const encodePngRgba = (width: number, height: number, rgba: Uint8Array): Uint8Array => file(width, height, 6, 8, rgba, 4 * width);

/** A PNG file of palette `indices`, one byte a pixel, the top row first: 8 bits a pixel, or 1. `palette` is red, green, blue and alpha of each color. */
export function encodePngIndexed(width: number, height: number, indices: Uint8Array, palette: Uint8Array, bitDepth: 1 | 8): Uint8Array {
  const n = palette.length / 4, stride = bitDepth === 1 ? Math.ceil(width / 8) : width, px = new Uint8Array(stride * height);
  if (!Number.isInteger(n) || n < 1 || n > 1 << bitDepth || indices.some((i) => i >= n)) throw new RangeError(`${n} colors for a picture of ${bitDepth} bits a pixel`);
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) {
    const i = indices[y * width + x]!;
    if (bitDepth === 8) px[y * stride + x] = i;
    else px[y * stride + (x >> 3)]! |= i << (7 - (x & 7));
  }
  const colors = new Uint8Array(3 * n), alpha = new Uint8Array(n);
  for (let i = 0; i < n; i++) {
    colors.set(palette.subarray(4 * i, 4 * i + 3), 3 * i);
    alpha[i] = palette[4 * i + 3]!;
  }
  return file(width, height, 3, bitDepth, px, stride, [chunk('PLTE', colors), ...(alpha.some((a) => a < 255) ? [chunk('tRNS', alpha)] : [])]);
}

export interface DecodedPng {
  readonly width: number;
  readonly height: number;
  readonly bitDepth: number;
  readonly colorType: number;
  /** The rows, the top one first, without their filters. */
  readonly rows: readonly Uint8Array[];
  readonly palette: Uint8Array | null;
  readonly transparency: Uint8Array | null;
}

const paeth = (a: number, b: number, c: number): number => {
  const p = a + b - c, [x, y, z] = [Math.abs(p - a), Math.abs(p - b), Math.abs(p - c)];
  return x <= y && x <= z ? a : y <= z ? b : c;
};

/** A PNG file's pixels. Throws for any other bytes, and for an interlaced picture. */
export function decodePng(png: Uint8Array): DecodedPng {
  if (SIGNATURE.some((x, i) => png[i] !== x)) throw new Error('not a PNG file');
  const v = new DataView(png.buffer, png.byteOffset, png.length), found = new Map<string, Uint8Array[]>();
  for (let at = 8; at < png.length;) {
    const n = v.getUint32(at), kind = String.fromCharCode(...png.subarray(at + 4, at + 8));
    found.set(kind, [...(found.get(kind) ?? []), png.subarray(at + 8, at + 8 + n)]);
    at += 12 + n;
  }
  const head = found.get('IHDR')![0]!, h = new DataView(head.buffer, head.byteOffset, head.length);
  const [width, height, bitDepth, colorType] = [h.getUint32(0), h.getUint32(4), head[8]!, head[9]!];
  if (head[12] !== 0) throw new Error('an interlaced PNG file');
  const bits = bitDepth * CHANNELS[colorType]!, stride = Math.ceil((width * bits) / 8), bpp = Math.max(1, bits >> 3);
  const raw = new Uint8Array(inflateSync(Buffer.concat(found.get('IDAT')!)));
  const rows: Uint8Array[] = [];
  for (let y = 0; y < height; y++) {
    const at = y * (stride + 1), filter = raw[at]!, line = raw.subarray(at + 1, at + 1 + stride), up = rows[y - 1];
    for (let i = 0; i < stride; i++) {
      const a = i >= bpp ? line[i - bpp]! : 0, b = up?.[i] ?? 0, c = i >= bpp ? up?.[i - bpp] ?? 0 : 0;
      line[i] = line[i]! + [0, a, b, (a + b) >> 1, paeth(a, b, c)][filter]!;
    }
    rows.push(line);
  }
  return { width, height, bitDepth, colorType, rows, palette: found.get('PLTE')?.[0] ?? null, transparency: found.get('tRNS')?.[0] ?? null };
}

/** Pixel (x, y) as red, green, blue and alpha, 0 to 1. Of a color without a palette, tRNS's one clear color isn't read. */
export function pixelRgba(img: DecodedPng, x: number, y: number): [number, number, number, number] {
  const row = img.rows[y]!, d = img.bitDepth, max = (1 << d) - 1, n = CHANNELS[img.colorType]!;
  const sample = (k: number): number => {
    const i = x * n + k;
    if (d === 16) return ((row[2 * i]! << 8) | row[2 * i + 1]!) / max;
    return ((row[(i * d) >> 3]! >> (8 - d - ((i * d) & 7))) & max) / (img.colorType === 3 ? 1 : max);
  };
  if (img.colorType === 3) {
    const k = sample(0), p = img.palette!;
    return [p[3 * k]! / 255, p[3 * k + 1]! / 255, p[3 * k + 2]! / 255, (img.transparency?.[k] ?? 255) / 255];
  }
  if (n <= 2) return [sample(0), sample(0), sample(0), n === 2 ? sample(1) : 1];
  return [sample(0), sample(1), sample(2), n === 4 ? sample(3) : 1];
}
