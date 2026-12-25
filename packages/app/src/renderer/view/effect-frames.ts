// SPDX-License-Identifier: MIT
// The view's surface effect frames (Surface A Task 6): core decodes each frame file in the document worker from the
// copy bundled with it (api.effectFrameImage), and here it becomes one DataTexture per file, shared by every face that
// shows that frame, asked for once and kept for the page's life (a frame is the same in every design). A frame that
// can't be read draws no effect. No DOM: it runs in Node for tests.
import * as THREE from 'three';
import type { LibraryTextureAnswer } from '../../shared/library-texture';

/**
 * The texture a frame answer is drawn with: the RGBA bytes as sent, rows top first, so flipY puts the image's bottom
 * row at v = 0 as the game uploads it and as core samples it; repeating both ways and mipmapped, GL_LINEAR, as the
 * game loads a frame (AuTextureLibItem::EffectTexture, OpenShoresMain@1c4a45c src/lib/graphics/augleffects.cpp:700-706,
 * which leaves the wrap at GL_REPEAT). No color space: the shader reads the texel as stored and mixes it over the lit
 * color in stored values, as Sc.f.glsl does (painted-material.ts EFFECT_MIX). userData.file names the frame.
 */
export function frameTexture(file: string, a: Extract<LibraryTextureAnswer, { ok: true }>): THREE.DataTexture {
  const t = new THREE.DataTexture(a.px, a.w, a.h, THREE.RGBAFormat, THREE.UnsignedByteType);
  t.flipY = true;
  t.premultiplyAlpha = false;
  t.colorSpace = THREE.NoColorSpace;
  t.wrapS = t.wrapT = THREE.RepeatWrapping;
  t.generateMipmaps = true;
  t.minFilter = THREE.LinearMipmapLinearFilter;
  t.magFilter = THREE.LinearFilter;
  t.userData.file = file;
  t.needsUpdate = true;
  return t;
}

/**
 * The effect frames the view has asked for, by file. Each is fetched once and kept; `arrived` hears each answer land
 * (a frame, or a frame that can't be read, which then draws nothing and is never asked again). A stale answer (the
 * worker was lost first) is forgotten, so the next ask fetches it again.
 */
export class EffectFrames {
  private readonly made = new Map<string, THREE.Texture | null>();
  private readonly asked = new Set<string>();

  constructor(private readonly o: { fetch(file: string): Promise<LibraryTextureAnswer>; arrived(): void }) {}

  /** Frame `file`'s texture once it has arrived (asked for once, the same object every time); null meanwhile, or for one that can't be read. */
  texture(file: string): THREE.Texture | null {
    const t = this.made.get(file);
    if (t !== undefined) return t;
    if (!this.asked.has(file)) this.ask(file);
    return null;
  }

  /** How many frames asked for haven't arrived. */
  pending(): number {
    return this.asked.size;
  }

  private ask(file: string): void {
    this.asked.add(file);
    this.o.fetch(file).then(
      (a) => {
        this.asked.delete(file);
        if (!a.ok && a.reason === 'stale') return;
        this.made.set(file, a.ok ? frameTexture(file, a) : null);
        this.o.arrived();
      },
      (err: unknown) => {
        // A fetch that fails outright is as a lost answer: asked again next time.
        this.asked.delete(file);
        console.warn(`effect frame ${file} couldn't be fetched`, err);
      },
    );
  }
}
