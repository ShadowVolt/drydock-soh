// SPDX-License-Identifier: MIT
// The view's library textures: the pixels core decodes in the document worker, drawn as DataTextures with the game's wrap
// and mipmaps (AuTextureLibItem::LibraryTexture, OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:672-692), asked
// for once per id and kept for the page's life.
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { LibraryTextures, libraryDataTexture, setMaxTextureSize } from '../src/renderer/view/library-textures';
import type { LibraryTextureAnswer } from '../src/shared/library-texture';

type Ok = Extract<LibraryTextureAnswer, { ok: true }>;
const answer = (o: Partial<Ok> = {}): Ok => ({ ok: true, id: 57, shownId: 57, w: 2, h: 2, px: new Uint8Array(16).fill(255), level: 0, wrapV: 'repeat', ...o });

/** A fetch the test answers by hand: each call waits until `answer(i, a)` settles call i. */
function handFetch(): { calls: [number, number][]; fetch: (id: number, max: number) => Promise<LibraryTextureAnswer>; answer: (i: number, a: LibraryTextureAnswer) => Promise<void> } {
  const calls: [number, number][] = [];
  const waiting: ((a: LibraryTextureAnswer) => void)[] = [];
  return {
    calls,
    fetch: (id, max) => {
      calls.push([id, max]);
      return new Promise((r) => waiting.push(r));
    },
    answer: async (i, a) => {
      waiting[i]!(a);
      for (let k = 0; k < 4; k++) await Promise.resolve();
    },
  };
}

describe('library textures in the view', () => {
  it("libraryDataTexture sets the rule's wrap and mipmaps", () => {
    const t = libraryDataTexture(answer({ id: 200, shownId: 0, wrapV: 'clamp', level: 1 }));
    expect(t).toBeInstanceOf(THREE.DataTexture);
    expect(t.wrapS).toBe(THREE.RepeatWrapping);
    expect(t.wrapT).toBe(THREE.ClampToEdgeWrapping);
    expect(t.generateMipmaps).toBe(true);
    expect(t.minFilter).toBe(THREE.LinearMipmapLinearFilter);
    expect(t.magFilter).toBe(THREE.LinearFilter);
    expect(t.colorSpace).toBe(THREE.SRGBColorSpace);
    expect(t.flipY).toBe(true);
    expect(t.premultiplyAlpha).toBe(false);
    expect(t.userData.source).toEqual({ kind: 'library', id: 0 });
    expect(t.userData.level).toBe(1);
    expect(t.version).toBeGreaterThan(0);
    expect(libraryDataTexture(answer()).wrapT).toBe(THREE.RepeatWrapping);
  });

  it('asks once per id and caches across designs', async () => {
    const f = handFetch();
    const arrived: number[] = [];
    const lib = new LibraryTextures({ fetch: f.fetch, arrived: (id) => arrived.push(id), missing: () => {} });
    setMaxTextureSize(4096);
    try {
      expect(lib.texture(57)).toBeNull();
      expect(lib.texture(57)).toBeNull();
      expect(f.calls).toEqual([[57, 4096]]);
      await f.answer(0, answer({ px: Uint8Array.from([1, 2, 3, 255, 1, 2, 3, 128, 1, 2, 3, 255, 1, 2, 3, 255]) }));
      expect(arrived).toEqual([57]);
      const t = lib.texture(57)!;
      expect(t.userData.source).toEqual({ kind: 'library', id: 57 });
      expect(lib.texture(57)).toBe(t);
      expect(lib.alpha(57)).toBe('blend');
      expect(f.calls.length).toBe(1);
    } finally {
      setMaxTextureSize(16384);
    }
  });

  it('a missing texture is its average color, warned once', async () => {
    const f = handFetch();
    let missing = 0;
    const lib = new LibraryTextures({ fetch: f.fetch, arrived: () => {}, missing: () => missing++ });
    lib.texture(57);
    lib.texture(60);
    await f.answer(0, { ok: false, reason: 'missing' });
    await f.answer(1, { ok: false, reason: 'missing' });
    const t = lib.texture(57) as THREE.DataTexture;
    expect(t.userData.fallback).toBe(true);
    expect(t.userData.source).toEqual({ kind: 'library', id: 57 });
    expect([t.image.width, t.image.height]).toEqual([1, 1]);
    expect([...(t.image.data as Uint8Array)]).toEqual([...api.LIBRARY_COLOURS[57]!, 255]);
    expect(lib.alpha(57)).toBe('opaque');
    expect(missing).toBe(1);
  });

  it('a stale answer is asked again', async () => {
    const f = handFetch();
    const arrived: number[] = [];
    const lib = new LibraryTextures({ fetch: f.fetch, arrived: (id) => arrived.push(id), missing: () => {} });
    lib.texture(57);
    await f.answer(0, { ok: false, reason: 'stale' });
    expect(arrived).toEqual([]);
    expect(lib.texture(57)).toBeNull();
    expect(f.calls.map((c) => c[0])).toEqual([57, 57]);
    await f.answer(1, answer());
    expect(lib.texture(57)).not.toBeNull();
  });

  it("pending counts what hasn't arrived", async () => {
    const f = handFetch();
    const lib = new LibraryTextures({ fetch: f.fetch, arrived: () => {}, missing: () => {} });
    expect(lib.pending()).toBe(0);
    lib.texture(57);
    lib.texture(60);
    lib.texture(57);
    expect(lib.pending()).toBe(2);
    await f.answer(1, answer({ id: 60, shownId: 60 }));
    expect(lib.pending()).toBe(1);
    await f.answer(0, { ok: false, reason: 'stale' });
    expect(lib.pending()).toBe(0);
  });
});
