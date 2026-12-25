// SPDX-License-Identifier: MIT
// A small PNG reader for the tools' tests: 8-bit RGB or RGBA, no interlace, as core's render writes them. It reads
// one pixel's red, green and blue, so a test can count the pixels two renders differ in.
import { inflateSync } from 'node:zlib';

export interface Pixels { width: number; height: number; at(x: number, y: number): [number, number, number] }

/** Paeth's predictor (PNG filter 4). */
function paeth(a: number, b: number, c: number): number {
  const p = a + b - c;
  const pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
  return pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
}

export function readPng(png: Uint8Array): Pixels {
  const b = Buffer.from(png);
  let width = 0, height = 0, channels = 3;
  const idat: Buffer[] = [];
  for (let pos = 8; pos < b.length; ) {
    const len = b.readUInt32BE(pos);
    const type = b.toString('latin1', pos + 4, pos + 8);
    const body = b.subarray(pos + 8, pos + 8 + len);
    if (type === 'IHDR') {
      width = body.readUInt32BE(0);
      height = body.readUInt32BE(4);
      if (body[8] !== 8 || body[12] !== 0 || (body[9] !== 2 && body[9] !== 6)) throw new Error('readPng reads 8-bit RGB or RGBA without interlace');
      channels = body[9] === 2 ? 3 : 4;
    } else if (type === 'IDAT') idat.push(body);
    pos += 12 + len;
  }
  const raw = inflateSync(Buffer.concat(idat));
  const stride = width * channels;
  const px = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)]!;
    for (let i = 0; i < stride; i++) {
      const left = i >= channels ? px[y * stride + i - channels]! : 0;
      const up = y > 0 ? px[(y - 1) * stride + i]! : 0;
      const upLeft = y > 0 && i >= channels ? px[(y - 1) * stride + i - channels]! : 0;
      const pred = filter === 1 ? left : filter === 2 ? up : filter === 3 ? (left + up) >> 1 : filter === 4 ? paeth(left, up, upLeft) : 0;
      px[y * stride + i] = (raw[y * (stride + 1) + 1 + i]! + pred) & 255;
    }
  }
  return { width, height, at: (x, y) => [px[y * stride + x * channels]!, px[y * stride + x * channels + 1]!, px[y * stride + x * channels + 2]!] };
}
