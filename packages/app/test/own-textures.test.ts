// SPDX-License-Identifier: MIT
// The view's own pictures (renderer/view/own-textures.ts): asked for once per key, a missing one drawn as core's plain
// panel, a stale answer asked for again, a Sketch that can't be read noted once per load.
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import type { OwnTextureAnswer } from '../src/shared/library-texture';
import { OwnTextures } from '../src/renderer/view/own-textures';

const tick = (): Promise<void> => new Promise((r) => setTimeout(r, 0));
const ok = (key: string): OwnTextureAnswer => ({ ok: true, key, w: 2, h: 1, px: Uint8Array.from([255, 0, 0, 255, 0, 0, 255, 255]), wrapU: 'clamp', wrapV: 'clamp', mipmaps: true });

/** OwnTextures over a fetch that answers from `answers` in order; what it asked for and heard. */
function made(answers: OwnTextureAnswer[]) {
  const asked: number[] = [], arrived: string[] = [], missed: string[] = [];
  let missing = 0;
  const own = new OwnTextures({
    fetch: (part) => {
      asked.push(part);
      return Promise.resolve(answers.shift() ?? { ok: false, reason: 'stale' });
    },
    arrived: (k) => void arrived.push(k),
    missing: () => void missing++,
    sketchMissed: (m) => void missed.push(`${m.file}:${m.reason}`),
  });
  return { own, asked, arrived, missed, missing: () => missing };
}

describe('OwnTextures', () => {
  it('asks once per key', async () => {
    const t = made([ok('picture:a.png')]);
    expect(t.own.texture('picture:a.png', 5, 'drydock')).toBeNull();
    expect(t.own.texture('picture:a.png', 6, 'drydock')).toBeNull();
    expect(t.own.pending()).toBe(1);
    await tick();
    expect(t.asked).toEqual([5]);
    const tex = t.own.texture('picture:a.png', 7, 'drydock')!;
    expect(tex.userData.source).toEqual({ kind: 'own', key: 'picture:a.png' });
    expect([tex.wrapS, tex.wrapT, tex.generateMipmaps, tex.flipY, tex.colorSpace]).toEqual([THREE.ClampToEdgeWrapping, THREE.ClampToEdgeWrapping, true, true, THREE.SRGBColorSpace]);
    expect(t.own.alpha('picture:a.png')).toBe('opaque');
    expect(t.asked).toEqual([5]);
    expect(t.arrived).toEqual(['picture:a.png']);
  });

  it('a missing picture draws the plain panel', async () => {
    const t = made([{ ok: false, reason: 'missing' }, { ok: false, reason: 'missing' }]);
    t.own.texture('picture:a.png', 1, 'drydock');
    t.own.texture('picture:b.png', 2, 'drydock');
    await tick();
    const panel = t.own.texture('picture:a.png', 1, 'drydock')!;
    expect([...(panel.image as { data: Uint8Array }).data]).toEqual([70, 74, 82, 255]);
    expect(panel.userData.fallback).toBe(true);
    expect(t.missing()).toBe(1);
  });

  it('a stale answer is asked again', async () => {
    const t = made([{ ok: false, reason: 'stale' }, ok('picture:a.png')]);
    t.own.texture('picture:a.png', 1, 'drydock');
    await tick();
    // Told, so the scene takes its textures again and the key is asked for anew.
    expect(t.arrived).toEqual(['picture:a.png']);
    expect(t.own.pending()).toBe(0);
    expect(t.own.texture('picture:a.png', 1, 'drydock')).toBeNull();
    await tick();
    expect(t.asked).toEqual([1, 1]);
    expect(t.own.texture('picture:a.png', 1, 'drydock')).not.toBeNull();
  });

  it('a Sketch that can\'t be read shows its palette, is noted once per load, and is read again after one', async () => {
    const miss: OwnTextureAnswer = { ok: false, reason: 'refused', key: 'sketch:x', file: '~/x.png', sketch: true };
    const t = made([miss, miss]);
    t.own.texture('sketch:x', 3, 'drydock');
    await tick();
    expect(t.own.failed('sketch:x')).toBe(true);
    expect(t.own.texture('sketch:x', 3, 'drydock')).toBeNull();
    expect(t.asked).toEqual([3]);
    expect(t.missed).toEqual(['~/x.png:refused']);
    t.own.startLoad();
    expect(t.own.failed('sketch:x')).toBe(false);
    t.own.texture('sketch:x', 3, 'drydock');
    await tick();
    expect(t.asked).toEqual([3, 3]);
    expect(t.missed).toEqual(['~/x.png:refused', '~/x.png:refused']);
  });
});
