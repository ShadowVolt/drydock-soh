// SPDX-License-Identifier: MIT
// Viewport.snapshotPng and View › Save View as Image's action. The WebGL renderer is replaced by one that records what
// it was asked, since the node test environment has no GL; the smoke test checks a real PNG from the real view.
import { describe, expect, it, vi } from 'vitest';

const calls: string[] = [];
vi.mock('three', async (orig) => {
  const real = await orig<typeof import('three')>();
  class FakeRenderer {
    constructor(private readonly o: { canvas: { width: number; height: number } }) {}
    setPixelRatio(r: number): void { this.ratio = r; }
    ratio = 1;
    setClearColor(): void {}
    capabilities = { maxTextureSize: 16384 };
    setSize(w: number, h: number): void { this.o.canvas.width = w * this.ratio; this.o.canvas.height = h * this.ratio; }
    render(): void { calls.push('render'); }
    dispose(): void {}
    localClippingEnabled = false;
  }
  return { ...real, WebGLRenderer: FakeRenderer };
});

import { TEXT } from '../src/shared/text';
import { imageFileName, registerImageActions } from '../src/renderer/actions/image-actions';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { Viewport } from '../src/renderer/view/viewport';
import { ShipScene } from '../src/renderer/view/ship-scene';

const SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

/** A PNG header with IHDR for a w×h RGB image and no pixel data worth decoding (the fake canvas's "encode"). */
function headerPng(w: number, h: number): Uint8Array {
  const b = Buffer.alloc(8 + 12 + 13);
  Buffer.from(SIGNATURE).copy(b);
  b.writeUInt32BE(13, 8);
  b.write('IHDR', 12, 'latin1');
  b.writeUInt32BE(w, 16);
  b.writeUInt32BE(h, 20);
  b[24] = 8;
  b[25] = 2;
  return new Uint8Array(b);
}

function canvasOf(): HTMLCanvasElement {
  const c = {
    width: 0,
    height: 0,
    dataset: {} as Record<string, string>,
    toBlob(done: (b: Blob | null) => void): void {
      calls.push('toBlob');
      done(new Blob([headerPng(this.width, this.height) as Uint8Array<ArrayBuffer>]));
    },
  };
  return c as unknown as HTMLCanvasElement;
}

function viewport(size: [number, number] | null, ratio = 2): Viewport {
  vi.stubGlobal('devicePixelRatio', ratio);
  vi.stubGlobal('requestAnimationFrame', () => 0);
  const v = new Viewport(canvasOf(), new ShipScene({ texture: () => null, clear: () => {} }));
  if (size) v.resize(size[0], size[1]);
  return v;
}

describe('snapshotPng', () => {
  it("gives a PNG of the view's size, drawn once just before it is read", async () => {
    calls.length = 0;
    const v = viewport([300, 200]);
    const png = await v.snapshotPng();
    expect([...png.subarray(0, 8)]).toEqual(SIGNATURE);
    const { width, height } = readHeader(png);
    expect([width, height]).toEqual([v.cssSize[0] * 2, v.cssSize[1] * 2]);
    expect(calls).toEqual(['render', 'toBlob']);
  });

  it('refuses where nothing can be drawn', async () => {
    await expect(viewport(null).snapshotPng()).rejects.toThrow();
  });
});

describe('a view shown and hidden', () => {
  it('tells who asked, with isShown as it is now, until they stop listening', () => {
    const v = viewport([300, 200]);
    const seen: boolean[] = [];
    const off = v.onShown(() => void seen.push(v.isShown));
    v.setShown(false);
    v.setShown(true);
    off();
    v.setShown(false);
    expect(seen).toEqual([false, true]);
  });
});

describe('View › Save View as Image', () => {
  const fixture = (o: { draw?: boolean; save?: unknown } = {}) => {
    const r = new ActionRegistry({ status: () => {}, busy: () => false });
    const said: [string, string | undefined][] = [];
    const saved: [string, Uint8Array][] = [];
    const png = headerPng(8, 4);
    registerImageActions(r, {
      viewport: { webgl: o.draw ?? true, cssSize: [300, 200], snapshotPng: async () => png } as never,
      name: () => 'Marram.SoH',
      save: (async (n: string, b: Uint8Array) => (saved.push([n, b]), o.save ?? { ok: true, name: n })) as never,
      status: (t, k) => void said.push([t, k]),
    });
    return { r, said, saved, png };
  };
  const settle = (): Promise<void> => new Promise((done) => setTimeout(done, 0));

  it('names the file after the design and sends the PNG to main', async () => {
    const { r, said, saved, png } = fixture();
    expect(imageFileName('Marram.SoH')).toBe('Marram.png');
    expect(r.available('view.saveImage', 'object')).toBe(true);
    r.run('view.saveImage', 'object');
    await settle();
    expect(saved).toEqual([['Marram.png', png]]);
    expect(said).toEqual([[TEXT.viewImage.saved('Marram.png'), 'note']]);
  });

  it('says so when main does not answer the save', async () => {
    const r = new ActionRegistry({ status: () => {}, busy: () => false });
    const said: string[] = [];
    registerImageActions(r, { viewport: { webgl: true, cssSize: [1, 1], snapshotPng: async () => headerPng(1, 1) } as never, name: () => 'A', save: async () => { throw new Error('gone'); }, status: (t) => void said.push(t) });
    r.run('view.saveImage', 'object');
    await settle();
    expect(said).toEqual([TEXT.viewImage.notSaved]);
  });

  it('says why when the view cannot be drawn, and stays quiet when the save window is cancelled', async () => {
    expect(fixture({ draw: false }).r.available('view.saveImage', 'object')).toBe(TEXT.viewImage.cantDraw);
    const c = fixture({ save: { ok: false, reason: 'cancelled' } });
    c.r.run('view.saveImage', 'object');
    await settle();
    expect(c.said).toEqual([]);
    const f = fixture({ save: { ok: false, reason: 'Nope.' } });
    f.r.run('view.saveImage', 'object');
    await settle();
    expect(f.said).toEqual([['Nope.', 'problem']]);
  });
});

function readHeader(png: Uint8Array): { width: number; height: number } {
  const b = Buffer.from(png);
  return { width: b.readUInt32BE(16), height: b.readUInt32BE(20) };
}
