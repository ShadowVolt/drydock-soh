// SPDX-License-Identifier: MIT
// The view's library textures: core decodes each in the document worker as the game loads that id
// (AuTextureLibItem::LibraryTexture, OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:672-692) and sends the
// pixels; here they become DataTextures, asked for once per id and kept for the page's life (an id shows the same image in
// every design). No DOM: it runs in Node for tests.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import type { LibraryTextureAnswer } from '../../shared/library-texture';
import { alphaKindOf, type AlphaKind } from './ship-scene';

/** WebGL2's largest texture side here; the Viewport sets it when WebGL starts (setMaxTextureSize). */
let maxTextureSize = 16384;

/** The largest texture side the view can draw: a library texture bigger than this comes at the mip level that fits. */
export function setMaxTextureSize(n: number): void {
  if (Number.isFinite(n) && n >= 1) maxTextureSize = Math.floor(n);
}

/** The largest texture side the view can draw, for a texture another canvas asks for. */
export const largestTexture = (): number => maxTextureSize;

/** The game's average color stands in for an id without one: core's neutral gray. */
const NEUTRAL: readonly [number, number, number] = [158, 158, 158];

/**
 * The DataTexture the viewport draws a library answer with: the RGBA bytes as sent, rows top first, so flipY puts the
 * image's bottom row at v = 0 as the game's upload does (OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:3903-3929);
 * sRGB, unpremultiplied; repeating across, and up and down unless the rule clamps (clampEdges 3, :1196-1200); mipmapped,
 * GL_LINEAR_MIPMAP_LINEAR when shrunk and GL_LINEAR when magnified. userData.source is { kind: 'library', id } for the
 * id shown and userData.level the mip level sent.
 */
export function libraryDataTexture(a: Extract<LibraryTextureAnswer, { ok: true }>): THREE.DataTexture {
  const t = new THREE.DataTexture(a.px, a.w, a.h, THREE.RGBAFormat, THREE.UnsignedByteType);
  t.flipY = true;
  t.premultiplyAlpha = false;
  t.colorSpace = THREE.SRGBColorSpace;
  t.wrapS = THREE.RepeatWrapping;
  t.wrapT = a.wrapV === 'clamp' ? THREE.ClampToEdgeWrapping : THREE.RepeatWrapping;
  t.generateMipmaps = true;
  t.minFilter = THREE.LinearMipmapLinearFilter;
  t.magFilter = THREE.LinearFilter;
  t.userData.source = { kind: 'library', id: a.shownId };
  t.userData.level = a.level;
  t.needsUpdate = true;
  return t;
}

/** Library id `id`'s average color as a one-texel texture: what shows when its file couldn't be read. */
function flatTexture(id: number): THREE.DataTexture {
  const c = api.LIBRARY_COLOURS[id] ?? NEUTRAL;
  const t = new THREE.DataTexture(Uint8Array.from([c[0], c[1], c[2], 255]), 1, 1, THREE.RGBAFormat, THREE.UnsignedByteType);
  t.colorSpace = THREE.SRGBColorSpace;
  t.wrapS = t.wrapT = THREE.RepeatWrapping;
  t.magFilter = t.minFilter = THREE.LinearFilter;
  t.userData.source = { kind: 'library', id };
  t.userData.fallback = true;
  t.needsUpdate = true;
  return t;
}

/**
 * The library textures the view has asked for, by the id shown. Each is fetched once, at the size the GPU takes, and
 * kept for the page's life; `arrived` hears each one land, `missing` the first that couldn't be read (its average color
 * stands in). A stale answer (the worker was lost first) is forgotten, so the next ask fetches it again.
 */
export class LibraryTextures {
  private readonly made = new Map<number, THREE.Texture>();
  private readonly kinds = new Map<number, AlphaKind>();
  private readonly asked = new Set<number>();
  private warned = false;

  constructor(private readonly o: { fetch(texId: number, maxSize: number): Promise<LibraryTextureAnswer>; arrived(id: number): void; missing(): void }) {}

  /** The texture of shown id `id` once it has arrived (asked for once, cached by id for the page's life); null meanwhile. */
  texture(id: number): THREE.Texture | null {
    const t = this.made.get(id);
    if (t) return t;
    if (!this.asked.has(id)) this.ask(id);
    return null;
  }

  /** What texture `id`'s alpha asks of the draw (alphaKindOf); null until it has arrived. */
  alpha(id: number): AlphaKind | null {
    return this.kinds.get(id) ?? null;
  }

  /** How many asked-for textures haven't arrived. */
  pending(): number {
    return this.asked.size;
  }

  private ask(id: number): void {
    this.asked.add(id);
    this.o.fetch(id, maxTextureSize).then(
      (a) => this.answered(id, a),
      (err: unknown) => {
        // A fetch that fails outright is as a lost answer: asked again next time.
        this.asked.delete(id);
        console.warn(`library texture ${id} couldn't be fetched`, err);
      },
    );
  }

  private answered(id: number, a: LibraryTextureAnswer): void {
    this.asked.delete(id);
    if (!a.ok && a.reason === 'stale') return;
    if (a.ok) {
      this.made.set(id, libraryDataTexture(a));
      this.kinds.set(id, alphaKindOf(a.px));
    } else {
      this.made.set(id, flatTexture(id));
      this.kinds.set(id, 'opaque');
      if (!this.warned) {
        this.warned = true;
        this.o.missing();
      }
    }
    this.o.arrived(id);
  }
}
