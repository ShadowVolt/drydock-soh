// SPDX-License-Identifier: MIT
// The game's pictures that the look "As in game" draws with, by their files: each asked for once and kept for the page's life, as
// it is the same in every design. No DOM.
import * as THREE from 'three';
import type { GamePixels, GamePicture } from '@drydock-soh/core/api';

/**
 * RGBA rows, top first, as a texture whose bottom row is at v = 0. `lit`: shown as a surface's picture, so three decodes its colors;
 * else read as stored, for what is mixed or added in stored values.
 */
export function pixelTexture(p: GamePixels & Partial<Pick<GamePicture, 'repeat' | 'mipmaps'>>, lit: boolean): THREE.DataTexture {
  const t = new THREE.DataTexture(p.px, p.w, p.h, THREE.RGBAFormat, THREE.UnsignedByteType);
  t.flipY = true;
  t.premultiplyAlpha = false;
  t.colorSpace = lit ? THREE.SRGBColorSpace : THREE.NoColorSpace;
  t.wrapS = t.wrapT = p.repeat === false ? THREE.ClampToEdgeWrapping : THREE.RepeatWrapping;
  t.generateMipmaps = p.mipmaps === true;
  t.minFilter = p.mipmaps ? THREE.LinearMipmapLinearFilter : THREE.LinearFilter;
  t.magFilter = THREE.LinearFilter;
  t.needsUpdate = true;
  return t;
}

/** Null when it can't be read; undefined when the asking came to nothing, so that it is asked again. */
export type FetchPicture = (file: string) => Promise<GamePicture | null | undefined>;

export class GamePictures {
  private readonly got = new Map<string, GamePicture | null>();
  private readonly made = new Map<string, THREE.Texture>();
  private readonly asked = new Set<string>();

  constructor(private readonly fetch: FetchPicture, private readonly arrived: () => void) {}

  /** The picture as a surface shows it (`lit`), or as stored; null until it is here, and for one that can't be read. */
  texture(file: string, lit: boolean): THREE.Texture | null {
    const key = `${lit ? 'lit' : 'raw'} ${file}`;
    const had = this.made.get(key);
    if (had) return had;
    const p = this.got.get(file);
    if (p) {
      const t = pixelTexture(p, lit);
      this.made.set(key, t);
      return t;
    }
    if (p === undefined && !this.asked.has(file)) {
      this.asked.add(file);
      this.fetch(file).then(
        (x) => {
          this.asked.delete(file);
          if (x === undefined) return;
          this.got.set(file, x);
          this.arrived();
        },
        (e: unknown) => {
          this.asked.delete(file);
          console.warn(`the game's picture ${file} couldn't be fetched`, e);
        },
      );
    }
    return null;
  }

  pending(): number {
    return this.asked.size;
  }

  dispose(): void {
    for (const t of this.made.values()) t.dispose();
    this.made.clear();
  }
}
