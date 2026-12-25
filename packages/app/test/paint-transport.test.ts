// SPDX-License-Identifier: MIT
// Paint layers between the document worker and the page (Surface C Task 5): a step carries the tiles it changed and no
// more, the page's pixels stay the worker's, and a worker lost and replaced gets them back.
import * as api from '@drydock-soh/core/api';
import { beforeEach, describe, expect, it } from 'vitest';
import type { StepData } from '../src/shared/doc-protocol';
import type { DocumentHost } from '../src/renderer/worker-host';
import { loopDoc, settle, type LoopDoc } from './helpers/loop-host';
import { entryOf, layersOf, paint, paintedOf, picture, plated, rgba, startLayers } from './helpers/paint';

let doc: LoopDoc;
let h: DocumentHost;
const worker = (): api.DesignDocument => (doc.server.raw as unknown as { host: api.CheckHost }).host.document!;
/** What each step the page was sent carries. */
const steps = (): StepData[] => doc.server.sent.flatMap((e) => (e.type === 'stepped' ? [e.data!] : []));
const size = (e: unknown): number => JSON.stringify(e, (_k, v) => (v instanceof Uint8Array ? `bytes:${v.length}` : v)).length;
const tilesIn = (s: StepData): number => s.pixels.reduce((n, d) => n + d.tiles.length, 0);

beforeEach(async () => {
  doc = loopDoc();
  const p = plated(300, 200);
  ({ host: h } = await doc.open(p.bytes, p.text));
  await startLayers(h);
  await settle();
  doc.server.sent.length = 0;
});

describe('paint between the worker and the page', () => {
  it("a stroke's step carries its tiles and no layer text", async () => {
    // A 100 x 40 px stroke at (70, 70): two tiles of the 5 x 4.
    const data = new Uint8Array(300 * 200 * 4);
    for (let y = 70; y < 110; y++) data.fill(200, (y * 300 + 70) * 4, (y * 300 + 170) * 4);
    await paint(h, rgba(300, 200, data));
    await settle();
    const [s] = steps();
    expect(steps()).toHaveLength(1);
    expect(s!.pixels.map((d) => [d.file, d.w, d.h, d.tiles.map(([i]) => i)])).toEqual([[layersOf(h)[1]!.file, 300, 200, [6, 7]]]);
    // Each tile in a buffer of its own (the loop's post throws on any other), and nothing of it in the text.
    for (const [, t] of s!.pixels[0]!.tiles) expect(t!.buffer.byteLength).toBe(64 * 64 * 4);
    expect(size({ ...s, pixels: 0 })).toBeLessThan(20_000);
    // An edit that paints nothing carries no pixels.
    doc.server.sent.length = 0;
    await h.edit('Rename', [api.renameTexture(paintedOf(h).id, 'Nose')]);
    await settle();
    expect(steps()[0]!.pixels).toEqual([]);
    expect(steps()[0]!.images).toEqual({});
  });

  it('a sheet made larger has its painted layers enlarged smoothly, not in blocks', async () => {
    // Black on the left half, white on the right: twice the size, the pixel at the border is a gray between them.
    const data = new Uint8Array(300 * 200 * 4).fill(255);
    for (let y = 0; y < 200; y++) for (let x = 0; x < 150; x++) data.fill(0, (y * 300 + x) * 4, (y * 300 + x) * 4 + 3);
    await paint(h, rgba(300, 200, data));
    await h.edit('Resize', [api.resizeStack(paintedOf(h).id, [600, 400])]);
    const p = worker().companion.surface!.pixels![layersOf(h)[1]!.file!]!;
    const red = (x: number): number => p.tiles[Math.floor(x / 64)]![x % 64 * 4]!;
    expect(red(299)).toBeGreaterThan(0);
    expect(red(299)).toBeLessThan(255);
  });

  it("the page's pixels equal the worker's after strokes, undo and redo", async () => {
    const same = (): void => expect(entryOf(h).pixels).toEqual(worker().companion.surface!.pixels);
    same();
    await paint(h, picture(2, 300, 200)); same();
    await h.edit('Add layer', [api.addLayer(paintedOf(h).id, { kind: 'image', png: picture(3, 300, 200) })]); same();
    await paint(h, picture(4, 300, 200), 2); same();
    await h.edit('Resize', [api.resizeStack(paintedOf(h).id, [129, 64])]); same();
    await h.edit('Remove', [api.removeLayer(paintedOf(h).id, layersOf(h)[2]!.id)]); same();
    for (let i = 0; i < 5; i++) { await h.undo(); same(); }
    for (let i = 0; i < 5; i++) { await h.redo(); same(); }
  });

  it('an undo step and the Undo History list know the steps after the commit of a save and a load', async () => {
    await paint(h, picture(2, 300, 200));
    await h.saveBegin([]);
    expect((await h.history())).toEqual({ at: 2, steps: [{ label: 'Start layers', by: 'user' }, { label: 'Paint', by: 'user' }] });
    await h.undo();
    expect((await h.history())!.at).toBe(1);
    await h.redo();
    expect(await h.history()).toEqual({ at: 2, steps: [{ label: 'Start layers', by: 'user' }, { label: 'Paint', by: 'user' }] });
    expect(h.undoLabel).toBe('Paint');
  });

  it('an unsaved image is sent once', async () => {
    // Keep look makes a new source image the worker holds unsaved, and keeps what the slot held before it beside that.
    const p = plated(64);
    ({ host: h } = await doc.open(p.bytes, p.text));
    await settle();
    doc.server.sent.length = 0;
    const part = h.design.parts.at(-1)!.id;
    await h.edit('Unwrap', [api.unwrap([{ part }])]);
    const images = entryOf(h).unsaved!;
    expect(Object.keys(images)).toHaveLength(2);
    expect(steps()[0]!.images).toEqual(images);
    expect(JSON.stringify(steps()[0]!.sections)).not.toContain('"unsaved"');
    for (const name of ['A', 'B']) await h.edit('Rename', [api.renameTexture(entryOf(h).textures.at(-1)!.id, name)]);
    await settle();
    expect(steps().slice(1).every((s) => Object.keys(s.images).length === 0)).toBe(true);
    expect(entryOf(h).unsaved).toEqual(images);
    // Undone, it goes; redone, it comes back.
    for (let i = 0; i < 3; i++) await h.undo();
    expect(steps().at(-1)!.images).toEqual(Object.fromEntries(Object.keys(images).map((f) => [f, null])));
    expect(h.companion.surface?.unsaved).toBeUndefined();
    for (let i = 0; i < 3; i++) await h.redo();
    expect(entryOf(h).unsaved).toEqual(images);
  });

  it('a page that missed a step reads its pixels again with the design', async () => {
    await paint(h, picture(2, 300, 200));
    // A step the page never got: the next one's number is off by one.
    const real = doc.server.raw as unknown as { seq: number };
    real.seq += 1;
    await paint(h, picture(5, 300, 200));
    await settle();
    expect(entryOf(h).pixels).toEqual(worker().companion.surface!.pixels);
    await paint(h, picture(6, 300, 200));
    expect(entryOf(h).pixels).toEqual(worker().companion.surface!.pixels);
  });

  it('the recovery snapshot holds only the layers the disk lacks, and main can ask which those are', async () => {
    await h.saveBegin([]).then((s) => h.saveDone({ save: s.save, moved: false, renamed: {}, written: {}, sources: {}, libraryPaths: {}, layers: Object.fromEntries(s.layers.map((l) => [l.file, { file: l.file, sha256: '1'.repeat(64) }])) }));
    await paint(h, picture(2, 300, 200));
    const snap = await new Promise<{ companionText?: string | null }>((r) => doc.server.snapshot(r));
    const kept = (JSON.parse(snap.companionText!) as { surface: { unsavedLayers: Record<string, unknown> } }).surface.unsavedLayers;
    expect(Object.keys(kept)).toEqual([layersOf(h)[1]!.file]);
    expect(await doc.server.layerStates()).toEqual([
      { file: layersOf(h)[0]!.file, sha256: '1'.repeat(64), loaded: true, changed: false }, { file: layersOf(h)[1]!.file, sha256: '1'.repeat(64), loaded: true, changed: true },
    ]);
  });
});
