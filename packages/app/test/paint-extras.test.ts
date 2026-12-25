// SPDX-License-Identifier: MIT
// What else Surface C Task 18B puts on the Surface tab: a picture made the stack's size for Add Image as Layer, Save UV
// Layout as Image, the marks for a file another program changed, and the actions F3 lists.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { TEXT } from '../src/shared/text';
import { atMiddle, layerPicture, type ImageTools, type Rgba } from '../src/renderer/surface/paint/layer-image';
import { outsideWords, type OutsideEdit } from '../src/renderer/outside-edits';
import { askedOf, paintActionHost, PaintScreen, registerPaintActions, type PaintScreenDeps } from '../src/renderer/surface/paint/paint-screen';
import { layoutFileName, saveLayout, whyNoPicture } from '../src/renderer/surface/paint/uv-layout';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { layeredDoc, pictureBytes, stackOfDoc } from './helpers/layers-harness';

vi.mock('../src/renderer/icons', () => ({
  icon: (name: string) => Object.assign(new FakeEl('svg'), { dataset: { icon: name } }),
}));

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => (dom = installFakeDom()));
afterEach(() => dom.restore());

const rgba = (w: number, h: number, f: (x: number, y: number) => number[]): Rgba => {
  const px = new Uint8Array(w * h * 4);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) px.set(f(x, y), (y * w + x) * 4);
  return { w, h, px };
};

describe('a picture made the layers\' size', () => {
  it('keeps its pixels at the middle of a clear layer, cut at the edges where it is larger', () => {
    const small = rgba(2, 2, () => [9, 9, 9, 255]);
    const got = atMiddle(small, 6, 4);
    const at = (x: number, y: number): number[] => Array.from(got.px.subarray((y * 6 + x) * 4, (y * 6 + x) * 4 + 4));
    expect(at(2, 1)).toEqual([9, 9, 9, 255]);
    expect(at(3, 2)).toEqual([9, 9, 9, 255]);
    expect(at(1, 1)).toEqual([0, 0, 0, 0]);
    expect(at(4, 2)).toEqual([0, 0, 0, 0]);
    // Larger than the layer: its middle, row by row.
    const big = rgba(5, 5, (x, y) => [x, y, 0, 255]);
    const cut = atMiddle(big, 1, 1);
    expect(Array.from(cut.px)).toEqual([2, 2, 0, 255]);
    // A long thin one into an odd one.
    const thin = atMiddle(rgba(1, 7, (_, y) => [y, 0, 0, 255]), 3, 3);
    expect(Array.from(thin.px.subarray((1 * 3 + 1) * 4, (1 * 3 + 1) * 4 + 4))).toEqual([3, 0, 0, 255]);
    expect(thin.px.length).toBe(3 * 3 * 4);
  });

  it('is the file as it came when it is a PNG of the layers\' size, and asks once when it is not', async () => {
    const bytes = pictureBytes(30, 20);
    const tools: ImageTools = {
      decode: async () => rgba(30, 20, () => [1, 2, 3, 4]),
      scale: async (_, w, h) => rgba(w, h, () => [5, 5, 5, 5]),
      encode: async (p) => Uint8Array.from([p.w, p.h]),
    };
    const same = await layerPicture(bytes, [30, 20], async () => { throw new Error('no question'); }, tools);
    expect(same).toEqual({ png: bytes, resized: null });
    const asked: (readonly [number, number])[] = [];
    const wide = { ...tools, decode: async () => rgba(60, 40, () => [1, 1, 1, 1]) };
    const fit = await layerPicture(bytes, [30, 20], async (f) => (asked.push(f), 'fit'), wide);
    expect(asked).toEqual([[60, 40]]);
    expect(fit).toEqual({ png: Uint8Array.from([30, 20]), resized: 'fit' });
    expect(await layerPicture(bytes, [30, 20], async () => null, wide)).toBeNull();
    const mid = await layerPicture(bytes, [30, 20], async () => 'middle', wide);
    expect(mid!.resized).toBe('middle');
  });
});

describe('Save UV Layout as Image', () => {
  const host = () => {
    const d = layeredDoc();
    return { d, h: { design: d.host.design, companion: d.host.companion } };
  };

  it('draws the texture\'s layout, offers it to the save dialog under a name of the texture\'s, and says where it went', async () => {
    const { h } = host();
    const say: [string, string | undefined][] = [];
    const saved: { name: string; png: Uint8Array }[] = [];
    const ok = await saveLayout(
      {
        host: () => h, status: (t, k) => void say.push([t, k]),
        save: async (name, png) => (saved.push({ name, png }), { ok: true, name }),
      },
      'tex-3', true,
    );
    expect(ok).toBe(true);
    // Core's own picture of the layout, with the texture's under the lines as asked.
    const want = api.uvLayoutImage(h.design, h.companion, 'tex-3', { picture: true });
    expect(want.size).toEqual([300, 200]);
    expect(saved).toEqual([{ name: layoutFileName('Panel', true), png: want.png }]);
    await saveLayout({ host: () => h, status: () => undefined, save: async (name, png) => (saved.push({ name, png }), { ok: true, name }) }, 'tex-3', false);
    expect(saved[1]!.png).toEqual(api.uvLayoutImage(h.design, h.companion, 'tex-3').png);
    expect(saved[1]!.png).not.toEqual(want.png);
    expect(say.map((s) => s[0])).toEqual([TEXT.surface.layers.layout.drawing('Panel'), TEXT.surface.layers.layout.saved(saved[0]!.name)]);
    expect(layoutFileName('Panel', false)).toBe(`Panel ${TEXT.surface.layers.layout.file}.png`);
    expect(layoutFileName('a/b:c?', false)).toBe(`a-b-c- ${TEXT.surface.layers.layout.file}.png`);
  });

  it('says so when it is cancelled, refused or can\'t be drawn, and writes nothing', async () => {
    const { h } = host();
    const say: string[] = [];
    const base = { host: () => h, status: (t: string) => void say.push(t) };
    expect(await saveLayout({ ...base, save: async () => ({ ok: false, reason: 'cancelled' }) }, 'tex-3', false)).toBe(false);
    expect(say.at(-1)).toBe('');
    expect(await saveLayout({ ...base, save: async () => ({ ok: false, reason: 'The disk is full.' }) }, 'tex-3', false)).toBe(false);
    expect(say.at(-1)).toBe('The disk is full.');
    // Core's own words when it can't draw it: a texture of the game's has no picture in the design to lie under the lines.
    const design = api.applyEdit(api.newDesign('spacecraft', 'New'), api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) })).design;
    expect(await saveLayout({ ...base, host: () => ({ design, companion: api.EMPTY_COMPANION }), save: async () => ({ ok: true, name: 'x' }) }, 'tex-1', true)).toBe(false);
    expect(say.at(-1)).toMatch(/has no picture in the design to put under the lines/);
    expect(await saveLayout({ ...base, save: async () => ({ ok: true, name: 'x' }) }, 'nope', false)).toBe(false);
    expect(say.at(-1)).toBe(TEXT.surface.layers.layout.noTexture);
  });
});

describe('the Surface tab\'s side of layered textures', () => {
  function screen(o: { outside?: OutsideEdit[]; chosen?: string | null; on?: { host: unknown }; deps?: Partial<PaintScreenDeps> } = {}) {
    const d = (o.on ?? layeredDoc()) as ReturnType<typeof layeredDoc>;
    let chosen = o.chosen === undefined ? 'tex-3' : o.chosen;
    const picks = new Set<() => void>();
    const actions = new ActionRegistry({ status: () => undefined, busy: () => false });
    const status: string[] = [];
    const answered: string[] = [];
    const kinds: unknown[] = [];
    const body = new FakeEl('div');
    const deps: PaintScreenDeps = {
      host: () => d.host as never,
      session: { outsideEdits: () => o.outside ?? [], onOutsideEdits: () => () => undefined, answerOutsideEdit: async (e, a) => (answered.push(`${e.layer}:${a}`), 'done') },
      body: body as never, status: (t, k) => void (status.push(t), kinds.push(k)),
      chosen: () => chosen, choose: (id) => ((chosen = id), [...picks].forEach((fn) => fn())), onChosen: (fn) => (picks.add(fn), () => void picks.delete(fn)),
      sources: async () => ({}), redraw: () => undefined, afterDraw: (run) => run(), shown: () => true, onShown: () => () => undefined, refreshHeader: () => undefined, rowsChanged: () => undefined,
      ask: async () => 0, pick: async () => ({ ok: false, reason: 'cancelled' }), save: async (name) => ({ ok: true, name }),
      ...o.deps,
    };
    const s = new PaintScreen(deps);
    const offs = registerPaintActions(actions, paintActionHost({ ...deps, now: () => s, open: () => s }));
    return { d, s, actions, off: () => offs.forEach((f) => f()), status, kinds, answered, chosen: () => chosen };
  }

  it('registers the actions F3 lists, each grayed with its reason when it can\'t run', async () => {
    const { s, actions, off } = screen({ chosen: null });
    const ids = ['paint.viewSource', 'paint.viewGame', 'paint.commitNow', 'paint.startLayers', 'paint.addLayer', 'paint.addFillLayer', 'paint.addImageLayer', 'paint.duplicateLayer', 'paint.deleteLayer', 'paint.layerUp', 'paint.layerDown', 'uv.saveLayout'] as const;
    for (const id of ids) expect(actions.registered(), id).toContain(id);
    expect(actions.available('paint.addLayer', 'object')).toBe(TEXT.surface.layers.actions.pickTexture);
    expect(actions.available('uv.saveLayout', 'object')).toBe(TEXT.surface.layers.actions.pickTexture);
    expect(actions.available('paint.commitNow', 'object')).toBe(TEXT.surface.layers.header.nothingTip);
    expect(actions.available('paint.viewSource', 'object')).toBe(true);
    s.dispose();
    off();
    for (const id of ids) expect(actions.registered(), id).not.toContain(id);
  });

  it('with no Layers list on show the layer actions go by the design, and one that runs opens the list', async () => {
    const { d, s } = screen();
    const actions = new ActionRegistry({ status: () => undefined, busy: () => false });
    let opened = 0;
    registerPaintActions(actions, paintActionHost({ host: () => d.host as never, chosen: () => 'tex-3', status: () => undefined, save: async (name) => ({ ok: true, name }), now: () => null, open: () => (opened++, s) }));
    expect(actions.available('paint.addLayer', 'object')).toBe(true);
    expect(actions.available('paint.layerUp', 'object')).toBe(TEXT.surface.layers.why.alreadyTop);
    // Nobody asked which sheets are due yet, so the commit isn't refused.
    expect(actions.available('paint.commitNow', 'object')).toBe(true);
    expect(opened).toBe(0);
    actions.run('paint.addLayer', 'object');
    expect(opened).toBe(1);
    await vi.waitFor(() => expect(stackOfDoc(d.host).layers).toHaveLength(3));
    s.dispose();
  });

  it('with a texture picked, the layer actions run on its layers', async () => {
    const { d, s, actions } = screen();
    expect(actions.available('paint.addLayer', 'object')).toBe(true);
    expect(actions.available('paint.layerUp', 'object')).toBe(TEXT.surface.layers.why.alreadyTop);
    expect(actions.available('paint.startLayers', 'object')).toBe(TEXT.surface.layers.actions.alreadyLayered);
    actions.run('paint.addLayer', 'object');
    await vi.waitFor(() => expect(stackOfDoc(d.host).layers).toHaveLength(3));
    expect(d.host.steps).toEqual([TEXT.surface.layers.steps.add]);
    s.dispose();
  });

  it('the view the header shows is Game while every sheet is committed and Source once a layer changes it', async () => {
    const { d, s } = screen();
    await vi.waitFor(() => expect(s.watch.checking).toBe(false));
    expect(s.sheet.mode).toBe('game');
    await d.host.edit('Fill', [api.addLayer('tex-3', { kind: 'fill', fill: { rgba: [1, 2, 3, 255] } })]);
    s.hostChanged();
    expect(s.watch.due.has('tex-3')).toBe(true);
    expect(s.sheet.mode).toBe('source');
    expect(s.headerDeps().commit()).toEqual({ due: 1, busy: false, checking: false });
    expect(await s.commit()).toBe(true);
    expect(s.sheet.mode).toBe('game');
    expect(s.headerDeps().commit().due).toBe(0);
    s.dispose();
  });

  it('a file another program changed is a short mark on its texture row, with the session\'s own question and answers behind it', async () => {
    const e: OutsideEdit = { texture: 'tex-3', layer: 'layer-2', file: 'textures/panel-layer-2.png', why: 'conflict' };
    const { d, s, answered, status, kinds } = screen({ outside: [e] });
    const note = s.rowNote('tex-3')!;
    expect(note.mark).toBe(TEXT.surface.layers.outside.conflict);
    expect({ text: note.text, answers: note.answers }).toEqual(outsideWords(e, d.host.companion));
    expect(note.text).toContain(TEXT.surface.paint.outside.layer('Paint', 'Panel'));
    await note.answer('keep');
    expect(answered).toEqual(['layer-2:keep']);
    // What the session answers is what went wrong: a problem, as the bar says it.
    expect([status.at(-1), kinds.at(-1)]).toEqual(['done', 'problem']);
    expect(s.rowNote('tex-9')).toBeNull();
    // The texture's own file comes before its layers'.
    const own: OutsideEdit = { texture: 'tex-3', layer: null, file: 'textures/panel.png', why: 'gone' };
    expect(screen({ outside: [e, own] }).s.rowNote('tex-3')!.mark).toBe(TEXT.surface.layers.outside.gone);
    expect(screen().s.rowNote('tex-3')).toBeNull();
    s.dispose();
  });

  it('a slider\'s next value waits for the view\'s frame: the sheet asks the tab for it, and draws nothing until it came', async () => {
    const frames: (() => void)[] = [];
    let redraws = 0;
    const { d, s } = screen({ deps: { afterDraw: (run) => void frames.push(run), redraw: () => void redraws++ } });
    await d.host.edit('Fill', [api.addLayer('tex-3', { kind: 'fill', fill: { rgba: [200, 0, 0, 255] } })]);
    s.hostChanged();
    const layer = stackOfDoc(d.host).layers.at(-1)!.id;
    const drag = (v: number): void => s.sheet.preview({ texture: 'tex-3', layer, patch: { opacity: v } });
    drag(0.9);
    s.sheet.texture(2);
    await vi.waitFor(() => expect(frames.length).toBeGreaterThan(0));
    const was = [redraws, s.sheet.tilesDrawn];
    drag(0.5);
    await new Promise((r) => setTimeout(r, 30));
    expect([redraws, s.sheet.tilesDrawn], 'before the frame').toEqual(was);
    for (const run of frames.splice(0)) run();
    await vi.waitFor(() => expect(redraws).toBeGreaterThan(was[0]!));
    expect(s.sheet.tilesDrawn).toBeGreaterThan(was[1]!);
    s.dispose();
  });

  it('the texture row\'s menu offers Start Layers where there are none and the layout image where faces use it', () => {
    const { s } = screen();
    const m = s.rowMenu('tex-3');
    expect(m.map((x) => [x.id, x.enabled])).toEqual([['startLayers', false], ['layout', true], ['layoutPicture', true]]);
    expect(m[0]!.why).toBe(TEXT.surface.layers.actions.alreadyLayered);
    s.dispose();
  });

  it('the layout with the picture is gray, with the reason, for a texture with neither layers nor an image in its slot', () => {
    const design = api.applyEdit(api.newDesign('spacecraft', 'New'), api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) })).design;
    const why = TEXT.surface.layers.rowMenu.noPicture;
    const x = screen({ on: { host: { design, companion: api.EMPTY_COMPANION } }, chosen: 'tex-1' });
    expect(x.s.rowMenu('tex-1').slice(1).map((m) => [m.id, m.enabled, m.why])).toEqual([['layout', true, undefined], ['layoutPicture', false, why]]);
    x.s.dispose();
    // An image in the slot and no layers: there is a picture.
    const y = screen({ on: layeredDoc({ plain: true }) });
    expect(y.s.rowMenu('tex-3')[2]).toMatchObject({ id: 'layoutPicture', enabled: true });
    y.s.dispose();
    // The rule is core's own: it draws the picture exactly where the entry is open.
    for (const [h, id] of [[{ design, companion: api.EMPTY_COMPANION }, 'tex-1'], [layeredDoc({ plain: true }).host, 'tex-3'], [layeredDoc().host, 'tex-3']] as const) {
      let drawn = true;
      try {
        api.uvLayoutImage(h.design, h.companion, id, { picture: true });
      } catch {
        drawn = false;
      }
      expect(whyNoPicture(h, id) === null, id).toBe(drawn);
    }
  });

  it('Start Layers in the menu of a row that isn\'t picked picks it and starts its layers', async () => {
    const x = screen({ on: layeredDoc({ plain: true }), chosen: null });
    expect(x.s.rowMenu('tex-3')[0]).toMatchObject({ id: 'startLayers', enabled: true });
    await x.s.runRow('startLayers', 'tex-3');
    expect(x.chosen()).toBe('tex-3');
    expect(x.d.host.steps).toEqual([TEXT.surface.layers.steps.start('Panel')]);
    expect(x.s.panel.pickedId).toBe('layer-2');
    expect(x.status).toEqual([]);
    x.s.dispose();
  });

  it('on a new design with no texture list, the menu, the panel and F3 agree: game textures can start, the hull material says why not, and a layout needs faces', () => {
    const design = api.newDesign('spacecraft', 'New');
    const x = screen({ on: { host: { design, companion: api.EMPTY_COMPANION } }, chosen: 'tex-1' });
    expect(x.s.rowMenu('tex-1').map((m) => [m.id, m.enabled, m.why])).toEqual([['startLayers', true, undefined], ['layout', false, TEXT.surface.layers.rowMenu.noFaces], ['layoutPicture', false, TEXT.surface.layers.rowMenu.noFaces]]);
    expect(x.actions.available('paint.startLayers', 'object')).toBe(true);
    expect(x.actions.available('uv.saveLayout', 'object')).toBe(TEXT.surface.layers.rowMenu.noFaces);
    const why = x.s.rowMenu('tex-2')[0]!.why!;
    expect(why).toMatch(/^Slot 1 shows the hull material/);
    x.s.dispose();
    const y = screen({ on: { host: { design, companion: api.EMPTY_COMPANION } }, chosen: 'tex-2' });
    expect(y.actions.available('paint.startLayers', 'object')).toBe(why);
    y.s.dispose();
  });

  it('the keys that delete a part delete the layer instead when the Layers list has them, as the keymap binds them', async () => {
    const { d, s } = screen();
    const list = (s.panel.element as unknown as FakeEl).querySelector('.ly-list')!;
    let kept = 0;
    const press = (code: string, shiftKey = false): void => list.fire('keydown', { code, target: list, shiftKey, ctrlKey: false, altKey: false, metaKey: false, stopPropagation: () => kept++ });
    press('Delete', true);
    expect(kept).toBe(0);
    press('Delete');
    expect(kept).toBe(1);
    await vi.waitFor(() => expect(stackOfDoc(d.host).layers).toHaveLength(1));
    s.dispose();
  });

  it('a stale answer of the worker is asked for again until it is fresh, and given up when nobody waits', async () => {
    const host = {} as never;
    const answers = [{ ok: false, stale: true }, { ok: false, stale: true }, { ok: true, due: ['a'] }];
    const waits: number[] = [];
    const ask = async () => answers.shift() as never;
    expect(await askedOf(() => host, ask, () => true, async (ms) => void waits.push(ms))).toEqual({ ok: true, due: ['a'] });
    expect(waits).toEqual([40, 80]);
    expect(await askedOf(() => host, async () => ({ ok: false, refused: 'no' }) as never)).toBeNull();
    expect(await askedOf(() => host, ask, () => false)).toBeNull();
  });
});
