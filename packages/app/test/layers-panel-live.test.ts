// SPDX-License-Identifier: MIT
// The Layers list while other things happen (Surface C Task 18B, fix round 1): edits made while another runs, answers that
// come late, the list changed by someone else while a name is typed or a slider is held, a new design with no list in its
// companion, keys, and the controls that stand above the list for the picked layer.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TEXT } from '../src/shared/text';
import { LayersPanel, type LayersDeps, type LayersHost } from '../src/renderer/surface/paint/layers-panel';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { layeredDoc, pictureBytes, stackOfDoc } from './helpers/layers-harness';

vi.mock('../src/renderer/icons', () => ({
  icon: (name: string) => Object.assign(new FakeEl('svg'), { dataset: { icon: name } }),
}));

/** The control or list used with the mouse, as the page's own listeners would know it (pressed-control.test.ts). */
const mouse = vi.hoisted(() => ({ on: null as unknown }));
vi.mock('../src/renderer/pressed-control', () => ({ pressed: (t: unknown) => t !== null && t === mouse.on, leavesKeys: (t: unknown) => t !== null && t === mouse.on }));

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => {
  dom = installFakeDom();
  mouse.on = null;
});
afterEach(() => dom.restore());

const T = TEXT.surface.layers;
const soon = (ms = 0): Promise<void> => new Promise((r) => setTimeout(r, ms));
const layers = (h: LayersHost): [string, boolean, number, string][] => stackOfDoc(h).layers.map((l) => [l.name, l.visible, l.opacity, l.blend]);

/** A panel on `host`, whose edits wait while `held` is on, as the worker's answers do during a long commit. */
function panelOn(host: LayersHost & { onChange?(fn: () => void): () => void; edit(label: string, edits: readonly api.Edit[]): Promise<unknown> }, o: Partial<LayersDeps> & { hold?: boolean } = {}) {
  const { hold, ...rest } = o;
  const log = { asked: [] as string[], status: [] as string[], previews: [] as unknown[], on: [] as unknown[] };
  let free!: () => void;
  const gate = hold ? new Promise<void>((r) => (free = r)) : Promise.resolve();
  const view = { chosen: 'tex-3' as string | null, host: host as LayersHost };
  let panel = null as LayersPanel | null;
  const deps: LayersDeps = {
    host: () => view.host,
    chosen: () => view.chosen,
    status: (t) => void log.status.push(t),
    commit: async (label, edits, on) => {
      log.asked.push(label);
      log.on.push(on);
      await gate;
      try {
        await host.edit(label, edits);
        return true;
      } catch (e) {
        log.status.push((e as Error).message);
        return false;
      }
    },
    ask: async () => 0,
    pick: async () => ({ ok: false, reason: 'cancelled' }),
    sources: async () => ({}),
    mode: () => 'source',
    due: () => new Set(),
    outside: { list: () => [], answer: async () => null },
    // As the app does: the view tells the header and this list at each preview, in the middle of the slider's own event.
    preview: (p) => {
      log.previews.push(p);
      panel?.refresh();
    },
    ...rest,
  };
  const made = (panel = new LayersPanel(deps, new FakeEl('div') as never));
  host.onChange?.(() => made.refresh());
  const el = made.element as unknown as FakeEl;
  const row = (i: number): FakeEl => el.querySelectorAll('.ly-row')[i]!;
  return { panel: made, el, log, row, view, free: () => free(), $: (q: string): FakeEl => el.querySelector(q)! };
}

describe('edits made while another is under way', () => {
  it('are all made, in the order they came, and show at once', async () => {
    const d = layeredDoc();
    const p = panelOn(d.host, { hold: true });
    p.row(0).querySelector('.ly-eye')!.click();
    await soon();
    // The first waits on the worker. Another eye, its blend, its opacity typed and a name: none is lost, none waits to be seen.
    p.row(1).querySelector('.ly-eye')!.click();
    expect(p.row(1).classList.contains('hidden')).toBe(true);
    p.$('.ly-blend').value = 'multiply';
    p.$('.ly-blend').fire('change');
    p.$('.ly-figure').value = '40';
    p.$('.ly-figure').fire('keydown', { code: 'Enter' });
    p.row(1).querySelector('.ly-name')!.fire('dblclick');
    const box = p.row(1).querySelector('input.rename')!;
    box.value = 'Plates';
    box.fire('keydown', { code: 'Enter' });
    p.panel.refresh();
    expect(p.row(1).querySelector('.ly-name')!.textContent).toBe('Plates');
    expect(p.row(1).querySelector('.ly-about')!.textContent).toBe(T.panel.about(40, 'multiply'));
    expect(p.$('.ly-figure').value).toBe('40%');
    for (const b of ['add', 'addImage', 'duplicate', 'delete']) expect(p.$(`[data-action="${b}"]`).disabled, b).toBe(false);
    void p.panel.run('add');
    expect(d.host.steps).toEqual([]);
    p.free();
    await vi.waitFor(() => expect(d.host.steps).toHaveLength(6));
    expect(layers(d.host)).toEqual([['Plates', false, 0.4, 'multiply'], ['Paint 2', true, 1, 'normal'], ['Paint', false, 1, 'normal']]);
    expect(p.log.status).toEqual([]);
  });

  it('an eye clicked twice hides and shows; moves add up', async () => {
    const d = layeredDoc();
    await d.host.edit('Add', [api.addLayer('tex-3', { kind: 'paint' })]);
    const p = panelOn(d.host, { hold: true });
    const eye = p.row(0).querySelector('.ly-eye')!;
    eye.click();
    eye.click();
    p.row(2).fire('click');
    void p.panel.run('up');
    void p.panel.run('up');
    p.free();
    await vi.waitFor(() => expect(d.host.steps).toHaveLength(5));
    expect(layers(d.host).map((l) => l.slice(0, 2))).toEqual([['Paint', true], ['Paint 2', true], ['Panel', true]]);
  });

  it('one that is refused goes back to what the layer is, and says why', async () => {
    const d = layeredDoc();
    const p = panelOn(d.host, { commit: async () => (p.log.status.push('no'), false) });
    p.row(0).querySelector('.ly-eye')!.click();
    await vi.waitFor(() => expect(p.log.status).toEqual(['no']));
    await soon();
    expect(p.row(0).classList.contains('hidden')).toBe(false);
  });

  it('goes to the design it was made in, when another opens before its turn', async () => {
    const d = layeredDoc(), other = layeredDoc();
    const p = panelOn(d.host, { hold: true });
    p.row(0).querySelector('.ly-eye')!.click();
    p.row(1).querySelector('.ly-eye')!.click();
    p.view.host = other.host;
    p.panel.refresh();
    expect(p.row(0).classList.contains('hidden')).toBe(false);
    p.free();
    await vi.waitFor(() => expect(p.log.asked).toHaveLength(2));
    expect(p.log.on).toEqual([d.host, d.host]);
  });
});

describe('a name being typed', () => {
  it('stays, box and all, when layers come, go and move around it', async () => {
    const d = layeredDoc();
    await d.host.edit('Add', [api.addLayer('tex-3', { kind: 'paint', name: 'Top' })]);
    const p = panelOn(d.host);
    const list = p.$('.ly-list');
    const row = p.row(1);
    row.querySelector('.ly-name')!.fire('dblclick');
    const box = row.querySelector('input.rename')!;
    box.value = 'Half a na';
    // Moving an element in the page takes the keys from it: the row being renamed must never be put in again.
    const moved: string[] = [];
    for (const how of ['append', 'insertBefore'] as const) {
      const was = (list[how] as (...a: unknown[]) => void).bind(list);
      list[how] = ((...a: unknown[]) => {
        for (const x of how === 'append' ? a : [a[0]]) moved.push((x as FakeEl).dataset.layer!);
        was(...a);
      }) as never;
    }
    const order = (): string[] => list.children.map((r) => r.dataset.layer!);
    const want = (): string[] => [...stackOfDoc(d.host).layers].reverse().map((l) => l.id);
    for (const e of [api.addLayer('tex-3', { kind: 'paint', at: 0 }), api.addLayer('tex-3', { kind: 'paint' }), api.moveLayer('tex-3', 'layer-2', 0), api.moveLayer('tex-3', 'layer-1', 4), api.moveLayer('tex-3', 'layer-2', 3), api.removeLayer('tex-3', 'layer-3')]) {
      await d.host.edit('x', [e]);
      expect(order()).toEqual(want());
    }
    expect(moved).not.toContain('layer-2');
    expect(row.querySelector('input.rename')).toBe(box);
    box.fire('keydown', { code: 'Enter' });
    await vi.waitFor(() => expect(layers(d.host).map((l) => l[0])).toContain('Half a na'));
  });

  it('goes with no step when its layer is deleted by someone else, or another texture or design shows', async () => {
    const d = layeredDoc();
    const p = panelOn(d.host);
    p.row(0).querySelector('.ly-name')!.fire('dblclick');
    const box = p.row(0).querySelector('input.rename')!;
    box.value = 'Gone';
    await d.host.edit('x', [api.removeLayer('tex-3', 'layer-2')]);
    box.fire('blur');
    await soon();
    expect(d.host.steps).toEqual(['x']);
    p.row(0).querySelector('.ly-name')!.fire('dblclick');
    const again = p.row(0).querySelector('input.rename')!;
    again.value = 'Other';
    p.view.host = layeredDoc().host;
    p.panel.refresh();
    again.fire('blur');
    await soon();
    expect(d.host.steps).toEqual(['x']);
    expect(p.el.querySelector('input.rename')).toBeNull();
    expect(p.log.status).toEqual([]);
  });
});

describe('the controls above the list', () => {
  it('are the picked layer\'s, and a row says its opacity and blend only when they aren\'t 100% and Normal', async () => {
    const d = layeredDoc();
    await d.host.edit('x', [api.setLayer('tex-3', 'layer-1', { opacity: 0.58, blend: 'multiply' })]);
    const p = panelOn(d.host);
    expect(p.el.querySelectorAll('.ly-opacity')).toHaveLength(1);
    expect([p.$('.ly-opacity').value, p.$('.ly-figure').value, p.$('.ly-blend').value]).toEqual(['100', '100%', 'normal']);
    expect(p.row(0).querySelector('.ly-about')!.hidden).toBe(true);
    expect(p.row(1).querySelector('.ly-about')!.textContent).toBe(T.panel.about(58, 'multiply'));
    expect(T.panel.about(100, 'screen')).toBe(T.panel.blends.screen);
    expect(T.panel.about(58, 'normal')).toBe('58%');
    p.row(1).fire('click');
    expect([p.$('.ly-opacity').value, p.$('.ly-figure').value, p.$('.ly-blend').value]).toEqual(['58', '58%', 'multiply']);
    // The picked row gives its room to the name: its figures stand above, so the row doesn't repeat them.
    expect(p.row(1).querySelector('.ly-about')!.hidden).toBe(true);
    p.row(0).fire('click');
    expect(p.row(1).querySelector('.ly-about')!.hidden).toBe(false);
    expect(p.row(1).querySelector('.ly-about')!.textContent).toBe(T.panel.about(58, 'multiply'));
  });

  it('a typed figure is one step; one that isn\'t a number goes back; Esc leaves it', async () => {
    const d = layeredDoc();
    const p = panelOn(d.host);
    const f = p.$('.ly-figure');
    const type = async (v: string, code = 'Enter'): Promise<string> => {
      f.value = v;
      f.fire('keydown', { code });
      f.fire('blur');
      await soon();
      return f.value;
    };
    expect(await type('35 %')).toBe('35%');
    expect(stackOfDoc(d.host).layers[1]!.opacity).toBe(0.35);
    expect(await type('half')).toBe('35%');
    expect(await type('250')).toBe('100%');
    expect(await type('12', 'Escape')).toBe('100%');
    expect(await type('100')).toBe('100%');
    expect(d.host.steps).toHaveLength(2);
  });

  it('after Esc the slider and the figure both stay where they were, wherever the hand goes before it lets go', async () => {
    const d = layeredDoc();
    const p = panelOn(d.host);
    const s = p.$('.ly-opacity'), f = p.$('.ly-figure');
    s.fire('pointerdown');
    s.value = '60';
    s.fire('input');
    expect(f.value).toBe('60%');
    s.fire('keydown', { code: 'Escape' });
    s.value = '43';
    s.fire('input');
    expect([s.value, f.value]).toEqual(['100', '100%']);
    s.fire('pointerup');
    s.fire('change');
    await soon();
    expect(d.host.steps).toEqual([]);
    expect(p.log.previews.at(-1)).toBeNull();
    // The next press and the arrow keys work as ever.
    s.value = '99';
    s.fire('keydown', { code: 'ArrowLeft' });
    s.fire('input');
    s.fire('change');
    await vi.waitFor(() => expect(d.host.steps).toHaveLength(1));
  });

  it('a slider with the keys shows what the layer is after an undo; only one held down keeps its own value', async () => {
    const d = layeredDoc();
    const p = panelOn(d.host);
    const s = p.$('.ly-opacity'), f = p.$('.ly-figure');
    s.focus();
    s.value = '70';
    s.fire('input');
    expect(s.value).toBe('70');
    s.fire('change');
    await vi.waitFor(() => expect(d.host.steps).toHaveLength(1));
    expect(stackOfDoc(d.host).layers[1]!.opacity).toBe(0.7);
    expect((globalThis as unknown as { document: { activeElement: unknown } }).document.activeElement).toBe(s);
    await soon();
    await d.host.undo();
    expect([s.value, f.value]).toEqual(['100', '100%']);
    s.fire('pointerdown');
    s.value = '30';
    s.fire('input');
    await d.host.edit('Claude', [api.setLayer('tex-3', 'layer-2', { opacity: 0.9 })]);
    expect([s.value, f.value]).toEqual(['30', '30%']);
  });

  it('a drag begun while the step of the one before is still under way keeps its preview', async () => {
    const d = layeredDoc();
    const p = panelOn(d.host, { hold: true });
    const s = p.$('.ly-opacity');
    const drag = (v: string): void => {
      s.fire('pointerdown');
      s.value = v;
      s.fire('input');
    };
    drag('60');
    s.fire('pointerup');
    s.fire('change');
    drag('20');
    p.free();
    await vi.waitFor(() => expect(d.host.steps).toHaveLength(1));
    await soon();
    expect(p.log.previews.at(-1)).toEqual({ texture: 'tex-3', layer: 'layer-2', patch: { opacity: 0.2 } });
    expect(s.value).toBe('20');
    s.fire('pointerup');
    s.fire('change');
    await vi.waitFor(() => expect(p.log.previews.at(-1)).toBeNull());
    expect(stackOfDoc(d.host).layers[1]!.opacity).toBe(0.2);
  });
});

describe('Start Layers', () => {
  /** A new design as it opens: no texture list in its companion. */
  const fresh = () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'New') as never, { companion: api.EMPTY_COMPANION as never });
    const steps: string[] = [];
    return {
      steps,
      get design() { return doc.design as unknown as api.Design; },
      get companion() { return doc.companion as unknown as api.Companion; },
      // As the worker does: the game's own picture is put in.
      async edit(label: string, edits: readonly api.Edit[]) {
        const given = edits.map((e) => (e.op === 'startStack' ? api.startStack(e.args[0] as string, { sources: { [e.args[0] as string]: api.libraryTexturePng(3)! } }) : e));
        doc.apply(api.commandOfEdits(given, label) as never);
        steps.push(label);
      },
    };
  };

  it('is offered on every game texture of a new design and works, and is gray with core\'s reason on the hull material', async () => {
    const h = fresh();
    expect(h.companion.surface).toBeUndefined();
    const p = panelOn(h);
    for (const t of api.surfaceOf(h.design, h.companion).textures) {
      p.view.chosen = t.id;
      p.panel.refresh();
      const start = p.$('[data-action="start"]');
      expect(start.hidden, t.name).toBe(false);
      expect(p.$('.ly-title').textContent).toBe(t.name);
      if (t.place!.slot === 1) {
        expect(start.disabled).toBe(true);
        expect(start.title).toMatch(/^Slot 1 shows the hull material, which has no picture to paint on/);
        expect(p.$('.ly-empty').textContent).toBe(start.title);
        expect(await p.panel.startLayers()).toBe(false);
        expect(p.log.status.splice(0)).toEqual([start.title]);
        continue;
      }
      expect(start.disabled, t.name).toBe(false);
      // Its picture becomes the design's own: the panel doesn't say that nothing changes.
      expect(p.$('.ly-empty').textContent).toBe(T.panel.plainGame(t.name));
      expect(start.title).toBe(T.panel.startTipGame);
      expect(await p.panel.startLayers(), t.name).toBe(true);
      p.panel.refresh();
      expect(p.el.querySelectorAll('.ly-row')).toHaveLength(2);
    }
    expect(h.steps).toHaveLength(14);
    expect(p.log.status).toEqual([]);
  });

  it('on a picture of the design says the ship stays as it is', () => {
    const d = layeredDoc({ plain: true });
    const p = panelOn(d.host);
    expect(p.$('.ly-empty').textContent).toBe(T.panel.plain('Panel'));
    expect(p.$('[data-action="start"]').title).toBe(T.panel.startTip);
  });
});

describe('the list by keyboard', () => {
  it('is a listbox: arrows, Home and End pick, Enter renames, Space shows and hides, Delete deletes, and the view gets the other keys', async () => {
    const d = layeredDoc();
    await d.host.edit('Add', [api.addLayer('tex-3', { kind: 'paint', name: 'Top' })]);
    const p = panelOn(d.host, { deletes: (e) => e.code === 'Delete' });
    const list = p.$('.ly-list');
    expect([list.getAttribute('role'), list.tabIndex, p.row(0).getAttribute('role')]).toEqual(['listbox', 0, 'option']);
    const picked = (): string => {
      const on = p.el.querySelectorAll('.ly-row').filter((r) => r.getAttribute('aria-selected') === 'true');
      expect(on).toHaveLength(1);
      expect(list.getAttribute('aria-activedescendant')).toBe(on[0]!.id);
      return on[0]!.querySelector('.ly-name')!.textContent;
    };
    const press = (code: string, o: Record<string, unknown> = {}): boolean => {
      let kept = false;
      list.fire('keydown', { code, target: list, stopPropagation: () => (kept = true), ...o });
      return kept;
    };
    expect(picked()).toBe('Top');
    expect(press('ArrowDown')).toBe(true);
    expect(picked()).toBe('Paint');
    press('End');
    expect(picked()).toBe('Panel');
    press('ArrowDown');
    expect(picked()).toBe('Panel');
    press('Home');
    expect(picked()).toBe('Top');
    press('Space');
    await vi.waitFor(() => expect(layers(d.host)[2]![1]).toBe(false));
    press('Delete');
    await vi.waitFor(() => expect(layers(d.host)).toHaveLength(2));
    press('Enter');
    expect(p.el.querySelector('input.rename')).not.toBeNull();
    // A shortcut of the view, a chord, and keys typed in the rename box are not the list's.
    expect(press('KeyG')).toBe(false);
    expect(press('ArrowDown', { ctrlKey: true })).toBe(false);
    expect(press('Delete', { target: p.el.querySelector('input.rename') })).toBe(false);
    expect(layers(d.host)).toHaveLength(2);
  });
});

describe('what is drawn and scrolled', () => {
  it('a pick scrolls nothing', () => {
    const d = layeredDoc();
    const p = panelOn(d.host);
    const scrolled: string[] = [];
    for (const e of [p.el, ...p.el.all()]) (e as unknown as { scrollIntoView(): void }).scrollIntoView = () => void scrolled.push(e.className);
    p.view.chosen = null;
    p.panel.refresh();
    p.view.chosen = 'tex-3';
    p.panel.refresh();
    expect(scrolled).toEqual([]);
    expect('reveal' in ({} as LayersDeps)).toBe(false);
  });

  it('thumbnails of many layers are drawn a few at a time', async () => {
    const d = layeredDoc({ w: 64, h: 64 });
    for (let i = 0; i < 12; i++) await d.host.edit('x', [api.addLayer('tex-3', { kind: 'image', png: pictureBytes(64, 64, i) })]);
    const later: (() => void)[] = [];
    let t = 0;
    const p = panelOn(d.host, { schedule: (run) => void later.push(run), now: () => (t += 3) });
    const drawn = (): number => p.el.querySelectorAll('canvas').length;
    expect(drawn()).toBeGreaterThan(0);
    expect(drawn()).toBeLessThan(6);
    for (let n = 0; n < 20 && later.length; n++) later.shift()!();
    expect(drawn()).toBe(14);
  });
});

/** A document with three layers, Top picked, as the opacity box sees it. */
async function threeLayers() {
  const d = layeredDoc();
  await d.host.edit('Add', [api.addLayer('tex-3', { kind: 'paint', name: 'Top' })]);
  await d.host.edit('Paint at 62', [api.setLayer('tex-3', 'layer-2', { opacity: 0.62 })]);
  d.host.steps.length = 0;
  return d;
}
const opacities = (h: LayersHost): number[] => stackOfDoc(h).layers.map((l) => l.opacity);
const keys = (): unknown => (globalThis as unknown as { document: { activeElement: unknown } }).document.activeElement;

describe('a typed opacity lands on the layer it was typed for', () => {
  /** The user clicks into the box of the layer picked (Paint, the second row): its keys, and what the box shows. */
  const into = (p: ReturnType<typeof panelOn>, text?: string): FakeEl => {
    p.row(1).fire('click');
    const f = p.$('.ly-figure');
    f.fire('focus');
    f.focus();
    if (text !== undefined) {
      f.value = text;
      f.fire('input');
    }
    return f;
  };
  const out = (f: FakeEl): void => {
    f.blur();
    f.fire('blur');
  };

  it('Paint gets what was typed for it, when the eye of Top is clicked and the box loses the keys after', async () => {
    const d = await threeLayers();
    const p = panelOn(d.host);
    const f = into(p, '40');
    p.row(0).querySelector('.ly-eye')!.click();
    out(f);
    await vi.waitFor(() => expect(d.host.steps).toHaveLength(2));
    expect(layers(d.host).map((l) => l.slice(0, 3))).toEqual([['Panel', true, 1], ['Paint', true, 0.4], ['Top', false, 1]]);
    expect(d.host.steps.sort()).toEqual([T.steps.hide('Top'), T.steps.opacity('Paint')].sort());
  });

  it('and the same when the box loses the keys before the eye is clicked, as a browser does it', async () => {
    const d = await threeLayers();
    const p = panelOn(d.host);
    const f = into(p, '40');
    out(f);
    p.row(0).querySelector('.ly-eye')!.click();
    await vi.waitFor(() => expect(d.host.steps).toHaveLength(2));
    expect(opacities(d.host)).toEqual([1, 0.4, 1]);
  });

  it('nothing typed: the eye of another layer, then leaving the box, changes no opacity', async () => {
    const d = await threeLayers();
    const p = panelOn(d.host);
    const f = into(p);
    p.row(0).querySelector('.ly-eye')!.click();
    out(f);
    await soon(5);
    expect(opacities(d.host)).toEqual([1, 0.62, 1]);
    expect(d.host.steps).toEqual([T.steps.hide('Top')]);
  });

  it('nothing typed: Delete Layer, then leaving the box, deletes the layer and changes no opacity', async () => {
    const d = await threeLayers();
    const p = panelOn(d.host);
    const f = into(p);
    p.$('[data-action="delete"]').click();
    out(f);
    await soon(5);
    expect(d.host.steps).toEqual([T.steps.remove('Paint')]);
    expect(opacities(d.host)).toEqual([1, 1]);
  });

  it('nothing typed: a layer set by someone else while the box has the keys stays as it was set', async () => {
    const d = await threeLayers();
    const p = panelOn(d.host);
    const f = into(p);
    await d.host.edit('Claude', [api.setLayer('tex-3', 'layer-2', { opacity: 0.2 })]);
    expect(f.value).toBe('62%');
    out(f);
    await soon(5);
    expect(opacities(d.host)[1]).toBe(0.2);
    expect(d.host.steps).toEqual(['Claude']);
  });

  it('Esc drops what was typed', async () => {
    const d = await threeLayers();
    const p = panelOn(d.host);
    const f = into(p, '40');
    f.fire('keydown', { code: 'Escape' });
    out(f);
    await soon(5);
    expect(d.host.steps).toEqual([]);
    expect(f.value).toBe('62%');
  });

  it('a texture row picked instead: it goes to the layer it was typed for, in its texture', async () => {
    const d = await threeLayers();
    const p = panelOn(d.host);
    const f = into(p, '40');
    p.view.chosen = 'tex-1';
    p.panel.refresh();
    out(f);
    await vi.waitFor(() => expect(d.host.steps).toEqual([T.steps.opacity('Paint')]));
    expect(opacities(d.host)).toEqual([1, 0.4, 1]);
  });

  it('the layer deleted meanwhile: nothing is made, and nothing is said', async () => {
    const d = await threeLayers();
    const p = panelOn(d.host);
    const f = into(p, '40');
    await d.host.edit('Gone', [api.removeLayer('tex-3', 'layer-2')]);
    out(f);
    await soon(5);
    expect(d.host.steps).toEqual(['Gone']);
    expect(p.log.status).toEqual([]);
  });

  it('another design opened: it is not given to the layer of the same id there', async () => {
    const d = await threeLayers();
    const other = await threeLayers();
    const p = panelOn(d.host);
    const f = into(p, '40');
    p.view.host = other.host;
    p.panel.refresh();
    out(f);
    await soon(5);
    expect([d.host.steps, other.host.steps]).toEqual([[], []]);
    expect(opacities(other.host)).toEqual([1, 0.62, 1]);
  });
});

describe('Delete and Space belong to the list while it has the keys', () => {
  const press = (p: ReturnType<typeof panelOn>, code: string): { kept: boolean; prevented: boolean } => {
    const r = { kept: false, prevented: false };
    const list = p.$('.ly-list');
    list.fire('keydown', { code, target: list, stopPropagation: () => (r.kept = true), preventDefault: () => (r.prevented = true) });
    return r;
  };

  it("clicked, the list leaves Home to the view and keeps the arrows", async () => {
    const p = panelOn((await threeLayers()).host);
    mouse.on = p.$('.ly-list');
    expect(['Home', 'ArrowDown', 'ArrowUp'].map((c) => press(p, c).kept)).toEqual([false, true, true]);
  });

  it('Delete on the opacity slider that was clicked means the layer, and no part; reached with Tab it is the slider\'s', async () => {
    const d = await threeLayers();
    const p = panelOn(d.host, { deletes: (e) => e.code === 'Delete' });
    p.row(1).fire('click');
    const s = p.$('.ly-opacity');
    const del = (): boolean => {
      let kept = false;
      p.el.fire('keydown', { code: 'Delete', target: s, stopPropagation: () => (kept = true) });
      return kept;
    };
    expect(del()).toBe(false);
    mouse.on = s;
    expect(del()).toBe(true);
    await vi.waitFor(() => expect(layers(d.host).map((l) => l[0])).toEqual(['Panel', 'Top']));
  });

  it('a click on an eye gives the list the keys, so Delete means the layer shown as picked', async () => {
    const d = await threeLayers();
    const p = panelOn(d.host, { deletes: (e) => e.code === 'Delete' });
    (globalThis as unknown as { document: { activeElement: unknown } }).document.activeElement = null;
    p.row(1).querySelector('.ly-eye')!.click();
    expect(keys()).toBe(p.$('.ly-list'));
    await soon(5);
    expect(press(p, 'Delete').kept).toBe(true);
    await vi.waitFor(() => expect(layers(d.host).map((l) => l[0])).toEqual(['Panel', 'Top']));
  });

  it.each(['a slider drag', 'a slider dragged and brought back', 'a blend change by pointer', 'a figure typed and Enter', 'a figure typed and Esc'])('after %s the list has the keys, so Delete means the layer shown as picked', async (how) => {
    const d = await threeLayers();
    const p = panelOn(d.host, { deletes: (e) => e.code === 'Delete' });
    p.row(1).fire('click');
    const [s, f, b] = [p.$('.ly-opacity'), p.$('.ly-figure'), p.$('.ly-blend')];
    if (how.startsWith('a slider')) {
      s.focus();
      s.fire('pointerdown');
      s.value = '30';
      s.fire('input');
      if (how === 'a slider drag') {
        s.fire('pointerup');
        s.fire('change');
      } else {
        // Back where it was: a page makes no change event of that.
        s.value = '62';
        s.fire('input');
        s.fire('pointerup');
      }
    } else if (how === 'a blend change by pointer') {
      // Keys pressed there before don't count: the pointer made this one.
      b.focus();
      b.fire('keydown', { code: 'ArrowDown' });
      b.fire('pointerdown');
      b.value = 'multiply';
      b.fire('change');
    } else {
      f.focus();
      f.fire('focus');
      f.value = '40';
      f.fire('input');
      f.fire('keydown', { code: how.endsWith('Esc') ? 'Escape' : 'Enter' });
    }
    await soon(5);
    expect(keys()).toBe(p.$('.ly-list'));
    expect(opacities(d.host)[1]).toBe(how === 'a slider drag' ? 0.3 : how.endsWith('Enter') ? 0.4 : 0.62);
    expect(press(p, 'Delete').kept).toBe(true);
    await vi.waitFor(() => expect(layers(d.host).map((l) => l[0])).toEqual(['Panel', 'Top']));
  });

  it('a click on the slider\'s handle that changes nothing leaves the slider its keys, so the arrow keys fine-tune it', async () => {
    const d = await threeLayers();
    const p = panelOn(d.host);
    p.row(1).fire('click');
    const s = p.$('.ly-opacity');
    s.focus();
    s.fire('pointerdown');
    s.fire('pointerup');
    await soon(5);
    expect(keys()).toBe(s);
    s.value = '61';
    s.fire('input');
    s.fire('change');
    await soon(5);
    expect(keys()).toBe(s);
    expect(opacities(d.host)[1]).toBe(0.61);
    expect(d.host.steps).toHaveLength(1);
  });

  it('a blend chosen by key keeps the menu, so the next arrow key steps the same layer\'s blend', async () => {
    const d = await threeLayers();
    const p = panelOn(d.host);
    p.row(1).fire('click');
    const b = p.$('.ly-blend');
    // A choice by pointer first: the keys pressed after it count again.
    b.fire('pointerdown');
    b.focus();
    for (const to of ['multiply', 'screen']) {
      b.fire('keydown', { code: 'ArrowDown' });
      b.value = to;
      b.fire('change');
      await soon(5);
      expect(keys(), to).toBe(b);
      expect(layers(d.host).map((l) => l[3]), to).toEqual(['normal', to, 'normal']);
    }
  });

  it('a blend menu opened by key and then chosen with the mouse counts as chosen by pointer, so the list gets the keys', async () => {
    // The open popup takes the mouse itself: the page gets no pointer press on the menu, only the change, long after the key that opened it.
    let now = 1000;
    const clock = vi.spyOn(Date, 'now').mockImplementation(() => now);
    const d = await threeLayers();
    const p = panelOn(d.host);
    p.row(1).fire('click');
    const b = p.$('.ly-blend');
    b.focus();
    b.fire('keydown', { code: 'Space' });
    now += 3000;
    b.value = 'multiply';
    b.fire('change');
    await soon(5);
    clock.mockRestore();
    expect(keys()).toBe(p.$('.ly-list'));
    expect(layers(d.host).map((l) => l[3])).toEqual(['normal', 'multiply', 'normal']);
  });

  it('the arrow keys keep the slider', async () => {
    const d = await threeLayers();
    const p = panelOn(d.host);
    const s = p.$('.ly-opacity');
    s.focus();
    s.value = '99';
    s.fire('input');
    s.fire('change');
    await soon(5);
    expect(keys()).toBe(s);
  });

  it('where the Delete Layer and eye buttons are gray, Delete and Space do nothing, say the same reason, and are still the list\'s', async () => {
    const d = layeredDoc();
    const e = d.host.companion.surface!;
    const id = Object.keys(e.stacks!)[0]!;
    // Layers this version can't use.
    const lost = { ...d.host, companion: { ...d.host.companion, surface: { ...e, stacks: { [id]: { ...e.stacks![id]!, unknown: {} } } } } as never } as typeof d.host;
    const p = panelOn(lost, { deletes: (e) => e.code === 'Delete' });
    expect(p.$('[data-action="delete"]').disabled).toBe(true);
    expect(p.panel.available('delete')).toBe(TEXT.surface.layers.why.unknown);
    for (const code of ['Delete', 'Space']) {
      expect(press(p, code), code).toEqual({ kept: true, prevented: true });
      expect(p.log.status.pop(), code).toBe(TEXT.surface.layers.why.unknown);
    }
    await soon(5);
    expect(p.log.asked).toEqual([]);
    expect(lost.steps).toEqual([]);
  });
});

describe('a held slider', () => {
  it('is dropped when another design opens: nothing is previewed on the new one, and no step is made there', async () => {
    const d = await threeLayers();
    const other = await threeLayers();
    const p = panelOn(d.host);
    const s = p.$('.ly-opacity');
    s.fire('pointerdown');
    s.value = '60';
    s.fire('input');
    expect(p.log.previews.at(-1)).toMatchObject({ patch: { opacity: 0.6 } });
    p.view.host = other.host;
    p.panel.refresh();
    expect(p.log.previews.at(-1)).toBeNull();
    const shown = p.log.previews.length;
    // The hand is still down: it moves on, and the layer of the same id in the new design is not touched.
    s.value = '30';
    s.fire('input');
    expect(p.log.previews.length).toBe(shown);
    expect([s.value, p.$('.ly-figure').value]).toEqual(['100', '100%']);
    s.fire('pointerup');
    s.fire('change');
    await soon(5);
    expect([d.host.steps, other.host.steps]).toEqual([[], []]);
    expect(opacities(other.host)).toEqual([1, 0.62, 1]);
  });
});

describe('Ctrl+Z while edits wait', () => {
  it('undo waits its turn: settled() answers only after every edit asked for before it is made', async () => {
    const d = await threeLayers();
    const p = panelOn(d.host, { hold: true });
    p.row(0).querySelector('.ly-eye')!.click();
    p.row(1).querySelector('.ly-eye')!.click();
    let done = false;
    void p.panel.settled().then(() => (done = true));
    await soon(5);
    expect(done).toBe(false);
    p.free();
    await p.panel.settled();
    expect(d.host.steps).toHaveLength(2);
    expect(done).toBe(true);
    // The undo that came after takes back the newest, the second eye.
    await d.host.undo();
    expect(layers(d.host).map((l) => l[1])).toEqual([true, true, false]);
  });
});

describe('the list\'s menus', () => {
  it('are placed from the list\'s own corner, and the page\'s CSS makes that the corner they are measured from', async () => {
    const d = await threeLayers();
    const p = panelOn(d.host);
    const w = globalThis.window as unknown as Record<string, unknown>;
    w.addEventListener = w.removeEventListener = () => undefined;
    // The list stands at 900, 500 in the window, under the palette.
    p.el.getBoundingClientRect = () => ({ left: 900, top: 500, right: 1120, bottom: 900, width: 220, height: 400 });
    Object.assign(p.el, { clientWidth: 220, clientHeight: 400 });
    // The menu has no size here, so nothing moves it back inside the list.
    const doc = globalThis.document as unknown as { createElement(t: string): FakeEl };
    const make = doc.createElement;
    doc.createElement = (t) => Object.assign(make(t), { offsetWidth: 0, offsetHeight: 0 });
    p.row(1).fire('contextmenu', { clientX: 960, clientY: 640 });
    const menu = p.el.querySelector('.floating-menu')!;
    expect(menu.parent).toBe(p.el);
    expect([menu.style.left, menu.style.top]).toEqual(['60px', '140px']);
    // An absolute box is placed from its nearest positioned ancestor: that has to be the list, not the whole column.
    const css = readFileSync(fileURLToPath(new URL('../index.html', import.meta.url)), 'utf8');
    expect(css).toMatch(/\.floating-menu \{ position: absolute;/);
    expect(css.match(new RegExp(`#${p.el.id} \\{([^}]*)\\}`))![1]).toMatch(/position: relative/);
  });
});
