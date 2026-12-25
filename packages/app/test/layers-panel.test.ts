// SPDX-License-Identifier: MIT
// The Layers list (Surface C Task 18B): the layers of the picked texture, top first, and each action one undo step through
// core, on a real document. The page is the small stand-in the other panel tests use.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Image } from '../../../tools/test/image';
import { TEXT } from '../src/shared/text';
import { LayersPanel, type LayersDeps } from '../src/renderer/surface/paint/layers-panel';
import { dropPlace, layerChoices, pickedLayer } from '../src/renderer/surface/paint/layer-rules';
import { ThumbCache, thumbSize } from '../src/renderer/surface/paint/layer-thumb';
import type { ImageTools, Rgba } from '../src/renderer/surface/paint/layer-image';
import { outsideWords, type OutsideEdit } from '../src/renderer/outside-edits';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { entryOfDoc, layeredDoc, pictureBytes, stackOfDoc, type LayeredDoc } from './helpers/layers-harness';

vi.mock('../src/renderer/icons', () => ({
  icon: (name: string) => Object.assign(new FakeEl('svg'), { dataset: { icon: name } }),
}));

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => (dom = installFakeDom()));
afterEach(() => dom.restore());

/** The page's picture tools as plain data: no canvas, so a picture is its RGBA. */
const tools = (png: Record<string, Rgba>): ImageTools => ({
  decode: async (bytes) => png[bytes.length]!,
  scale: async (p, w, h) => ({ w, h, px: new Uint8Array(w * h * 4).fill(7) }),
  encode: async (p) => Uint8Array.from([1, 2, 3, p.w & 255, p.h & 255]),
});

function panelOf(d: LayeredDoc, o: Omit<Partial<LayersDeps>, 'chosen'> & { chosen?: string | null } = {}) {
  const { chosen, ...rest } = o;
  const status: [string, string | undefined][] = [];
  const previews: unknown[] = [];
  const asked: string[] = [];
  const deps: LayersDeps = {
    host: () => d.host,
    status: (t, k) => void status.push([t, k]),
    commit: async (label, edits) => {
      try {
        await d.host.edit(label, edits);
        return true;
      } catch (e) {
        status.push([e instanceof Error ? e.message : String(e), 'problem']);
        return false;
      }
    },
    ask: async (m) => (asked.push(m), 0),
    pick: async () => ({ ok: false, reason: 'cancelled' }),
    sources: async () => ({}),
    mode: () => 'source',
    due: () => new Set(),
    outside: { list: () => [], answer: async () => null },
    preview: (p) => void previews.push(p),
    ...rest,
    chosen: () => (chosen === undefined ? 'tex-3' : chosen),
  };
  const parent = new FakeEl('div');
  const panel = new LayersPanel(deps, parent as never);
  d.host.onChange(() => panel.refresh());
  const rows = (): FakeEl[] => (panel.element as unknown as FakeEl).querySelectorAll('.ly-row');
  const names = (): string[] => rows().map((r) => r.querySelector('.ly-name')!.textContent);
  const button = (action: string): FakeEl => (panel.element as unknown as FakeEl).querySelector(`[data-action="${action}"]`)!;
  const one = (q: string): FakeEl => (panel.element as unknown as FakeEl).querySelector(q)!;
  return { panel, status, previews, asked, rows, names, button, one, parent };
}

describe('the Layers list', () => {
  it('shows the picked texture\'s layers, top first, with the picked one\'s opacity and blend above the list', () => {
    const d = layeredDoc();
    const p = panelOf(d);
    expect(p.names()).toEqual(['Paint', 'Panel']);
    const top = p.rows()[0]!;
    expect(top.querySelector('.ly-eye')!.getAttribute('aria-pressed')).toBe('true');
    expect(p.one('.ly-opacity').value).toBe('100');
    expect(p.one('.ly-figure').value).toBe('100%');
    expect(p.one('.ly-blend').value).toBe('normal');
    expect(top.classList.contains('on')).toBe(true);
    // The size is said once, in the head.
    expect((p.panel.element as unknown as FakeEl).querySelector('.ly-size')!.textContent).toBe(TEXT.surface.layers.panel.size(300, 200));
  });

  it('says what to do with nothing picked, and offers Start Layers on a texture that has none', async () => {
    const d = layeredDoc({ plain: true });
    const none = panelOf(d, { chosen: null });
    expect((none.panel.element as unknown as FakeEl).querySelector('.ly-empty')!.textContent).toBe(TEXT.surface.layers.panel.none);
    const p = panelOf(d);
    const start = p.button('start');
    expect(start.hidden).toBe(false);
    expect(p.rows()).toHaveLength(0);
    expect(p.one('.ly-tools').hidden).toBe(true);
    await p.panel.startLayers();
    expect(d.host.steps).toEqual([TEXT.surface.layers.steps.start('Panel')]);
    expect(p.names()).toEqual(['Paint', 'Panel']);
    expect(start.hidden).toBe(true);
    expect(p.one('.ly-tools').hidden).toBe(false);
  });

  it('draws again without moving a row that is where it was', async () => {
    const d = layeredDoc();
    const p = panelOf(d);
    const list = (p.panel.element as unknown as FakeEl).querySelector('.ly-list')!;
    let moves = 0;
    const insert = list.insertBefore.bind(list);
    list.insertBefore = (...c) => (moves++, insert(...c));
    p.panel.refresh();
    p.panel.refresh();
    expect(moves).toBe(0);
    await p.panel.run('add');
    expect(moves).toBe(1);
    p.panel.refresh();
    expect(moves).toBe(1);
  });

  it('the eye hides and shows a layer, each one step that undo takes back', async () => {
    const d = layeredDoc();
    const p = panelOf(d);
    const eye = p.rows()[0]!.querySelector('.ly-eye')!;
    eye.click();
    await vi.waitFor(() => expect(d.host.steps).toHaveLength(1));
    expect(d.host.steps[0]).toBe(TEXT.surface.layers.steps.hide('Paint'));
    expect(stackOfDoc(d.host).layers[1]!.visible).toBe(false);
    expect(p.rows()[0]!.classList.contains('hidden')).toBe(true);
    await d.host.undo();
    expect(stackOfDoc(d.host).layers[1]!.visible).toBe(true);
    expect(p.rows()[0]!.classList.contains('hidden')).toBe(false);
  });

  it("picks a text layer by a click on its row, and opens its form by the row's own button alone", async () => {
    const d = layeredDoc();
    await d.host.edit('Text', [api.addLayer('tex-3', { kind: 'text', text: { text: 'NCC' } } as never)]);
    const text = stackOfDoc(d.host).layers.find((l) => l.text)!;
    const opened: string[] = [];
    const p = panelOf(d, { openRecipe: (texture, layer) => void opened.push(`${texture} ${layer}`) });
    const row = p.rows().find((r) => r.dataset.layer === text.id)!;
    row.click();
    expect(p.panel.pickedId).toBe(text.id);
    expect(opened).toEqual([]);
    row.querySelector('.ly-edit')!.click();
    expect(opened).toEqual([`tex-3 ${text.id}`]);
    // A painted layer has no form.
    expect(p.rows().at(-1)!.querySelector('.ly-edit')!.hidden).toBe(true);
  });

  it('renames on a double click: Enter keeps the name, Esc leaves the old one, each one step', async () => {
    const d = layeredDoc();
    const p = panelOf(d);
    p.rows()[0]!.querySelector('.ly-name')!.fire('dblclick');
    let box = p.rows()[0]!.querySelector('input.rename')!;
    expect(box.value).toBe('Paint');
    box.value = 'Scratches';
    box.fire('keydown', { code: 'Enter' });
    await vi.waitFor(() => expect(d.host.steps).toHaveLength(1));
    expect(stackOfDoc(d.host).layers[1]!.name).toBe('Scratches');
    expect(p.names()[0]).toBe('Scratches');
    p.rows()[0]!.querySelector('.ly-name')!.fire('dblclick');
    box = p.rows()[0]!.querySelector('input.rename')!;
    box.value = 'Other';
    box.fire('keydown', { code: 'Escape' });
    expect(d.host.steps).toHaveLength(1);
    expect(p.rows()[0]!.querySelector('input.rename')).toBeNull();
    expect(p.names()[0]).toBe('Scratches');
  });

  it('opacity previews while it is dragged and makes one step at release; Esc drops it', async () => {
    const d = layeredDoc();
    const p = panelOf(d);
    const slider = (): FakeEl => p.one('.ly-opacity');
    const figure = (): string => p.one('.ly-figure').value;
    slider().fire('pointerdown');
    for (const v of ['80', '60', '40']) {
      slider().value = v;
      slider().fire('input');
    }
    expect(p.previews).toEqual([80, 60, 40].map((v) => ({ texture: 'tex-3', layer: 'layer-2', patch: { opacity: v / 100 } })));
    expect(d.host.steps).toHaveLength(0);
    expect(figure()).toBe('40%');
    // The list drawn again while the thumb is down (the preview tells the header and the list) leaves the slider where it is.
    p.panel.refresh();
    expect(slider().value).toBe('40');
    expect(figure()).toBe('40%');
    slider().fire('change');
    await vi.waitFor(() => expect(d.host.steps).toHaveLength(1));
    expect(d.host.steps[0]).toBe(TEXT.surface.layers.steps.opacity('Paint'));
    expect(stackOfDoc(d.host).layers[1]!.opacity).toBe(0.4);
    await vi.waitFor(() => expect(p.previews.at(-1)).toBeNull());
    // Another drag, dropped with Esc: no step, the slider goes back, the preview ends.
    slider().fire('pointerdown');
    slider().value = '10';
    slider().fire('input');
    slider().fire('keydown', { code: 'Escape' });
    expect(slider().value).toBe('40');
    expect(p.previews.at(-1)).toBeNull();
    slider().fire('change');
    expect(d.host.steps).toHaveLength(1);
    expect(stackOfDoc(d.host).layers[1]!.opacity).toBe(0.4);
  });

  it('the blend changes in one step', async () => {
    const d = layeredDoc();
    const p = panelOf(d);
    const sel = p.one('.ly-blend');
    sel.value = 'multiply';
    sel.fire('change');
    await vi.waitFor(() => expect(d.host.steps).toHaveLength(1));
    expect(stackOfDoc(d.host).layers[1]!.blend).toBe('multiply');
  });

  it('adds, duplicates, deletes and moves a layer, each one step, and says why a button is gray', async () => {
    const d = layeredDoc();
    const p = panelOf(d);
    // The top layer can't go up, and the buttons say why.
    expect(p.button('up').disabled).toBe(true);
    expect(p.button('up').title).toBe(TEXT.surface.layers.why.alreadyTop);
    await p.panel.run('add');
    expect(d.host.steps).toEqual([TEXT.surface.layers.steps.add]);
    expect(stackOfDoc(d.host).layers.map((l) => l.name)).toEqual(['Panel', 'Paint', 'Paint 2']);
    // Duplicate the bottom layer: a copy just above it, with its pixels.
    p.rows()[2]!.fire('click');
    await p.panel.run('duplicate');
    const names = stackOfDoc(d.host).layers.map((l) => l.name);
    expect(names).toEqual(['Panel', 'Panel copy', 'Paint', 'Paint 2']);
    const e = entryOfDoc(d.host);
    const [a, b] = stackOfDoc(d.host).layers;
    expect(api.layerPng(e.pixels![b!.file!] as never)).toEqual(api.layerPng(e.pixels![a!.file!] as never));
    expect(d.host.steps).toHaveLength(2);
    // Move the picked copy up, then delete it.
    p.rows()[2]!.fire('click');
    await p.panel.run('up');
    expect(stackOfDoc(d.host).layers.map((l) => l.name)).toEqual(['Panel', 'Paint', 'Panel copy', 'Paint 2']);
    await p.panel.run('delete');
    expect(stackOfDoc(d.host).layers.map((l) => l.name)).toEqual(['Panel', 'Paint', 'Paint 2']);
    expect(d.host.steps).toHaveLength(4);
    // Undo takes each back one at a time.
    await d.host.undo();
    expect(stackOfDoc(d.host).layers).toHaveLength(4);
  });

  it('a copy keeps the layer\'s settings and is one step, also for a paint layer with pixels', async () => {
    const d = layeredDoc();
    const paint = stackOfDoc(d.host).layers[1]!;
    const img = Image.fromPng(pictureBytes(300, 200, 9));
    await d.host.edit('Mark', [api.setLayerImage('tex-3', paint.id, img.toPng()), api.setLayer('tex-3', paint.id, { opacity: 0.5, blend: 'multiply', visible: false })]);
    const p = panelOf(d);
    await p.panel.run('duplicate');
    expect(p.status).toEqual([]);
    const layers = stackOfDoc(d.host).layers;
    expect(layers.map((l) => l.name)).toEqual(['Panel', 'Paint', 'Paint copy']);
    expect(layers[2]).toMatchObject({ kind: 'paint', opacity: 0.5, blend: 'multiply', visible: false });
    const e = entryOfDoc(d.host);
    expect(api.layerPng(e.pixels![layers[2]!.file!] as never)).toEqual(api.layerPng(e.pixels![paint.file!] as never));
    expect(d.host.steps.at(-1)).toBe(TEXT.surface.layers.steps.duplicate('Paint'));
    expect(d.host.steps).toHaveLength(2);
  });

  it('a texture keeps at least one layer', async () => {
    const d = layeredDoc();
    const p = panelOf(d);
    await p.panel.run('delete');
    expect(stackOfDoc(d.host).layers).toHaveLength(1);
    expect(p.button('delete').disabled).toBe(true);
    expect(p.button('delete').title).toBe(TEXT.surface.layers.why.lastLayer);
    expect(await p.panel.run('delete')).toBe(false);
    expect(d.host.steps).toHaveLength(1);
  });

  it('dragging a layer onto a row moves it in one step, and onto its own place changes nothing', async () => {
    const d = layeredDoc();
    await d.host.edit('Add', [api.addLayer('tex-3', { kind: 'paint', name: 'Top' })]);
    const [bottom, , top] = stackOfDoc(d.host).layers;
    const p = panelOf(d);
    expect(p.names()).toEqual(['Top', 'Paint', 'Panel']);
    // The bottom layer onto the upper half of the top row: it is the top one now.
    expect(await p.panel.dropLayer(bottom!.id, top!.id, true)).toBe(true);
    expect(stackOfDoc(d.host).layers.map((l) => l.name)).toEqual(['Paint', 'Top', 'Panel']);
    expect(d.host.steps.at(-1)).toBe(TEXT.surface.layers.steps.move('Panel'));
    // Dropped where it already is: no step.
    const was = d.host.steps.length;
    expect(await p.panel.dropLayer(bottom!.id, top!.id, true)).toBe(false);
    expect(d.host.steps).toHaveLength(was);
    // Through the rows' own drag events too.
    const rows = p.rows();
    rows[2]!.fire('dragstart', { dataTransfer: { setData: () => undefined } });
    rows[0]!.fire('dragover', { clientY: 10, dataTransfer: {} });
    expect(rows[0]!.classList.contains('drop-above')).toBe(true);
    rows[0]!.fire('dragend');
    expect(rows[0]!.classList.contains('drop-above')).toBe(false);
  });

  it('where a dragged layer lands, counted from the bottom', () => {
    // Three layers, 0 to 2. From the bottom (0) onto the top (2): above it, 2; below it, 1.
    expect(dropPlace(0, 2, true)).toBe(2);
    expect(dropPlace(0, 2, false)).toBe(1);
    // From the top (2) onto the bottom (0): above it, 1; below it, 0.
    expect(dropPlace(2, 0, true)).toBe(1);
    expect(dropPlace(2, 0, false)).toBe(0);
    // Onto the layer above or below itself, on the side that keeps it there.
    expect(dropPlace(1, 2, false)).toBeNull();
    expect(dropPlace(1, 0, true)).toBeNull();
    expect(dropPlace(1, 1, true)).toBeNull();
  });

  it('which layer is picked and which actions are open', () => {
    const d = layeredDoc();
    const s = stackOfDoc(d.host);
    expect(pickedLayer(s, 'nope')).toBe('layer-2');
    expect(pickedLayer(s, 'layer-1')).toBe('layer-1');
    const open = (id: string) => Object.fromEntries(layerChoices(s, id).map((c) => [c.action, c.enabled]));
    expect(open('layer-2')).toMatchObject({ up: false, down: true, delete: true, duplicate: true });
    expect(open('layer-1')).toMatchObject({ up: true, down: false });
  });

  /** `d` with the pixels of the layers `which` names gone, as for files that are missing or past what Drydock loads. */
  const without = (d: LayeredDoc, which: (l: api.PaintLayer) => boolean): LayeredDoc => {
    const e = entryOfDoc(d.host);
    const gone = new Set(stackOfDoc(d.host).layers.filter(which).map((l) => l.file));
    d.doc.loadPixels({}, {});
    const pixels = Object.fromEntries(Object.entries(e.pixels!).filter(([f]) => !gone.has(f)));
    return { ...d, host: { ...d.host, design: d.host.design, companion: { ...d.host.companion, surface: { ...e, pixels } } as never } };
  };

  it('a missing picture is said by its layer, and locks nothing but copying that layer', () => {
    const d = layeredDoc();
    const [base, paint] = stackOfDoc(d.host).layers;
    const p = panelOf(without(d, (l) => l.id === paint!.id));
    const note = (p.panel.element as unknown as FakeEl).querySelector('.ly-note')!;
    expect(note.hidden).toBe(false);
    expect(note.textContent).toBe(TEXT.surface.layers.why.notLoaded([paint!.name], true));
    // Picked: the layer at fault.
    for (const a of ['add', 'addImage', 'delete'] as const) expect(p.panel.available(a), a).toBe(true);
    expect(p.panel.available('duplicate')).toBe(TEXT.surface.layers.why.copyNotLoaded);
    for (const c of ['.ly-opacity', '.ly-figure', '.ly-blend', '.ly-eye']) expect(p.one(c).disabled, c).toBe(false);
    // The menu of the other layer: every action it has anyway.
    const q = panelOf(without(d, (l) => l.id === paint!.id));
    q.rows()[1]!.click();
    expect(q.panel.pickedId).toBe(base!.id);
    expect(q.panel.available('duplicate')).toBe(true);
    // Its file is there by name, and no save is needed to give it one.
    expect(q.rows()[0]!.title).toContain(paint!.file!);
    expect(q.rows()[0]!.title).not.toContain(TEXT.surface.layers.panel.fileNone);
  });

  it('a missing picture on a hidden layer keeps nothing from showing, as core draws the rest', async () => {
    const d = layeredDoc();
    const paint = stackOfDoc(d.host).layers[1]!;
    await d.host.edit('Hide', [api.setLayer('tex-3', paint.id, { visible: false })]);
    const lost = without(d, (l) => l.id === paint.id);
    const p = panelOf(lost);
    expect((p.panel.element as unknown as FakeEl).querySelector('.ly-note')!.hidden).toBe(true);
    expect(api.stackDrawer(lost.host.design, lost.host.companion, 'tex-3').ok).toBe(true);
  });

  it('deleting the layer whose picture is missing shows the others again', async () => {
    const d = layeredDoc();
    const paint = stackOfDoc(d.host).layers[1]!;
    const lost = without(d, (l) => l.id === paint.id);
    const doc = new api.DesignDocument(lost.host.design as never, { companion: lost.host.companion as never });
    expect(api.troubledLayers(doc.companion as never, 'tex-3')).toMatchObject({ kind: 'missing', layers: [paint.id] });
    doc.apply(api.commandOf(api.removeLayer('tex-3', paint.id)) as never);
    expect(api.troubledLayers(doc.companion as never, 'tex-3')).toBeNull();
    expect(api.stackDrawer(doc.design as never, doc.companion as never, 'tex-3').ok).toBe(true);
  });

  it('two missing pictures are named together, and with no other layer nothing is promised', () => {
    const d = layeredDoc();
    const p = panelOf(without(d, () => true));
    expect((p.panel.element as unknown as FakeEl).querySelector('.ly-note')!.textContent).toBe(TEXT.surface.layers.why.notLoaded(stackOfDoc(d.host).layers.map((l) => l.name), false));
  });

  it("layers this version can't use stay locked", () => {
    const d = layeredDoc();
    const e = entryOfDoc(d.host);
    const id = Object.keys(e.stacks!)[0]!;
    const held = { ...d, host: { ...d.host, design: d.host.design, companion: { ...d.host.companion, surface: { ...e, stacks: { [id]: { ...e.stacks![id]!, unknown: true, asRead: { layers: [] } } } } } as never } };
    const p = panelOf(held as never);
    expect((p.panel.element as unknown as FakeEl).querySelector('.ly-note')!.textContent).toBe(TEXT.surface.layers.why.unknown);
    expect(p.button('add').disabled).toBe(true);
    for (const c of ['.ly-opacity', '.ly-figure', '.ly-blend', '.ly-eye']) expect(p.one(c).disabled, c).toBe(true);
    expect(p.panel.available('delete')).toBe(TEXT.surface.layers.why.unknown);
  });

  it('says that Game shows the last commit while a sheet is behind its layers', async () => {
    const d = layeredDoc();
    let mode: 'source' | 'game' = 'game';
    const due = new Set<string>(['tex-3']);
    const p = panelOf(d, { mode: () => mode, due: () => due });
    const note = (p.panel.element as unknown as FakeEl).querySelector('.ly-note')!;
    expect(note.hidden).toBe(false);
    expect(note.textContent).toBe(TEXT.surface.layers.panel.gameBehind);
    mode = 'source';
    p.panel.refresh();
    expect(note.hidden).toBe(true);
  });
});

describe('Add Image as Layer', () => {
  it('a picture of the stack\'s size comes in as it is, alpha and all, above the picked layer, in one step', async () => {
    const d = layeredDoc();
    const bytes = pictureBytes(300, 200, 5);
    // The page decodes a picture with its canvas; here the picture's own pixels stand in for that.
    const decode = async (b: Uint8Array): Promise<Rgba> => {
      const i = Image.fromPng(b);
      return { w: i.width, h: i.height, px: i.data };
    };
    const p = panelOf(d, { pick: async () => ({ ok: true, name: 'Rust.png', bytes }), tools: { decode, scale: async () => { throw new Error('same size'); }, encode: async () => { throw new Error('same size'); } } });
    p.rows()[1]!.fire('click');
    expect(await p.panel.addImage()).toBe(true);
    const layers = stackOfDoc(d.host).layers;
    expect(layers.map((l) => l.name)).toEqual(['Panel', 'Rust', 'Paint']);
    expect(layers[1]!.kind).toBe('image');
    const e = entryOfDoc(d.host);
    const got = Image.fromPng(api.layerPng(e.pixels![layers[1]!.file!] as never));
    const sent = Image.fromPng(bytes);
    expect(Array.from(got.data)).toEqual(Array.from(sent.data));
    expect(Array.from(got.data).some((v, i) => i % 4 === 3 && v > 0 && v < 255)).toBe(true);
    expect(d.host.steps).toEqual([TEXT.surface.layers.steps.addImage('Rust')]);
    expect(p.asked).toEqual([]);
  });

  it('a picture of another size asks to fit it or keep its pixels at the middle, and never resizes the stack', async () => {
    const d = layeredDoc();
    const small: Rgba = { w: 40, h: 20, px: new Uint8Array(40 * 20 * 4).fill(255) };
    const bytes = new Uint8Array(77);
    let answer = 1;
    const p = panelOf(d, {
      pick: async () => ({ ok: true, name: 'small.png', bytes }),
      ask: async (m, b) => (p.asked.push(`${m}|${b.join()}`), answer),
      tools: { decode: async () => small, scale: async (_, w, h) => ({ w, h, px: new Uint8Array(w * h * 4) }), encode: async (x) => new Image(x.w, x.h).toPng() },
    });
    expect(await p.panel.addImage()).toBe(true);
    expect(p.asked[0]).toContain(TEXT.surface.layers.panel.sizeAsk('small.png', 40, 20, 300, 200));
    expect(p.asked[0]).toContain(`${TEXT.surface.layers.panel.fit},${TEXT.surface.layers.panel.keepPixels},${TEXT.surface.layers.panel.cancel}`);
    expect(stackOfDoc(d.host).size).toEqual([300, 200]);
    expect(stackOfDoc(d.host).layers).toHaveLength(3);
    // Cancel: no step.
    answer = 2;
    expect(await p.panel.addImage()).toBe(false);
    expect(d.host.steps).toHaveLength(1);
  });

  it('a file that can\'t be read, or a refused picture, says so and makes no step', async () => {
    const d = layeredDoc();
    const p = panelOf(d, { pick: async () => ({ ok: true, name: 'bad.png', bytes: new Uint8Array([1, 2, 3]) }), tools: { decode: async () => { throw new Error('no'); }, scale: async () => ({ w: 1, h: 1, px: new Uint8Array(4) }), encode: async () => new Uint8Array() } });
    expect(await p.panel.addImage()).toBe(false);
    expect(p.status.at(-1)).toEqual([TEXT.surface.import.cantRead('bad.png'), 'problem']);
    expect(d.host.steps).toHaveLength(0);
    const q = panelOf(d, { pick: async () => ({ ok: false, reason: 'cancelled' }) });
    expect(await q.panel.addImage()).toBe(false);
    expect(q.status).toEqual([]);
  });
});

describe('thumbnails', () => {
  it('are 64 px on the long side, made from the layer\'s pixels, and made again only under the tiles that changed', () => {
    expect(thumbSize(2048, 1024)).toEqual([64, 32]);
    expect(thumbSize(300, 700)).toEqual([27, 64]);
    expect(thumbSize(1, 1)).toEqual([1, 1]);
    expect(thumbSize(40, 20)).toEqual([40, 20]);
    const d = layeredDoc({ w: 640, h: 640 });
    const e = entryOfDoc(d.host);
    const file = stackOfDoc(d.host).layers[0]!.file!;
    const cache = new ThumbCache();
    const first = cache.get(file, e.pixels![file] as never);
    expect(first.w).toBe(64);
    const all = cache.texels;
    expect(all).toBe(64 * 64);
    // The same raster: nothing worked out.
    expect(cache.get(file, e.pixels![file] as never)).toBe(first);
    expect(cache.texels).toBe(all);
    // One tile changed: the thumbnail texels under it, 6 x 6 of the 64 x 64 here, not the whole.
    const was = Image.fromPng(api.layerPng(e.pixels![file] as never));
    for (let y = 0; y < 10; y++) for (let x = 0; x < 10; x++) was.data.set([255, 0, 0, 255], (y * 640 + x) * 4);
    const next = { ...e.pixels![file]!, tiles: e.pixels![file]!.tiles.slice() };
    const tile = new Uint8Array(next.tiles[0]!);
    for (let y = 0; y < 10; y++) for (let x = 0; x < 10; x++) tile.set([255, 0, 0, 255], (y * 64 + x) * 4);
    next.tiles[0] = tile;
    const second = cache.get(file, next as never);
    expect(cache.texels - all).toBeLessThanOrEqual(8 * 8);
    expect(cache.texels - all).toBeGreaterThan(0);
    expect(Array.from(second.px.subarray(0, 4))).toEqual([255, 0, 0, 255]);
    // Away from the tile, the pixels are the old thumbnail's.
    const far = (63 * 64 + 63) * 4;
    expect(Array.from(second.px.subarray(far, far + 4))).toEqual(Array.from(first.px.subarray(far, far + 4)));
  });

  it('a clear layer\'s thumbnail is clear, at any shape', () => {
    const d = layeredDoc({ w: 300, h: 700 });
    const e = entryOfDoc(d.host);
    const paint = stackOfDoc(d.host).layers[1]!;
    const t = new ThumbCache().get(paint.file!, e.pixels![paint.file!] as never);
    expect([t.w, t.h]).toEqual([27, 64]);
    expect(t.px.every((v) => v === 0)).toBe(true);
  });
});

describe('a file another program changed', () => {
  it('marks the layer, and the answer goes to the session', async () => {
    const d = layeredDoc();
    const edit: OutsideEdit = { texture: 'tex-3', layer: 'layer-2', file: 'textures/panel-layer-2.png', why: 'conflict' };
    const answers: string[] = [];
    const p = panelOf(d, { outside: { list: () => [edit], answer: async (e, a) => (answers.push(`${e.layer}:${a}`), 'not yet') } });
    const row = p.rows()[0]!;
    const warn = row.querySelector('.ly-warn')!;
    expect(warn.hidden).toBe(false);
    // A few words on the row; the session's own question in the tooltip and over its answers.
    const w = outsideWords(edit, d.host.companion);
    // An open menu listens on the window for a click elsewhere.
    Object.assign(globalThis.window, { addEventListener: () => undefined, removeEventListener: () => undefined });
    expect([warn.textContent, warn.title]).toEqual([TEXT.surface.layers.outside.conflict, w.text]);
    (warn as unknown as { onclick(e: unknown): void }).onclick({ stopPropagation: () => undefined, clientX: 0, clientY: 0 });
    const menu = (p.panel.element as unknown as FakeEl).querySelector('.floating-menu')!;
    expect(menu.querySelector('.fm-title')!.textContent).toBe(w.text);
    expect(menu.querySelectorAll('button').map((b) => [b.dataset.id, b.textContent])).toEqual(w.answers.map((a) => [a.id, a.label]));
    expect(p.rows()[1]!.querySelector('.ly-warn')!.hidden).toBe(true);
    await p.panel.answerOutside(edit, 'use');
    expect(answers).toEqual(['layer-2:use']);
    expect(p.status.at(-1)).toEqual(['not yet', 'problem']);
  });
});

describe('a layer\'s file', () => {
  const rowTip = (p: ReturnType<typeof panelOf>, i: number): string => p.rows()[i]!.title;
  const menuOf = (p: ReturnType<typeof panelOf>, i: number): FakeEl => {
    Object.assign(globalThis.window, { addEventListener: () => undefined, removeEventListener: () => undefined });
    p.rows()[i]!.fire('contextmenu', { clientX: 0, clientY: 0, preventDefault: () => undefined });
    return (p.panel.element as unknown as FakeEl).querySelector('.floating-menu')!;
  };
  const T = TEXT.surface.layers.panel;

  it('is named in the row\'s tooltip and the menu\'s note, and a layer not saved yet says a save gives it one', () => {
    const d = layeredDoc();
    const p = panelOf(d);
    const [paint, base] = stackOfDoc(d.host).layers.slice().reverse();
    // Neither file is on disk yet: nothing says which file it will be.
    expect(rowTip(p, 0)).toContain(T.fileNone);
    expect(rowTip(p, 0)).not.toContain(paint!.file!);
    expect(menuOf(p, 0).querySelector('.fm-note')!.textContent).toBe(T.fileNone);
    // A save wrote the files, the second one under a new name.
    d.doc.savedPixels({ [paint!.file!]: { file: 'textures/Panel-layer-9.png', sha256: 'a'.repeat(64) }, [base!.file!]: { file: base!.file!, sha256: 'b'.repeat(64) } });
    p.panel.refresh();
    expect(rowTip(p, 0)).toContain(T.fileTip('textures/Panel-layer-9.png'));
    expect(rowTip(p, 0)).toContain(T.rowTip(T.kinds.paint));
    expect(rowTip(p, 1)).toContain(T.fileTip(base!.file!));
    expect(menuOf(p, 0).querySelector('.fm-note')!.textContent).toBe(T.fileLine('textures/Panel-layer-9.png'));
  });

  it("a layer read from a file the design has no record of names that file, and says what the next save does", () => {
    const d = layeredDoc();
    const paint = stackOfDoc(d.host).layers[1]!;
    const p = panelOf(d, { offRecord: (f) => f === paint.file });
    expect(rowTip(p, 0)).toContain(T.fileOffRecord(paint.file!));
    expect(menuOf(p, 0).querySelector('.fm-note')!.textContent).toBe(T.fileOffRecord(paint.file!));
    expect(rowTip(p, 1)).toContain(T.fileNone);
  });

  it('follows Duplicate, undo, and leaves a fill layer and a pending question alone', async () => {
    const d = layeredDoc();
    const p = panelOf(d);
    const [paint, base] = stackOfDoc(d.host).layers.slice().reverse();
    d.doc.savedPixels({ [paint!.file!]: { file: paint!.file!, sha256: 'a'.repeat(64) }, [base!.file!]: { file: base!.file!, sha256: 'b'.repeat(64) } });
    await d.host.edit('dup', [api.addLayer('tex-3', { kind: 'paint' })]);
    await d.host.edit('fill', [api.addLayer('tex-3', { kind: 'fill', fill: { rgba: [1, 2, 3, 255] } })]);
    const layers = stackOfDoc(d.host).layers;
    const added = layers.at(-2)!;
    const fill = layers.at(-1)!;
    expect(fill.file).toBeUndefined();
    p.panel.refresh();
    // Top first: the fill, the new paint layer, the old paint layer, the base.
    expect(rowTip(p, 0)).toBe(T.rowTip(T.kinds.fill));
    expect(menuOf(p, 0).querySelector('.fm-note')).toBeNull();
    expect(rowTip(p, 1)).toContain(T.fileNone);
    expect(rowTip(p, 1)).not.toContain(added.file!);
    expect(rowTip(p, 2)).toContain(T.fileTip(paint!.file!));
    await d.host.undo();
    await d.host.undo();
    expect(rowTip(p, 0)).toContain(T.fileTip(paint!.file!));
    // A question on the row keeps its own words whole.
    const edit: OutsideEdit = { texture: 'tex-3', layer: paint!.id, file: paint!.file!, why: 'conflict' };
    const q = panelOf(d, { outside: { list: () => [edit], answer: async () => null } });
    const row = q.rows().find((r) => r.querySelector('.ly-warn')!.hidden === false)!;
    expect(row.querySelector('.ly-warn')!.title).toBe(outsideWords(edit, d.host.companion).text);
    expect(row.title).toContain(T.fileTip(paint!.file!));
  });
});
