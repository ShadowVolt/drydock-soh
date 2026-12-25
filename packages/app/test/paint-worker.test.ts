// SPDX-License-Identifier: MIT
// What the document worker does for the Surface tab's layers (Surface C Task 18B), over a real WindowDoc: it gives Start
// Layers the game's own picture, says which sheets drawn by where the faces lie are behind their layers, and lays out
// their masks and gradients, so the page never does.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import type { DocEvent } from '../src/shared/doc-protocol';
import { loopDoc, settle } from './helpers/loop-host';
import { picture, plated } from './helpers/paint';

const gradient = { kind: 'linear' as const, from: [0, 0, 0] as const, to: [3, 0, 0] as const, colors: [{ rgba: [255, 0, 0, 255] as const }, { rgba: [0, 0, 255, 255] as const }] as const };

describe('Start Layers on one of the game\'s own textures', () => {
  it('works on every row of a new design but the hull material: the worker brings the picture', async () => {
    const doc = loopDoc();
    const { host: h } = await doc.open(api.saveDesign(api.newDesign('spacecraft', 'New')), null);
    const rows = api.surfaceOf(h.design, h.companion).textures;
    expect(rows).toHaveLength(15);
    expect(h.companion.surface).toBeUndefined();
    for (const t of rows) {
      // As the page sends it: with the pictures it read from the textures folder, of which there are none.
      const run = h.edit('Start', [api.startStack(t.id, { sources: {} })]);
      if (t.place!.slot === 1) {
        await expect(run).rejects.toThrow(/hull material/);
        continue;
      }
      const change = await run;
      expect(change!.notes!.join(' '), t.name).toMatch(/one of the game's own textures/);
      expect(h.companion.surface!.textures.find((x) => x.id === t.id)!.source, t.name).toHaveProperty('stack');
    }
    await settle();
  });
});

describe('stacks drawn by where the faces lie', () => {
  const layered = async () => {
    const doc = loopDoc();
    const p = plated(300, 200);
    const { host: h } = await doc.open(p.bytes, p.text);
    const id = h.companion.surface!.textures.find((t) => 'file' in t.source || t.place?.slot === 2)!.id;
    await h.edit('Start', [api.startStack(id)]);
    await h.edit('Gradient', [api.addLayer(id, { kind: 'fill', fill: gradient as never })]);
    return { doc, h, id };
  };

  it('are due until a commit, as core says in the worker, and not due when their layers can\'t be read', async () => {
    const { h, id } = await layered();
    expect(await h.paintDue([id])).toEqual({ ok: true, due: [id] });
    await h.edit('Commit', [api.commitTextures()]);
    expect(await h.paintDue([id, 'nope'])).toEqual({ ok: true, due: [] });
  });

  it('are laid out in the worker, the buffers handed over, and not sent again while nothing moved', async () => {
    const { doc, h, id } = await layered();
    const a = await h.laidLayers(id, null);
    if (!a.ok || !a.laid?.layers) throw new Error('not laid');
    const want = api.laidLayers(h.design, h.companion, id)!;
    expect(a.laid.key).toBe(want.key);
    expect(a.laid.layers).toEqual(want.layers);
    const gave = doc.server.sent.filter((e): e is Extract<DocEvent, { type: 'layersLaid' }> => e.type === 'layersLaid');
    expect(api.sharedBufferViews(gave)).toEqual([]);
    // The worker keeps its own: it can commit and answer again after handing the first over.
    expect(await h.laidLayers(id, a.laid.key)).toEqual({ ok: true, laid: { key: a.laid.key, layers: null } });
    expect(await h.laidLayers(id, null)).toEqual(a);
    expect(await h.laidLayers('nope', null)).toEqual({ ok: true, laid: null });
  });

  // Masks of 640 x 640 texels take several slices each, and the faces' texels are another thing on each texture and size.
  it('masks by shape asked for at the same time are all worked out, and a newer question for the same texture ends the older', async () => {
    const doc = loopDoc();
    const p = plated(640, 640);
    const { host: h } = await doc.open(p.bytes, p.text);
    const rules = (within: number) => ({ rules: [{ kind: 'outer-edge', within }] }) as never;
    const first = h.companion.surface!.textures.find((t) => 'file' in t.source)!.id;
    await h.edit('Part', [api.addPartOfType('Mesh', { faces: api.box([10, 0, 0], [16, 5, 4]) })]);
    const part = h.design.parts.at(-1)!.id;
    await h.edit('Texture', [api.applyTexture([{ part }] as never, { png: picture(2, 640, 640), file: 'textures/other.png', name: 'Other' } as never)]);
    const second = h.companion.surface!.textures.find((t) => t.name === 'Other')!.id;
    const layers: string[] = [];
    for (const id of [first, second]) {
      await h.edit('Start', [api.startStack(id)]);
      const { stack } = h.companion.surface!.textures.find((t) => t.id === id)!.source as { stack: string };
      const layer = h.companion.surface!.stacks![stack]!.layers[0]!.id;
      layers.push(layer);
      await h.edit('Mask', [api.setLayer(id, layer, { mask: rules(0.5) })]);
    }
    const choosing = (within: number) => h.laidLayers(first, null, { layer: layers[0]!, mask: rules(within) });
    const [due, a, b, old, now] = await Promise.all([h.paintDue([first, second]), h.laidLayers(first, null), h.laidLayers(second, null), choosing(0.7), choosing(0.9)]);
    expect(due.ok && a.ok && b.ok && now.ok).toBe(true);
    expect(old).toEqual({ ok: false, stale: true });
    for (const [id, got] of [[first, a], [second, b]] as const) expect(got).toEqual({ ok: true, laid: api.laidLayers(h.design, h.companion, id) });
  });

  it('a question about a design that moved on is stale', async () => {
    const { h, id } = await layered();
    const asked = [h.edit('Name', [api.renameTexture(id, 'Nose')]), h.paintDue([id]), h.laidLayers(id, null)] as const;
    await asked[0];
    expect(await asked[1]).toEqual({ ok: false, stale: true });
    expect(await asked[2]).toEqual({ ok: false, stale: true });
    h.dispose();
    expect(await h.paintDue([id])).toEqual({ ok: false, stale: true });
  });
});
