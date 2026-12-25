// SPDX-License-Identifier: MIT
// The view's effect frames (Surface A Task 6): one texture per frame file, shared by every face showing it, asked of the
// document worker once; a frame that can't be read draws no effect.
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { EffectFrames } from '../src/renderer/view/effect-frames';
import type { LibraryTextureAnswer } from '../src/shared/library-texture';

/** The worker's answer for frame `file`: core's decoded frame, as the doc server sends it. */
function answerFor(file: string): LibraryTextureAnswer {
  const img = api.effectFrameImage(file);
  if (!img) return { ok: false, reason: 'missing' };
  return { ok: true, id: 0, shownId: 0, w: img.w, h: img.h, px: img.px.slice(), level: 0, wrapV: 'repeat' };
}

const settle = (): Promise<void> => new Promise((r) => setTimeout(r, 0));

describe('the effect frames', () => {
  it('asks once per frame file', async () => {
    const asked: string[] = [];
    let arrived = 0;
    const frames = new EffectFrames({
      fetch: async (file) => {
        asked.push(file);
        return answerFor(file);
      },
      arrived: () => void arrived++,
    });
    expect(frames.texture('EffManeuver1.png')).toBeNull();
    expect(frames.texture('EffManeuver1.png')).toBeNull();
    expect(frames.pending()).toBe(1);
    await settle();
    const t = frames.texture('EffManeuver1.png');
    expect(t).toBeInstanceOf(THREE.Texture);
    // One texture for the file, whatever asks for it: the same object each time.
    expect(frames.texture('EffManeuver1.png')).toBe(t);
    expect(t!.userData.file).toBe('EffManeuver1.png');
    // As the game loads a frame (and core samples it): bottom row at v = 0, repeating, mipmapped, read as stored.
    expect(t!.flipY).toBe(true);
    expect([t!.wrapS, t!.wrapT]).toEqual([THREE.RepeatWrapping, THREE.RepeatWrapping]);
    expect(t!.minFilter).toBe(THREE.LinearMipmapLinearFilter);
    expect(t!.colorSpace).toBe(THREE.NoColorSpace);
    expect(frames.texture('EffManeuver2.png')).toBeNull();
    await settle();
    expect(asked).toEqual(['EffManeuver1.png', 'EffManeuver2.png']);
    expect(arrived).toBe(2);
    expect(frames.pending()).toBe(0);
  });

  it('a missing frame draws no effect', async () => {
    const asked: string[] = [];
    let arrived = 0;
    const frames = new EffectFrames({
      fetch: async (file) => {
        asked.push(file);
        return { ok: false, reason: 'missing' };
      },
      arrived: () => void arrived++,
    });
    expect(frames.texture('EffShield3.png')).toBeNull();
    await settle();
    // Told once, so the view draws without it; never asked again.
    expect(arrived).toBe(1);
    expect(frames.texture('EffShield3.png')).toBeNull();
    await settle();
    expect(asked).toEqual(['EffShield3.png']);
    expect(frames.pending()).toBe(0);
  });

  it('a stale answer is asked again', async () => {
    let n = 0;
    const frames = new EffectFrames({ fetch: async (file) => (n++ === 0 ? { ok: false, reason: 'stale' } : answerFor(file)), arrived: () => undefined });
    expect(frames.texture('EffSensor1.png')).toBeNull();
    await settle();
    expect(frames.texture('EffSensor1.png')).toBeNull();
    await settle();
    expect(frames.texture('EffSensor1.png')).toBeInstanceOf(THREE.Texture);
    expect(n).toBe(2);
  });
});
