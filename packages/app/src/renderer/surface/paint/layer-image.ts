// SPDX-License-Identifier: MIT
// A picture file as an image layer's PNG (Surface C Task 18B): core takes a layer's picture only at the stack's size, so a
// picture of another size is first made that size, as the user chose: fitted (scaled to the stack's size) or kept as it is
// at the middle of a clear layer (cut at the edges when it is larger). A picture of the stack's size goes in as it came,
// when that was a PNG, so its pixels, alpha included, are exactly the file's.
import { decodePicture } from '../import-preview';

export type LayerFit = 'fit' | 'middle';

export interface Rgba {
  readonly w: number;
  readonly h: number;
  readonly px: Uint8Array;
}

/** The page's own pieces, which a test replaces (the node test environment has no canvas). */
export interface ImageTools {
  decode(bytes: Uint8Array): Promise<Rgba>;
  /** `pic` scaled to `w` x `h`. */
  scale(pic: Rgba, w: number, h: number): Promise<Rgba>;
  encode(pic: Rgba): Promise<Uint8Array>;
}

/** `pic` kept at its own size at the middle of a clear picture `w` x `h`: cut at the edges where it is larger, the odd texel to the right and below. */
export function atMiddle(pic: Rgba, w: number, h: number): Rgba {
  const px = new Uint8Array(w * h * 4);
  const ox = Math.floor((w - pic.w) / 2), oy = Math.floor((h - pic.h) / 2);
  for (let y = 0; y < pic.h; y++) {
    const ty = y + oy;
    if (ty < 0 || ty >= h) continue;
    const x0 = Math.max(0, -ox), x1 = Math.min(pic.w, w - ox);
    if (x1 > x0) px.set(pic.px.subarray((y * pic.w + x0) * 4, (y * pic.w + x1) * 4), (ty * w + ox + x0) * 4);
  }
  return { w, h, px };
}

const isPng = (b: Uint8Array): boolean => b[0] === 0x89 && b[1] === 0x50 && b[2] === 0x4e && b[3] === 0x47;

/**
 * The PNG for an image layer of `size` from picture file `bytes`: the file itself when it is a PNG of that size; else
 * `ask` (asked once, with the picture's size) says whether to fit it or keep its pixels at the middle, and null cancels.
 */
export async function layerPicture(
  bytes: Uint8Array,
  size: readonly [number, number],
  ask: (from: readonly [number, number]) => Promise<LayerFit | null>,
  tools: ImageTools = BROWSER,
): Promise<{ png: Uint8Array; resized: LayerFit | null } | null> {
  const pic = await tools.decode(bytes);
  if (pic.w === size[0] && pic.h === size[1]) return { png: isPng(bytes) ? bytes : await tools.encode(pic), resized: null };
  const how = await ask([pic.w, pic.h]);
  if (how === null) return null;
  const made = how === 'fit' ? await tools.scale(pic, size[0], size[1]) : atMiddle(pic, size[0], size[1]);
  return { png: await tools.encode(made), resized: how };
}

/** RGBA drawn on a canvas, scaled to another size with smoothing, and written out as a PNG, with the page's own canvas. */
const BROWSER: ImageTools = {
  decode: (bytes) => decodePicture(bytes, 4096),
  async scale(pic, w, h) {
    const from = new OffscreenCanvas(pic.w, pic.h);
    from.getContext('2d')!.putImageData(new ImageData(new Uint8ClampedArray(pic.px), pic.w, pic.h), 0, 0);
    const to = new OffscreenCanvas(w, h);
    const g = to.getContext('2d', { willReadFrequently: true })!;
    g.imageSmoothingQuality = 'high';
    g.drawImage(from, 0, 0, w, h);
    return { w, h, px: new Uint8Array(g.getImageData(0, 0, w, h).data.buffer) };
  },
  async encode(pic) {
    const c = new OffscreenCanvas(pic.w, pic.h);
    c.getContext('2d')!.putImageData(new ImageData(new Uint8ClampedArray(pic.px), pic.w, pic.h), 0, 0);
    return new Uint8Array(await (await c.convertToBlob({ type: 'image/png' })).arrayBuffer());
  },
};
