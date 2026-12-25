// SPDX-License-Identifier: MIT
// The view's palette images (BrowserTextures): an image counts as decoding from the moment it is asked for until its
// bitmap lands or its decode fails, so the scene draws the slot's library texture meanwhile, never an empty map.
import { afterEach, describe, expect, it, vi } from 'vitest';
import { BrowserTextures } from '../src/renderer/view/viewport';

/** createImageBitmap stubbed: each call waits until the test settles it. */
function stubDecode(): { settle: ((ok: boolean) => void)[] } {
  const calls: { settle: ((ok: boolean) => void)[] } = { settle: [] };
  vi.stubGlobal('createImageBitmap', () => new Promise((resolve, reject) => calls.settle.push((ok) => (ok ? resolve({ width: 0, height: 0, close: () => undefined }) : reject(new Error('bad png'))))));
  return calls;
}

describe('BrowserTextures', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('an image is decoding from the ask until its bitmap lands', async () => {
    const calls = stubDecode();
    const loaded = vi.fn();
    const t = new BrowserTextures(loaded);
    expect(t.decoding(2)).toBe(false);
    const tex = t.texture(2, new Uint8Array([1]))!;
    expect(t.decoding(2)).toBe(true);
    expect(tex.image ?? null).toBeNull();
    // Asked again meanwhile: the same texture, still decoding, no second decode.
    expect(t.texture(2, new Uint8Array([1]))).toBe(tex);
    expect(calls.settle).toHaveLength(1);
    calls.settle[0]!(true);
    await vi.waitFor(() => expect(loaded).toHaveBeenCalledTimes(1));
    expect(t.decoding(2)).toBe(false);
    expect(t.failed(2)).toBe(false);
    expect(tex.image).not.toBeNull();
  });

  it('an image that fails is no longer decoding, and has failed', async () => {
    const calls = stubDecode();
    const loaded = vi.fn();
    const t = new BrowserTextures(loaded);
    t.texture(4, new Uint8Array([1]));
    expect(t.decoding(4)).toBe(true);
    calls.settle[0]!(false);
    await vi.waitFor(() => expect(loaded).toHaveBeenCalledTimes(1));
    expect(t.decoding(4)).toBe(false);
    expect(t.failed(4)).toBe(true);
  });

  it('a cleared image is no longer decoding', () => {
    stubDecode();
    const t = new BrowserTextures(() => undefined);
    t.texture(5, new Uint8Array([1]));
    t.clear();
    expect(t.decoding(5)).toBe(false);
  });
});
