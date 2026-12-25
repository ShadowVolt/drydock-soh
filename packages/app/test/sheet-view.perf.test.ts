// SPDX-License-Identifier: MIT
// What the Layers screen costs on a 2048 x 2048 stack of five layers (Surface C Task 18B): no slice of the work the page
// does for Source, thumbnails or what is due may hold it for as long as 50 ms, and a step redraws only what it changed. In the perf
// group, one file at a time, on the main machine. The figures are printed for the task's report.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { Image } from '../../../tools/test/image';
import { blocks, entryOf } from '../../../tools/test/designs';
import { CommitWatch } from '../src/renderer/surface/paint/commit-watch';
import { ThumbCache } from '../src/renderer/surface/paint/layer-thumb';
import { SheetView } from '../src/renderer/surface/paint/sheet-view';
import { layeredDoc, stackOfDoc } from './helpers/layers-harness';

const ms = (t0: number): number => Math.round((performance.now() - t0) * 10) / 10;

/** A stack of five layers, 2048 px unless said: the picture, a paint layer with a few marks, two image layers (one see-through) and a fill. */
async function fiveLayers(size = 2048) {
  const d = layeredDoc({ w: size, h: size });
  const see = (seed: number): Uint8Array => blocks(seed, size, size, 8, 64, true).toPng();
  // One step each: the edits of a step all read the layers as they were before it.
  await d.host.edit('Streaks', [api.addLayer('tex-3', { kind: 'image', name: 'Streaks', png: see(11) })]);
  await d.host.edit('Plates', [api.addLayer('tex-3', { kind: 'image', name: 'Plates', png: see(12) })]);
  await d.host.edit('Wash', [api.addLayer('tex-3', { kind: 'fill', name: 'Wash', fill: { rgba: [20, 40, 80, 90] } })]);
  return d;
}

describe('the Layers screen on a 2048 x 2048 stack of five layers', () => {
  it('draws Source in slices that never hold the page, and a step redraws only its tiles', async () => {
    const d = await fiveLayers();
    expect(stackOfDoc(d.host).layers).toHaveLength(5);
    const slices: number[] = [];
    const later: (() => void)[] = [];
    const v = new SheetView({
      state: () => ({ design: d.host.design, companion: d.host.companion }),
      changed: () => undefined,
      schedule: (run) => void later.push(run),
      due: () => true,
    });
    const run = (): { total: number; longest: number; slices: number } => {
      const t0 = performance.now();
      let longest = 0, n = 0;
      while (later.length) {
        const s0 = performance.now();
        later.shift()!();
        longest = Math.max(longest, performance.now() - s0);
        slices.push(performance.now() - s0);
        n++;
      }
      return { total: performance.now() - t0, longest, slices: n };
    };
    v.update();
    v.texture(2);
    const first = run();
    console.log(`sheet view, first full draw of 1,024 tiles x 5 layers: ${Math.round(first.total)} ms in ${first.slices} slices, longest ${Math.round(first.longest)} ms`);
    expect(v.tilesDrawn).toBe(1024);
    expect(first.longest, 'no slice holds the page for 50 ms').toBeLessThan(50);
    // A mark inside one tile of the paint layer.
    const paint = stackOfDoc(d.host).layers[1]!;
    const png = Image.fromPng(api.layerPng(entryOf(d.host.companion as never).pixels![paint.file!] as never));
    for (let y = 5; y < 20; y++) for (let x = 5; x < 20; x++) png.data.set([255, 0, 0, 255], (y * 2048 + x) * 4);
    await d.host.edit('Mark', [api.setLayerImage('tex-3', paint.id, png.toPng())]);
    const t1 = performance.now();
    v.update();
    const stepCost = ms(t1);
    const step = run();
    console.log(`sheet view, one step in one tile: found in ${stepCost} ms, drawn in ${Math.round(step.total)} ms (${v.tilesDrawn - 1024} tile)`);
    expect(v.tilesDrawn).toBe(1025);
    expect(stepCost, 'finding what changed').toBeLessThan(20);
    expect(step.longest).toBeLessThan(50);
    // A layer made less opaque: its own tiles only (the paint layer holds one).
    await d.host.edit('Fade', [api.setLayer('tex-3', paint.id, { opacity: 0.5 })]);
    v.update();
    run();
    expect(v.tilesDrawn).toBe(1026);
    // A fill's opacity changes every tile: drawn whole again, still in slices.
    const wash = stackOfDoc(d.host).layers[4]!;
    await d.host.edit('Wash', [api.setLayer('tex-3', wash.id, { opacity: 0.2 })]);
    v.update();
    const all = run();
    console.log(`sheet view, the fill layer's opacity changed (every tile): ${Math.round(all.total)} ms in ${all.slices} slices, longest ${Math.round(all.longest)} ms`);
    expect(v.tilesDrawn).toBe(2050);
    expect(all.longest).toBeLessThan(50);
    v.dispose();
  }, 120_000);

  it.each([512, 1024, 2048])('the picture follows a hand on the opacity slider, and no slice holds the page: %i px', async (size) => {
    const d = await fiveLayers(size);
    const slices: number[] = [], shown: [number, number][] = [];
    const v: SheetView = new SheetView({
      state: () => ({ design: d.host.design, companion: d.host.companion }),
      changed: () => {
        const tex = v?.texture(2) as unknown as { image: { width: number } } | null;
        if (tex) shown.push([performance.now(), tex.image.width]);
      },
      schedule: (run) => void setTimeout(() => {
        const t = performance.now();
        run();
        slices.push(performance.now() - t);
      }, 0),
    });
    v.setMode('source');
    v.texture(2);
    await v.settled();
    const wash = stackOfDoc(d.host).layers[4]!;
    slices.length = shown.length = 0;
    // 120 moves, one a frame, as the reviewer's probe made them.
    const start = performance.now();
    await new Promise<void>((done) => {
      let k = 0;
      const hand = setInterval(() => {
        v.preview({ texture: 'tex-3', layer: wash.id, patch: { opacity: 1 - k++ / 200 } });
        if (k === 120) (clearInterval(hand), done());
      }, 16);
    });
    const stop = performance.now(), during = shown.filter((x) => x[0] < stop);
    await d.host.edit('Opacity', [api.setLayer('tex-3', wash.id, { opacity: 0.4 })]);
    v.update();
    v.preview(null);
    await v.settled();
    const last = shown.at(-1)!;
    console.log(`sheet view, dragging at ${size} px: ${during.length} pictures of ${during[0]?.[1]} px in ${Math.round(stop - start)} ms, the first after ${Math.round((during[0]?.[0] ?? NaN) - start)} ms; the whole sheet ${Math.round(last[0] - stop)} ms after the release; longest slice ${Math.round(Math.max(...slices))} ms`);
    expect(during.length).toBeGreaterThan(10);
    expect(last[1]).toBe(size);
    expect(Math.max(...slices), 'no slice holds the page for 50 ms').toBeLessThan(50);
    v.dispose();
  }, 120_000);

  it('a gradient at 2048 px, laid out by the worker, is drawn and dragged without holding the page', async () => {
    const d = layeredDoc({ w: 2048, h: 2048 });
    const fill = { kind: 'linear' as const, from: [0, 0, 0] as const, to: [3, 0, 0] as const, colors: [{ rgba: [255, 0, 0, 255] as const }, { rgba: [0, 0, 255, 255] as const }] as const };
    await d.host.edit('Gradient', [api.addLayer('tex-3', { kind: 'fill', fill: fill as never })]);
    const t0 = performance.now();
    const laid = api.laidLayers(d.host.design, d.host.companion, 'tex-3');
    console.log(`gradient at 2048 px: laid out in ${Math.round(performance.now() - t0)} ms, in the worker`);
    const slices: number[] = [];
    const v = new SheetView({
      state: () => ({ design: d.host.design, companion: d.host.companion }), changed: () => undefined, laid: async () => laid,
      schedule: (run) => void setTimeout(() => {
        const t = performance.now();
        run();
        slices.push(performance.now() - t);
      }, 0),
    });
    v.setMode('source');
    v.texture(2);
    await v.settled();
    const first = Math.max(...slices);
    slices.length = 0;
    for (let k = 0; k < 40; k++) {
      v.preview({ texture: 'tex-3', layer: 'layer-3', patch: { opacity: 1 - k / 50 } });
      await new Promise((r) => setTimeout(r, 16));
    }
    console.log(`gradient at 2048 px: longest slice ${Math.round(first)} ms drawing it, ${Math.round(Math.max(...slices))} ms dragging its opacity`);
    expect(Math.max(first, ...slices)).toBeLessThan(50);
    v.dispose();
  }, 120_000);

  it('thumbnails: all five in a few milliseconds, and one tile\'s change cheaper still', async () => {
    const d = await fiveLayers();
    const e = entryOf(d.host.companion as never);
    const files = stackOfDoc(d.host).layers.flatMap((l) => (l.file ? [l.file] : []));
    const cache = new ThumbCache();
    const t0 = performance.now();
    for (const f of files) cache.get(f, e.pixels![f] as never);
    const all = ms(t0);
    const f = files[0]!;
    const r = e.pixels![f]!;
    const next = { ...r, tiles: r.tiles.slice() };
    next.tiles[0] = new Uint8Array(next.tiles[0]!).fill(200);
    const t1 = performance.now();
    cache.get(f, next as never);
    const one = ms(t1);
    console.log(`thumbnails: ${files.length} layers at 64 px in ${all} ms; one tile changed in ${one} ms`);
    expect(all).toBeLessThan(50);
    expect(one).toBeLessThan(10);
  }, 120_000);

  it('what is due: the hashes are made ready in slices under 50 ms, then the answer is quick', async () => {
    const d = await fiveLayers();
    // As a page holds a design it has just opened: its tiles are its own, hashed by no one.
    const entry = d.host.companion.surface!;
    const pixels = Object.fromEntries(Object.entries(entry.pixels!).map(([f, r]) => [f, { ...r, tiles: r.tiles.map((t) => (t ? new Uint8Array(t) : null)) }]));
    const companion = { ...d.host.companion, surface: { ...entry, pixels } } as api.Companion;
    const later: (() => void)[] = [];
    const w = new CommitWatch({ state: () => ({ design: d.host.design, companion }), schedule: (run) => void later.push(run) });
    const t0 = performance.now();
    w.update();
    let longest = performance.now() - t0, n = 1;
    while (later.length) {
      const s0 = performance.now();
      later.shift()!();
      longest = Math.max(longest, performance.now() - s0);
      n++;
    }
    const total = ms(t0);
    console.log(`what is due: ${total} ms in ${n} slices, longest ${Math.round(longest)} ms; due ${[...w.due].join(',') || 'none'}`);
    expect(longest).toBeLessThan(50);
    const t1 = performance.now();
    w.update();
    console.log(`what is due again, tiles hashed: ${ms(t1)} ms`);
    expect(ms(t1)).toBeLessThan(20);
  }, 120_000);

  it('Add Image as Layer\'s copy of a layer and the layout are one edit that moves no pixels', async () => {
    const d = await fiveLayers();
    const t0 = performance.now();
    await d.host.edit('Copy', [api.addLayer('tex-3', { like: stackOfDoc(d.host).layers[2]!.id })]);
    console.log(`duplicate layer of 2048 x 2048 (core, tiles shared): ${ms(t0)} ms`);
    expect(stackOfDoc(d.host).layers).toHaveLength(6);
    expect(ms(t0)).toBeLessThan(500);
  }, 120_000);
});
