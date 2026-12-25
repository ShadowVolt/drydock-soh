// SPDX-License-Identifier: MIT
// A minimal PNG reader for tests: 8-bit gray, RGB or RGBA, no interlace, which is what core's render writes.
import { inflateSync } from 'node:zlib';

export interface Pixels { width: number; height: number; at(x: number, y: number): [number, number, number] }

export function readPng(png: Uint8Array): Pixels {
  const b = Buffer.from(png);
  let pos = 8;
  let width = 0, height = 0, channels = 3;
  const data: Buffer[] = [];
  while (pos < b.length) {
    const len = b.readUInt32BE(pos);
    const type = b.toString('latin1', pos + 4, pos + 8);
    const body = b.subarray(pos + 8, pos + 8 + len);
    if (type === 'IHDR') {
      width = body.readUInt32BE(0);
      height = body.readUInt32BE(4);
      if (body[8] !== 8 || body[12] !== 0 || ![0, 2, 6].includes(body[9]!)) throw new Error('only 8-bit gray, RGB or RGBA PNGs are read');
      channels = body[9] === 0 ? 1 : body[9] === 2 ? 3 : 4;
    } else if (type === 'IDAT') data.push(body);
    pos += 12 + len;
  }
  const raw = inflateSync(Buffer.concat(data));
  const stride = width * channels;
  const out = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    const f = raw[y * (stride + 1)]!;
    for (let i = 0; i < stride; i++) {
      const x = raw[y * (stride + 1) + 1 + i]!;
      const a = i >= channels ? out[y * stride + i - channels]! : 0;
      const up = y > 0 ? out[(y - 1) * stride + i]! : 0;
      const c = y > 0 && i >= channels ? out[(y - 1) * stride + i - channels]! : 0;
      let v = x;
      if (f === 1) v += a;
      else if (f === 2) v += up;
      else if (f === 3) v += (a + up) >> 1;
      else if (f === 4) {
        const p = a + up - c, pa = Math.abs(p - a), pb = Math.abs(p - up), pc = Math.abs(p - c);
        v += pa <= pb && pa <= pc ? a : pb <= pc ? up : c;
      }
      out[y * stride + i] = v & 255;
    }
  }
  const [g, b2] = channels === 1 ? [0, 0] : [1, 2];
  return { width, height, at: (x, y) => [out[y * stride + x * channels]!, out[y * stride + x * channels + g]!, out[y * stride + x * channels + b2]!] };
}
