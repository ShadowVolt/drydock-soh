// SPDX-License-Identifier: MIT
// The Surface tab's Source and Game views (Surface C Task 18B): Source draws a texture's layers in full color on its slot
// or its piece of a shared sheet, a tile at a time and only the tiles a step changed; Game leaves the slot's stored image
// to the view. A real core document stands behind it.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it, vi } from 'vitest';
import { Image } from '../../../tools/test/image';
import { blocks, layerIn, stackImage } from '../../../tools/test/designs';
import { setSheetOverride, sheetOverride } from '../src/renderer/view/sheet-override';
import { BrowserTextures } from '../src/renderer/view/viewport';
import { SheetView } from '../src/renderer/surface/paint/sheet-view';
import { entryOfDoc, layeredDoc, stackOfDoc, type LayeredDoc } from './helpers/layers-harness';

/** A SheetView over a document, with the clock and the schedule in the test's hands. */
function over(d: LayeredDoc, o: { decode?: boolean } = {}) {
  const log = { changed: 0 };
  const later: (() => void)[] = [];
  const sheet = new SheetView({
    state: () => ({ design: d.host.design, companion: d.host.companion }),
    changed: () => void log.changed++,
    schedule: (run) => void later.push(run),
    sliceMs: 1e9,
    ...(o.decode ? { decode: async (png: Uint8Array) => { const i = Image.fromPng(png); return { w: i.width, h: i.height, px: i.data }; } } : {}),
  });
  /** Runs what was scheduled, until nothing is. */
  const settle = async (): Promise<void> => {
    for (let n = 0; n < 50; n++) {
      await Promise.resolve();
      const run = later.shift();
      if (!run) {
        if (!sheet.busy) return;
        await new Promise((r) => setTimeout(r, 0));
        continue;
      }
      run();
    }
  };
  return { sheet, log, settle, later };
}

const whole = (d: LayeredDoc): Image => stackImage(d.host.design, d.host.companion);
const dataOf = (sheet: SheetView, slot = 2): Uint8Array => ((sheet.texture(slot) as unknown as { image: { data: Uint8Array } }).image.data);

/** `png` of the layer `name` changed in box [x, y, w, h]: one tile when the box is inside one. */
function changedPng(d: LayeredDoc, name: string, box: readonly [number, number, number, number], rgba: readonly [number, number, number, number]): Uint8Array {
  const e = entryOfDoc(d.host);
  const l = layerIn(d.host.companion as never, name);
  const img = new Image(e.pixels![l.file!]!.w, e.pixels![l.file!]!.h);
  const was = Image.fromPng(api.layerPng(e.pixels![l.file!] as never));
  img.data.set(was.data);
  for (let y = box[1]; y < box[1] + box[3]; y++) for (let x = box[0]; x < box[0] + box[2]; x++) img.data.set(rgba, (y * img.width + x) * 4);
  return img.toPng();
}

describe('the Source and Game views', () => {
  it("Source shows the stack and Game the slot's image", async () => {
    const d = layeredDoc({ w: 300, h: 200 });
    await d.host.edit('Fill', [api.addLayer('tex-3', { kind: 'fill', fill: { rgba: [200, 30, 30, 255] } })]);
    const v = over(d);
    v.sheet.setMode('game');
    expect(v.sheet.texture(2)).toBeNull();
    v.sheet.setMode('source');
    // Not whole yet: the view keeps the stored image meanwhile.
    expect(v.sheet.texture(2)).toBeNull();
    await v.settle();
    const tex = v.sheet.texture(2);
    expect(tex).not.toBeNull();
    expect(Array.from(dataOf(v.sheet))).toEqual(Array.from(whole(d).data));
    // The fill covers the picture: red where the stored image had its own colors.
    expect(Array.from(dataOf(v.sheet).subarray(0, 4))).toEqual([200, 30, 30, 255]);
    expect(v.sheet.alpha(2)).toBe('opaque');
    v.sheet.setMode('game');
    expect(v.sheet.texture(2)).toBeNull();
    expect(v.sheet.alpha(2)).toBeNull();
    // Choosing a view is no step.
    expect(d.host.steps).toEqual(['Fill']);
    v.sheet.dispose();
  });

  it('until a view is chosen, Source shows while a sheet is due and Game once it is committed, and the page draws again at each change', async () => {
    const d = layeredDoc({ w: 64, h: 64 });
    let due = false;
    let changed = 0;
    const later: (() => void)[] = [];
    const v = new SheetView({ state: () => ({ design: d.host.design, companion: d.host.companion }), changed: () => void changed++, due: () => due, schedule: (run) => void later.push(run), sliceMs: 1e9 });
    expect(v.mode).toBe('game');
    v.update();
    expect(changed).toBe(0);
    due = true;
    expect(v.mode).toBe('source');
    v.update();
    expect(changed).toBe(1);
    // The page asks for the slot's texture, as it does after each change, and the drawing follows.
    expect(v.texture(2)).toBeNull();
    while (later.length) later.shift()!();
    expect(v.texture(2)).not.toBeNull();
    const drawn = changed;
    due = false;
    v.update();
    expect(v.mode).toBe('game');
    expect(changed).toBeGreaterThan(drawn);
    expect(v.texture(2)).toBeNull();
    v.setMode('game');
    due = true;
    v.update();
    expect(v.mode).toBe('game');
    expect(v.chosen).toBe(true);
    v.dispose();
  });

  it('a step redraws only its changed tiles', async () => {
    const d = layeredDoc({ w: 300, h: 200 });
    const v = over(d);
    v.sheet.setMode('source');
    v.sheet.texture(2);
    await v.settle();
    // 300 x 200 px is 5 x 4 tiles.
    expect(v.sheet.tilesDrawn).toBe(20);
    // A new empty layer draws nothing.
    await d.host.edit('Add', [api.addLayer('tex-3', { kind: 'paint' })]);
    v.sheet.update();
    await v.settle();
    expect(v.sheet.tilesDrawn).toBe(20);
    // A mark inside one tile of the paint layer: that tile alone.
    const paint = stackOfDoc(d.host).layers.find((l) => l.name === 'Paint')!;
    await d.host.edit('Mark', [api.setLayerImage('tex-3', paint.id, changedPng(d, 'Paint', [3, 3, 8, 8], [255, 0, 0, 255]))]);
    v.sheet.update();
    await v.settle();
    expect(v.sheet.tilesDrawn).toBe(21);
    expect(Array.from(dataOf(v.sheet))).toEqual(Array.from(whole(d).data));
    // The same layer made less opaque: the tiles it has pixels in, and no others.
    await d.host.edit('Fade', [api.setLayer('tex-3', paint.id, { opacity: 0.5 })]);
    v.sheet.update();
    await v.settle();
    expect(v.sheet.tilesDrawn).toBe(22);
    expect(Array.from(dataOf(v.sheet))).toEqual(Array.from(whole(d).data));
    // Undo comes back the same way.
    await d.host.undo();
    v.sheet.update();
    await v.settle();
    expect(v.sheet.tilesDrawn).toBe(23);
    expect(Array.from(dataOf(v.sheet))).toEqual(Array.from(whole(d).data));
    v.sheet.dispose();
  });

  it('a change under the pointer is drawn as if it were made, then taken back, with no step', async () => {
    const d = layeredDoc({ w: 300, h: 200 });
    await d.host.edit('Add', [api.addLayer('tex-3', { kind: 'paint' })]);
    const paint = stackOfDoc(d.host).layers.find((l) => l.name === 'Paint')!;
    await d.host.edit('Mark', [api.setLayerImage('tex-3', paint.id, changedPng(d, 'Paint', [3, 3, 8, 8], [255, 0, 0, 255]))]);
    const v = over(d);
    v.sheet.setMode('game');
    v.sheet.preview({ texture: 'tex-3', layer: paint.id, patch: { opacity: 0.25 } });
    // The preview shows the layers, whatever view was chosen.
    expect(v.sheet.mode).toBe('source');
    v.sheet.texture(2);
    await v.settle();
    const was = d.host.steps.length;
    const at = (3 * 300 + 3) * 4;
    const base = Array.from(Image.fromPng(api.layerPng(entryOfDoc(d.host).pixels![stackOfDoc(d.host).layers[0]!.file!] as never)).data.subarray(at, at + 4));
    const shown = Array.from(dataOf(v.sheet).subarray(at, at + 4));
    expect(shown).not.toEqual(base);
    expect(shown[0]).toBeGreaterThan(base[0]!);
    v.sheet.preview(null);
    expect(v.sheet.mode).toBe('game');
    expect(v.sheet.texture(2)).toBeNull();
    expect(d.host.steps.length).toBe(was);
    v.sheet.dispose();
  });

  it('a piece of a shared sheet shows in its rect, and the rest of the sheet stays as it was', async () => {
    const sheetPicture = blocks(2, 128, 64);
    const d = layeredDoc({ rect: [16, 8, 48, 32], sheet: sheetPicture });
    const stack = stackOfDoc(d.host);
    expect(stack.size).toEqual([48, 32]);
    await d.host.edit('Fill', [api.addLayer('tex-3', { kind: 'fill', fill: { rgba: [10, 200, 10, 255] } })]);
    const v = over(d, { decode: true });
    v.sheet.setMode('source');
    v.sheet.texture(2);
    await v.settle();
    const data = dataOf(v.sheet);
    const stored = Image.fromPng(d.host.design.palette[2]!.image as Uint8Array);
    expect(stored.width).toBe(128);
    const px = (a: Uint8Array | Uint8ClampedArray, x: number, y: number): number[] => Array.from(a.subarray((y * 128 + x) * 4, (y * 128 + x) * 4 + 4));
    // Inside the piece: the fill. Outside: what the slot's image holds.
    expect(px(data, 20, 10)).toEqual([10, 200, 10, 255]);
    expect(px(data, 63, 39)).toEqual([10, 200, 10, 255]);
    expect(px(data, 2, 2)).toEqual(px(stored.data, 2, 2));
    expect(px(data, 100, 50)).toEqual(px(stored.data, 100, 50));
    v.sheet.dispose();
  });

  it.each([[[16, 8, 48, 32], 128, 64], [[0, 0, 40, 64], 128, 64], [[60, 24, 68, 40], 128, 64], [[20, 20, 1, 1], 64, 64]] as const)('the gutter round a piece at %j takes its edge, as the commit draws it', async (rect, w, h) => {
    const d = layeredDoc({ rect, sheet: blocks(2, w, h) });
    await d.host.edit('Fill', [api.addLayer('tex-3', { kind: 'fill', fill: { rgba: [10, 200, 10, 255] } })]);
    await d.host.edit('See-through', [api.setLayer('tex-3', 'layer-3', { opacity: 0.5 })]);
    const v = over(d, { decode: true });
    v.sheet.setMode('source');
    v.sheet.texture(2);
    await v.settle();
    const source = dataOf(v.sheet).slice();
    const committed = Image.fromPng(api.committedDesign(d.host.design, d.host.companion).palette[2]!.image as Uint8Array);
    expect([committed.width, committed.height]).toEqual([w, h]);
    let off = 0;
    for (let i = 0; i < source.length; i++) if (Math.abs(source[i]! - committed.data[i]!) > 1) off++;
    expect(off).toBe(0);
    v.sheet.dispose();
  });

  it('a stroke at the edge of a piece takes its gutter along', async () => {
    const d = layeredDoc({ rect: [16, 8, 48, 32], sheet: blocks(2, 128, 64) });
    const v = over(d, { decode: true });
    v.sheet.setMode('source');
    v.sheet.texture(2);
    await v.settle();
    const at = (x: number, y: number): number[] => Array.from(dataOf(v.sheet).subarray((y * 128 + x) * 4, (y * 128 + x) * 4 + 4));
    await d.host.edit('Stroke', [api.setLayerImage('tex-3', 'layer-2', changedPng(d, 'Paint', [0, 10, 4, 4], [250, 1, 2, 255]))]);
    v.sheet.update();
    await v.settle();
    expect(at(16, 19)).toEqual([250, 1, 2, 255]);
    expect(at(9, 19)).toEqual([250, 1, 2, 255]);
    v.sheet.dispose();
  });

  it('long thin, odd and 1 x 1 stacks draw whole', async () => {
    for (const [w, h] of [[64, 2048], [300, 700], [1, 1]] as const) {
      const d = layeredDoc({ w, h });
      await d.host.edit('Fill', [api.addLayer('tex-3', { kind: 'fill', fill: { rgba: [1, 2, 3, 200] } })]);
      const v = over(d);
      v.sheet.setMode('source');
      v.sheet.texture(2);
      await v.settle();
      expect(Array.from(dataOf(v.sheet))).toEqual(Array.from(whole(d).data));
      v.sheet.dispose();
    }
  });

  it('a stack that can\'t be drawn says why and the view keeps the stored image', async () => {
    const d = layeredDoc({ w: 64, h: 64 });
    const e = entryOfDoc(d.host);
    const { pixels: _p, ...bare } = e;
    void _p;
    const v = new SheetView({ state: () => ({ design: d.host.design, companion: { ...d.host.companion, surface: bare } as never }), changed: () => undefined, schedule: (run) => void setTimeout(run, 0) });
    v.setMode('source');
    expect(v.texture(2)).toBeNull();
    await vi.waitFor(() => expect(v.why('tex-3')).toMatch(/not loaded|isn't loaded|aren't loaded/));
    expect(v.texture(2)).toBeNull();
    v.dispose();
  });

  it("layers whose slot is another texture's now are never drawn over it, also while a slider moves", async () => {
    const d = layeredDoc({ w: 64, h: 64 });
    const lost = d.host.companion as api.Companion;
    const e = lost.surface!;
    // As a release that doesn't know layers leaves the list after it moved the slots.
    const other: api.SurfaceTexture = { id: 'tex-9', name: 'Other', source: { file: 'textures/other.png' }, depth: 'auto', dither: false, repeats: false, place: { slot: 2 } };
    const state = { design: d.host.design, companion: { ...lost, surface: { ...e, textures: [...e.textures, other] } } as api.Companion };
    const later: (() => void)[] = [];
    const v = new SheetView({ state: () => state, changed: () => undefined, schedule: (run) => void later.push(run), sliceMs: 1e9 });
    v.setMode('source');
    expect(v.texture(2)).toBeNull();
    v.preview({ texture: 'tex-3', layer: 'layer-1', patch: { opacity: 0.5 } });
    while (later.length) later.shift()!();
    expect(v.texture(2)).toBeNull();
    expect(v.tilesDrawn).toBe(0);
    v.dispose();
  });

  it('draws in slices: no slice runs longer than its budget, and another is asked for while tiles are left', () => {
    const d = layeredDoc({ w: 640, h: 640 });
    let t = 0;
    const later: (() => void)[] = [];
    const v = new SheetView({ state: () => ({ design: d.host.design, companion: d.host.companion }), changed: () => undefined, schedule: (run) => void later.push(run), now: () => (t += 1), sliceMs: 5 });
    v.setMode('source');
    v.texture(2);
    const slices: number[] = [];
    while (later.length) {
      const before = v.tilesDrawn;
      later.shift()!();
      slices.push(v.tilesDrawn - before);
    }
    // 10 x 10 tiles, a few at a time.
    expect(slices.length).toBeGreaterThan(5);
    expect(Math.max(...slices)).toBeLessThanOrEqual(6);
    expect(v.tilesDrawn).toBe(100);
    expect(v.texture(2)).not.toBeNull();
    v.dispose();
  });
});

describe('the view takes the sheet in place of the slot\'s image', () => {
  it('BrowserTextures asks the override first, and decoding and alpha follow it', () => {
    const d = layeredDoc({ w: 64, h: 64 });
    const stub = { texture: vi.fn((slot: number) => (slot === 2 ? ({ isTexture: true } as never) : null)), alpha: vi.fn(() => 'blend' as const) };
    setSheetOverride(stub);
    try {
      const t = new BrowserTextures(() => undefined);
      expect(t.texture(2, new Uint8Array([1]))).toBe(stub.texture.mock.results[0]!.value);
      expect(t.alpha(2)).toBe('blend');
      expect(t.decoding(2)).toBe(false);
      expect(sheetOverride()).toBe(stub);
    } finally {
      setSheetOverride(null);
    }
    expect(d.host.steps).toEqual([]);
  });
});
