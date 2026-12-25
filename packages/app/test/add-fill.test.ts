// SPDX-License-Identifier: MIT
// Add Fill and a fill layer's own controls: a color or a gradient, set by hand on a real document, each choice one step.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { imageOn, stackImage } from '../../../tools/test/designs';
import { TEXT } from '../src/shared/text';
import { LayersPanel, type LayersDeps } from '../src/renderer/surface/paint/layers-panel';
import { fitted, gradientToward, type Gradient } from '../src/renderer/surface/paint/fill-rules';
import { grouped } from '../src/renderer/status-budget';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { layeredDoc, manyLayered, stackOfDoc, type LayeredDoc } from './helpers/layers-harness';

vi.mock('../src/renderer/icons', () => ({ icon: () => new FakeEl('svg') }));

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => (dom = installFakeDom()));
afterEach(() => dom.restore());

const t = TEXT.surface.layers;

function panelOf(d: LayeredDoc, texture = 'tex-3') {
  const said: string[] = [], previews: unknown[] = [];
  const deps: LayersDeps = {
    host: () => d.host, chosen: () => texture, status: (x) => void said.push(x),
    commit: async (label, edits) => {
      await d.host.edit(label, edits);
      return true;
    },
    ask: async () => 0, pick: async () => ({ ok: false, reason: 'cancelled' }), sources: async () => ({}),
    mode: () => 'source', due: () => new Set(), outside: { list: () => [], answer: async () => null },
    preview: (p) => void previews.push(p),
  };
  const panel = new LayersPanel(deps, new FakeEl('div') as never);
  d.host.onChange(() => panel.refresh());
  const root = panel.element as unknown as FakeEl;
  const at = (key: string): FakeEl | null => root.querySelector(`[data-key="${key}"]`);
  /** Sets control `key` as a hand does, and waits for the step. */
  const set = async (key: string, value: string): Promise<void> => {
    const c = at(key)!;
    c.value = value;
    if (c.tagName === 'input') c.fire('input');
    c.fire('change');
    await panel.settled();
  };
  const fill = (): api.PaintLayer['fill'] => stackOfDoc(d.host).layers.find((l) => l.kind === 'fill')?.fill;
  return { panel, root, at, set, fill, said, previews };
}
const saved = (d: LayeredDoc): string => Buffer.from(api.saveDesign(d.host.design)).toString('base64') + api.writeCompanion(d.host.companion);

describe('Add Fill', () => {
  it('adds one gray layer above the picked one, picks it and shows its color; undo gives back the same ship', async () => {
    const d = layeredDoc(), was = saved(d), p = panelOf(d);
    expect(p.root.querySelector('.ly-fill')!.hidden).toBe(true);
    expect(await p.panel.run('addFill')).toBe(true);
    expect(d.host.steps).toEqual([t.steps.addFill]);
    expect(stackOfDoc(d.host).layers.map((l) => l.kind)).toEqual(['image', 'paint', 'fill']);
    expect(stackOfDoc(d.host).layers.find((l) => l.id === p.panel.pickedId)!.kind).toBe('fill');
    expect(p.root.querySelector('.ly-fill')!.hidden).toBe(false);
    expect(p.at('fill-color')!.value).toBe('#808080');
    await d.host.undo();
    expect(saved(d)).toBe(was);
    expect(p.root.querySelector('.ly-fill')!.hidden).toBe(true);
  });

  it('a color shows while its picker is open and is one step when it lets go; closed with no choice, it goes back', async () => {
    const d = layeredDoc(), p = panelOf(d);
    await p.panel.run('addFill');
    const c = p.at('fill-color')!;
    for (const v of ['#ff0000', '#aa3300']) {
      c.value = v;
      c.fire('input');
    }
    expect(p.at('fill-color')).toBe(c);
    expect(p.previews.at(-1)).toMatchObject({ patch: { fill: { rgba: [170, 51, 0, 255] } } });
    expect(d.host.steps).toHaveLength(1);
    c.fire('change');
    await p.panel.settled();
    await vi.waitFor(() => expect(p.previews.at(-1)).toBeNull());
    expect(d.host.steps).toEqual([t.steps.addFill, t.steps.fill('Fill')]);
    expect(p.fill()).toEqual({ rgba: [170, 51, 0, 255] });
    const again = p.at('fill-color')!;
    again.value = '#00ff00';
    again.fire('input');
    again.fire('cancel');
    expect(p.previews.at(-1)).toBeNull();
    expect(d.host.steps).toHaveLength(2);
  });

  it('takes a design color by its name', async () => {
    const d = layeredDoc();
    await d.host.edit('Color', [api.setDesignColors({ Rust: [150, 70, 30] })]);
    const p = panelOf(d);
    await p.panel.run('addFill');
    p.root.querySelector('.sw')!.click();
    await p.panel.settled();
    expect(p.fill()).toEqual({ name: 'Rust' });
  });

  it('becomes a gradient over the faces with the texture, turns, changes a color, and goes back to one color', async () => {
    // Two quads flat in z, x 0 to 3 and y 0 to 1.
    const d = layeredDoc(), p = panelOf(d);
    await p.panel.run('addFill');
    await p.set('fill-color', '#c86432');
    await p.set('fill-kind', 'linear');
    // Flat, so it can't run up: it runs to the bow.
    expect(p.fill()).toEqual({ kind: 'linear', from: [1.5, 0, 0], to: [1.5, 1, 0], colors: [{ rgba: [200, 100, 50, 255] }, { rgba: [100, 50, 25, 255] }] });
    expect(p.at('fill-toward')!.value).toBe('fore');
    await p.set('fill-toward', 'port');
    expect(p.fill()).toMatchObject({ from: [3, 0.5, 0], to: [0, 0.5, 0] });
    await p.set('fill-color-2', '#0000ff');
    const g = p.fill() as Gradient;
    expect(g.colors).toEqual([{ rgba: [200, 100, 50, 255] }, { rgba: [0, 0, 255, 255] }]);
    // What the ship shows: more blue on the quad to port, more of the first color to starboard.
    const img = stackImage(d.host.design, d.host.companion), px = (x: number) => [...img.data.subarray((100 * 300 + x) * 4, (100 * 300 + x) * 4 + 3)];
    expect(px(30)[2]).toBeGreaterThan(200);
    expect(px(270)[0]).toBeGreaterThan(150);
    // Up again: there is no way to go, so it says so and nothing changes.
    const steps = d.host.steps.length;
    await p.set('fill-toward', 'up');
    expect(p.said.at(-1)).toBe(t.fill.flat);
    expect(p.at('fill-toward')!.value).toBe('port');
    expect(d.host.steps).toHaveLength(steps);
    await p.set('fill-kind', 'radial');
    expect(p.fill()).toMatchObject({ kind: 'radial', from: [1.5, 0.5, 0], to: [3.081, 0.5, 0], colors: g.colors });
    await p.set('fill-kind', 'color');
    expect(p.fill()).toEqual({ rgba: [200, 100, 50, 255] });
  });

  it('a gradient that lies along no axis keeps its way when it is fitted', () => {
    const d = layeredDoc(), way = Math.SQRT1_2;
    const g: Gradient = { kind: 'linear', from: [0, 0, 0], to: [1, 1, 0], colors: [{ rgba: [0, 0, 0, 255] }, { rgba: [9, 9, 9, 255] }] };
    expect(gradientToward(g)).toBe('other');
    const to = fitted(d.host, 'tex-3', g) as Gradient, run = to.to.map((v, k) => v - to.from[k]!);
    expect(run[0]! / Math.hypot(...run)).toBeCloseTo(way, 3);
    expect(Math.hypot(...run)).toBeCloseTo(4 * way, 2);
  });

  it('no face shows the texture: a gradient says so and the fill stays one color', async () => {
    const d = layeredDoc();
    await d.host.edit('Off', [api.setFaceAttributes(d.host.design.parts.at(-1)!.id, 'all', { texIndex: 0 })]);
    const p = panelOf(d);
    await p.panel.run('addFill');
    await p.set('fill-kind', 'linear');
    expect(p.said.at(-1)).toBe(t.fill.noFaces);
    expect(p.at('fill-kind')!.value).toBe('color');
    expect(p.fill()).toEqual({ rgba: [128, 128, 128, 255] });
  });

  it('with the first mask the form offers, the sheet is worn at its edges and keeps its middle; saved and opened, it is the same', async () => {
    // One 8 ft side of a box, 40 px.
    const d = manyLayered(1), before = imageOn(d.host.design, 2), p = panelOf(d, 'tex-1');
    const layers = () => d.host.companion.surface!.stacks![Object.keys(d.host.companion.surface!.stacks!)[0]!]!.layers;
    await p.panel.run('addFill');
    await p.set('fill-color', '#ff00ff');
    p.root.querySelector('.ly-mask')!.click();
    const form = p.root.querySelector('.ly-mask-form')!;
    const reach = form.querySelectorAll('input').find((i) => i.getAttribute('aria-label') === t.mask.reach.label)!;
    reach.value = '2';
    reach.fire('input');
    form.all().find((b) => b.tagName === 'button' && b.textContent === t.mask.apply)!.click();
    await p.panel.settled();
    expect(d.host.steps.slice(-3)).toEqual([t.steps.addFill, t.steps.fill('Fill'), t.steps.mask('Fill')]);
    await d.host.edit('Commit', [api.commitTextures()]);
    const after = imageOn(d.host.design, 2), same = (x: number, y: number) => [0, 1, 2].every((k) => before.data[(y * 40 + x) * 4 + k] === after.data[(y * 40 + x) * 4 + k]);
    expect(same(20, 20)).toBe(true);
    let worn = 0;
    for (let i = 0; i < 40; i++) worn += Number(!same(i, 0)) + Number(!same(i, 39)) + Number(!same(0, i)) + Number(!same(39, i));
    expect(worn).toBeGreaterThan(80);
    const back = api.readCompanion(api.writeCompanion(d.host.companion)).companion.surface!;
    expect(Object.values(back.stacks!)[0]!.layers.at(-1)).toEqual(layers().at(-1));
    expect(imageOn(api.loadDesign(api.saveDesign(d.host.design)), 2).data).toEqual(after.data);
  });

  it('a gradient leaves an indexed sheet indexed, and says beforehand what a sheet of two colors grows to', async () => {
    const d = layeredDoc(), p = panelOf(d), slot = (x: LayeredDoc) => api.paletteReport(x.host.design, x.host.companion).slots.find((s) => s.slot === 2)!;
    await p.panel.run('addFill');
    await p.set('fill-kind', 'linear');
    expect(p.said).toEqual([]);
    const was = slot(d);
    await d.host.edit('Commit', [api.commitTextures()]);
    expect(slot(d)).toMatchObject({ depth: 8, bytes: was.bytes });

    const two = layeredDoc();
    await two.host.edit('Black', [api.addLayer('tex-3', { kind: 'fill', fill: { rgba: [0, 0, 0, 255] } }), api.commitTextures()]);
    const q = panelOf(two), small = slot(two);
    expect(small.depth).toBe(1);
    await q.panel.run('addFill');
    await q.set('fill-kind', 'linear');
    await two.host.edit('Commit', [api.commitTextures()]);
    const large = slot(two);
    expect(large.depth).toBe(8);
    expect(q.said.at(-1)).toBe(t.fill.grows('Panel', grouped(small.bytes), grouped(large.bytes)));
  });
});
