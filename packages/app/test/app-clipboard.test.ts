// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import { AppClipboard, clipboardPng, clipFromPage, MAX_CLIP_BYTES } from '../src/main/app-clipboard';

const clip = (n: number, size = 8) => ({ bytes: new Uint8Array(size).fill(n), parts: n, from: `Ship ${n}` });

describe('the app clipboard', () => {
  it('holds one clip, tells listeners, and refuses one past 64 MiB', () => {
    const c = new AppClipboard();
    expect(c.get()).toBeNull();
    expect(c.has).toBe(false);
    let told = 0;
    const off = c.onChange(() => told++);
    const first = clip(1);
    c.set(first);
    expect(c.get()).toEqual(first);
    expect(c.has).toBe(true);
    expect(told).toBe(1);
    // A second copy takes the first one's place: one clip at a time.
    c.set(clip(2));
    expect(c.get()?.parts).toBe(2);
    expect(told).toBe(2);
    // Past 64 MiB: refused, the clip as it was, nobody told.
    expect(MAX_CLIP_BYTES).toBe(64 * 1024 * 1024);
    const huge = { bytes: new Uint8Array(MAX_CLIP_BYTES + 1), parts: 1, from: 'Big' };
    expect(() => c.set(huge)).toThrow();
    expect(c.get()?.parts).toBe(2);
    expect(told).toBe(2);
    // Exactly 64 MiB is held.
    c.set({ bytes: new Uint8Array(MAX_CLIP_BYTES), parts: 3, from: 'Edge' });
    expect(c.get()?.parts).toBe(3);
    off();
    c.set(clip(4));
    expect(told).toBe(3);
  });

  it("takes from a page only a clip's shape: bytes, a whole count of parts, a name", () => {
    expect(clipFromPage(clip(2))).toEqual(clip(2));
    for (const bad of [null, 'x', {}, { bytes: [1], parts: 1, from: 'a' }, { bytes: new Uint8Array(1), parts: 0, from: 'a' }, { bytes: new Uint8Array(1), parts: 1.5, from: 'a' }, { bytes: new Uint8Array(1), parts: 1, from: 3 }]) {
      expect(clipFromPage(bad), JSON.stringify(bad)).toBeNull();
    }
    // A long name is cut, so the status line stays a line.
    expect(clipFromPage({ bytes: new Uint8Array(1), parts: 1, from: 'n'.repeat(5000) })?.from.length).toBeLessThanOrEqual(1000);
  });

  it("an image from the clipboard: the system clipboard's PNG, and nothing for text or other bytes", async () => {
    const png = Uint8Array.of(0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3);
    const blob = (b: Uint8Array) => ({ size: b.length, arrayBuffer: async () => b.slice().buffer });
    const item = (types: string[], b: Uint8Array) => ({ types, getType: async () => blob(b) });
    expect(await clipboardPng([item(['text/plain'], png), item(['image/png'], png)])).toEqual(png);
    expect(await clipboardPng([item(['text/plain'], png)])).toBeNull();
    expect(await clipboardPng([item(['image/png'], Uint8Array.of(1, 2, 3))])).toBeNull();
    expect(await clipboardPng([])).toBeNull();
  });
});
