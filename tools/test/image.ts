// SPDX-License-Identifier: MIT
// Pictures for tests: RGBA pixels that a test sets, reads, and writes as a PNG file of the depth it asks for. Nothing of
// the core is in it, so that a picture owes nothing to what it tests.
import { decodePng, encodePngIndexed, encodePngRgba, pixelRgba } from './png';

/** Red, green, blue and, unless it is 255, alpha. */
export type Color = readonly [number, number, number] | readonly [number, number, number, number];
const four = (c: Color): number[] => [c[0], c[1], c[2], c[3] ?? 255];

/** Seeded numbers from 0 up to 1 (mulberry32): the same seed gives the same ones everywhere. */
export function rng(seed: number): () => number {
  let a = (Math.floor(seed) >>> 0) ^ 0x9e3779b9;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export class Image {
  /** The pixels, four bytes each, the top row first. */
  readonly data: Uint8Array;
  constructor(readonly width: number, readonly height: number) {
    this.data = new Uint8Array(width * height * 4);
  }

  static fromPng(png: Uint8Array): Image {
    const d = decodePng(png), img = new Image(d.width, d.height);
    for (let y = 0; y < d.height; y++) for (let x = 0; x < d.width; x++) img.data.set(pixelRgba(d, x, y).map((v) => Math.round(v * 255)), (y * d.width + x) * 4);
    return img;
  }

  /** The pixel at (x, y); clear outside the picture. */
  get(x: number, y: number): [number, number, number, number] {
    if (x < 0 || y < 0 || x >= this.width || y >= this.height) return [0, 0, 0, 0];
    return [...this.data.subarray((y * this.width + x) * 4, (y * this.width + x) * 4 + 4)] as [number, number, number, number];
  }
  fill(c: Color): this {
    return this.rect(0, 0, this.width, this.height, c);
  }
  /** Sets the pixels of a box to `c`; what of it lies outside the picture is left out. */
  rect(x: number, y: number, w: number, h: number, c: Color): this {
    for (let at = Math.max(0, y); at < Math.min(this.height, y + h); at++) for (let i = Math.max(0, x); i < Math.min(this.width, x + w); i++) this.data.set(four(c), (at * this.width + i) * 4);
    return this;
  }

  /** The PNG file: 32 bits a pixel, or a palette of 256 or 2 colors, which the picture must do with; 'auto' takes the least that holds it. */
  toPng({ depth = 32 }: { depth?: 'auto' | 1 | 8 | 32 } = {}): Uint8Array {
    const seen = new Map<number, number>(), indices = new Uint8Array(this.width * this.height), v = new DataView(this.data.buffer);
    if (depth !== 32) for (let p = 0; p < indices.length && seen.size <= 256; p++) {
      const color = v.getUint32(4 * p);
      if (!seen.has(color)) seen.set(color, seen.size);
      indices[p] = seen.get(color)!;
    }
    if (depth === 32 || (depth === 'auto' && seen.size > 256)) return encodePngRgba(this.width, this.height, this.data);
    const table = new Uint8Array(4 * seen.size), t = new DataView(table.buffer);
    for (const [color, i] of seen) t.setUint32(4 * i, color);
    return encodePngIndexed(this.width, this.height, indices, table, depth === 'auto' ? (seen.size <= 2 ? 1 : 8) : depth);
  }
}
