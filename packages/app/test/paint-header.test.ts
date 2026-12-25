// SPDX-License-Identifier: MIT
// The Surface header's Source | Game switch and Commit now (Surface C Task 18B), and what makes a sheet due: a real
// document stands behind them, so Commit now's one step and its gray are core's own.
import * as api from '@drydock-soh/core/api';
import { op, sectionsOf } from '@drydock-soh/core-rs';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TEXT } from '../src/shared/text';
import { CommitWatch } from '../src/renderer/surface/paint/commit-watch';
import { PaintHeader, type PaintHeaderDeps } from '../src/renderer/surface/paint/paint-header';
import { commitNow } from '../src/renderer/surface/paint/paint-screen';
import { SurfaceHeader } from '../src/renderer/surface/surface-header';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { layeredDoc, manyLayered, stackOfDoc, type LayeredDoc } from './helpers/layers-harness';

vi.mock('../src/renderer/icons', () => ({
  icon: (name: string) => Object.assign(new FakeEl('svg'), { dataset: { icon: name } }),
}));

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => (dom = installFakeDom()));
afterEach(() => dom.restore());

/** A watch over a document whose slices run when the test says. */
function watchOf(d: LayeredDoc, o: { batch?: number; sliceMs?: number } = {}) {
  const later: (() => void)[] = [];
  let t = 0;
  const w = new CommitWatch({ state: () => ({ design: d.host.design, companion: d.host.companion }), schedule: (run) => void later.push(run), now: () => (t += 1), ...o });
  return { w, later };
}

const deps = (o: Partial<PaintHeaderDeps> = {}): { d: PaintHeaderDeps; log: { modes: string[]; commits: number } } => {
  const log = { modes: [] as string[], commits: 0 };
  let mode: 'source' | 'game' = 'game';
  return {
    log,
    d: { has: () => true, mode: () => mode, setMode: (m) => (log.modes.push(m), (mode = m)), commit: () => ({ due: 0, busy: false, checking: false }), commitNow: () => void log.commits++, ...o },
  };
};

describe('the header\'s Source | Game group', () => {
  it('shows only while a texture is painted in layers, as a boxed group named by a label', () => {
    const none = new PaintHeader(deps({ has: () => false }).d);
    expect(none.elements.every((e) => e.hidden)).toBe(true);
    const x = deps();
    const h = new PaintHeader(x.d);
    expect(h.elements.every((e) => !e.hidden)).toBe(true);
    const group = h.elements[0]!;
    expect(group.className).toBe('hd-group');
    expect(group.querySelector('.seg-label')!.textContent).toBe(TEXT.surface.layers.header.sheet);
    expect(group.querySelector('.seg')!.getAttribute('aria-labelledby')).toBe('surface-header-sheet');
    expect((group as unknown as FakeEl).querySelectorAll('button').map((b) => b.textContent)).toEqual([TEXT.surface.layers.header.source, TEXT.surface.layers.header.game]);
  });

  it('Source and Game switch the view and make no step', async () => {
    const d = layeredDoc();
    const x = deps();
    const h = new PaintHeader(x.d);
    const [source, game] = (h.elements[0] as unknown as FakeEl).querySelectorAll('button');
    expect(game!.getAttribute('aria-pressed')).toBe('true');
    source!.click();
    expect(x.log.modes).toEqual(['source']);
    expect(source!.getAttribute('aria-pressed')).toBe('true');
    expect(game!.classList.contains('on')).toBe(false);
    game!.click();
    expect(x.log.modes).toEqual(['source', 'game']);
    expect(d.host.steps).toEqual([]);
    expect(source!.title).toBe(TEXT.surface.layers.header.sourceTip);
  });

  it('is part of the Surface header, after the groups it had, and follows the view', () => {
    const x = deps({ mode: () => 'source' });
    const base = {
      playing: () => false, setPlaying: () => undefined, state: () => 'live' as const, setState: () => undefined, onEffects: () => () => undefined,
      level: () => 'parts' as const, toggleLevel: () => undefined, openSelect: () => undefined,
    };
    const parent = new FakeEl('div');
    const plain = new SurfaceHeader(parent as never, base);
    const count = plain.element.children.length;
    plain.dispose();
    const withPaint = new SurfaceHeader(parent as never, { ...base, paint: x.d });
    expect(withPaint.element.children.length).toBe(count + 2);
    expect(withPaint.element.querySelector('[data-view="source"]')!.classList.contains('on')).toBe(true);
    withPaint.dispose();
  });
});

describe('Commit now', () => {
  it('is gray with its reason when every sheet matches its layers, and ready with its own words when one is due', () => {
    let due = 0;
    const x = deps({ commit: () => ({ due, busy: false, checking: false }) });
    const h = new PaintHeader(x.d);
    const b = h.elements[1]!.querySelector('button')!;
    expect(b.disabled).toBe(true);
    expect(b.title).toBe(TEXT.surface.layers.header.nothingTip);
    b.click();
    expect(x.log.commits).toBe(0);
    due = 2;
    h.refresh();
    expect(b.disabled).toBe(false);
    expect(b.title).toBe(TEXT.surface.layers.header.commitTip);
    b.click();
    expect(x.log.commits).toBe(1);
  });

  it('says it is working while it runs, and checking while the answer is worked out', () => {
    let s = { due: 1, busy: true, checking: false };
    const h = new PaintHeader(deps({ commit: () => s }).d);
    const b = h.elements[1]!.querySelector('button')!;
    expect(b.disabled).toBe(true);
    expect(b.getAttribute('aria-busy')).toBe('true');
    expect(b.title).toBe(TEXT.surface.layers.header.committingTip);
    expect(b.textContent).toBe(TEXT.surface.layers.header.committing);
    s = { due: 0, busy: false, checking: true };
    h.refresh();
    expect(b.disabled).toBe(false);
    expect(b.title).toBe(TEXT.surface.layers.header.checkingTip);
    expect(b.textContent).toBe(TEXT.surface.layers.header.commit);
  });

  it('makes one step for every sheet that is due, and none when nothing is', async () => {
    const d = layeredDoc();
    const say: [string, string | undefined][] = [];
    const { w } = watchOf(d);
    w.update();
    expect([...w.due]).toEqual([]);
    expect(await commitNow({ host: () => d.host as never, due: () => w.due, status: (t, k) => void say.push([t, k]) })).toBe(false);
    expect(say).toEqual([[TEXT.surface.layers.commit.nothing, undefined]]);
    expect(d.host.steps).toEqual([]);
    // A layer added: the sheet is behind, and one Commit now draws it.
    await d.host.edit('Fill', [api.addLayer('tex-3', { kind: 'fill', fill: { rgba: [9, 99, 9, 255] } })]);
    w.update();
    expect([...w.due]).toEqual(['tex-3']);
    say.length = 0;
    expect(await commitNow({ host: () => d.host as never, due: () => w.due, status: (t, k) => void say.push([t, k]) })).toBe(true);
    expect(d.host.steps).toEqual(['Fill', TEXT.surface.layers.commit.step]);
    expect(say.map((x) => x[0])).toEqual([TEXT.surface.layers.commit.working(1), expect.stringMatching(/^The sheet of Panel shows its layers now\./)]);
    w.update();
    expect([...w.due]).toEqual([]);
    // One undo step: undo brings the sheet back, and the sheet is due again.
    await d.host.undo();
    w.update();
    expect([...w.due]).toEqual(['tex-3']);
    expect(stackOfDoc(d.host).layers).toHaveLength(3);
  });
});

describe('Commit now with more to it', () => {
  const said = () => {
    const say: [string, string | undefined, string | undefined][] = [];
    return { say, status: (t: string, k?: string, title?: string) => void say.push([t, k, title]) };
  };
  /** A watch whose far answers come from core when the test lets them, as the worker's do. */
  const watching = (d: LayeredDoc) => {
    const held: (() => void)[] = [];
    const asked: (readonly string[])[] = [];
    const w = new CommitWatch({
      state: () => ({ design: d.host.design, companion: d.host.companion }),
      // The answer is worked out when it is asked for, as the worker does, and comes when the test lets it: one that comes after a step is about the design before it.
      ask: (ids) => new Promise((done) => {
        asked.push(ids);
        const said = ids.filter((id) => api.commitDue(d.host.design, d.host.companion, id));
        held.push(() => done(said));
      }),
    });
    return { w, held, asked };
  };
  const gradient = { kind: 'linear' as const, from: [0, 0, 0] as const, to: [3, 0, 0] as const, colors: [{ rgba: [255, 0, 0, 255] as const }, { rgba: [0, 0, 255, 255] as const }] as const };

  it.each([['each on its own slot', false], ['on one shared sheet', true]])('one press draws every sheet that is due, as one step: three textures %s', async (_, pack) => {
    const d = manyLayered(3, pack);
    for (const id of ['tex-1', 'tex-2', 'tex-3']) await d.host.edit('Fill', [api.addLayer(id, { kind: 'fill', fill: { rgba: [200, 30, 30, 255] } })]);
    const { w } = watching(d);
    w.update();
    expect([...w.due]).toEqual(['tex-1', 'tex-2', 'tex-3']);
    const s = said();
    expect(await commitNow({ host: () => d.host as never, due: () => w.due, status: s.status as never })).toBe(true);
    w.update();
    expect([...w.due]).toEqual([]);
    expect(d.host.steps.filter((x) => x === TEXT.surface.layers.commit.step)).toHaveLength(1);
    expect(s.say[0]![0]).toBe(TEXT.surface.layers.commit.working(3));
    expect(s.say.at(-1)![0]).toMatch(/^The sheets of pic 1, pic 2 and pic 3 show their layers now\./);
    await d.host.undo();
    w.update();
    expect([...w.due]).toEqual(['tex-1', 'tex-2', 'tex-3']);
  });

  it('a gradient is due until it is committed, by core\'s answer, and the last answer stands until the next comes', async () => {
    const d = layeredDoc({ w: 64, h: 64 });
    await d.host.edit('Gradient', [api.addLayer('tex-3', { kind: 'fill', fill: gradient as never })]);
    const { w, held, asked } = watching(d);
    w.update();
    expect(asked).toEqual([['tex-3']]);
    expect([[...w.due], w.checking]).toEqual([[], true]);
    held.shift()!();
    await vi.waitFor(() => expect(w.checking).toBe(false));
    expect([...w.due]).toEqual(['tex-3']);
    await commitNow({ host: () => d.host as never, due: () => w.due, status: () => undefined });
    w.update();
    expect([[...w.due], w.checking]).toEqual([['tex-3'], true]);
    held.shift()!();
    await vi.waitFor(() => expect(w.checking).toBe(false));
    expect([...w.due]).toEqual([]);
    // An answer about the design before a step is dropped.
    await d.host.edit('Fade', [api.setLayer('tex-3', 'layer-2', { opacity: 0.5 })]);
    w.update();
    const late = held.shift()!;
    await d.host.undo();
    w.update();
    held.shift()!();
    await vi.waitFor(() => expect(w.checking).toBe(false));
    late();
    await new Promise((r) => setTimeout(r, 0));
    expect([...w.due]).toEqual([]);
  });

  it('a texture whose layers can\'t be read is not due, keeps no other from being drawn, and is named', async () => {
    const d = manyLayered(2);
    for (const id of ['tex-1', 'tex-2']) await d.host.edit('Fill', [api.addLayer(id, { kind: 'fill', fill: gradient as never })]);
    const e = d.host.companion.surface!;
    const { [Object.keys(e.pixels!)[0]!]: _lost, ...pixels } = e.pixels!;
    const bare = { ...d.host.companion, surface: { ...e, pixels } } as api.Companion;
    const w = new CommitWatch({ state: () => ({ design: d.host.design, companion: bare }) });
    w.update();
    expect([...w.due]).toEqual(['tex-2']);
    const s = said();
    const edit = async (label: string, edits: readonly api.Edit[]) => api.commandOfEdits(edits, label).run(d.host.design as never, bare as never).change;
    expect(await commitNow({ host: () => ({ design: d.host.design, companion: bare, edit }) as never, due: () => w.due, status: s.status as never })).toBe(true);
    expect(s.say.at(-1)![0]).toMatch(/^The sheet of pic 2 shows its layers now\..* pic 1 keeps the sheet it had, as a layer file isn't loaded/);
  });

  it('says what core says of the sheets drawn, as a save does', async () => {
    const s = said();
    const notes = ['The sheet of Hull shows its layers now.', 'Hull is 1,200 bytes over the compressed size planned for it.', 'Some faces a layer\'s mask names are gone from Hull.'];
    const edit = async () => ({ kind: 'design', notes, warnings: [] });
    expect(await commitNow({ host: () => ({ edit }) as never, due: () => new Set(['tex-3']), status: s.status as never })).toBe(true);
    expect(s.say.at(-1)).toEqual([notes.join(' '), 'note', notes.join('; ')]);
  });
});

describe('what is due', () => {
  it('works out which sheets are behind their layers as core does', async () => {
    const d = layeredDoc({ w: 300, h: 200 });
    const { w, later } = watchOf(d);
    w.update();
    expect(w.checking).toBe(false);
    expect(later).toHaveLength(0);
    for (const edit of [api.setLayer('tex-3', 'layer-2', { opacity: 0.5 }), api.setLayer('tex-3', 'layer-2', { visible: false })]) {
      await d.host.edit('x', [edit]);
      w.update();
      expect([...w.due]).toEqual(api.uncommittedTextures(d.host.design, d.host.companion));
    }
  });

  it('makes the hashes ready a few tiles at a time, over several slices, and answers when they are', () => {
    const d = layeredDoc({ w: 640, h: 640 });
    // As a page holds a design it has just opened: its tiles are its own, hashed by no one.
    const entry = d.host.companion.surface!;
    const fresh = op('mirror.load', { file: api.saveDesign(d.host.design), sections: sectionsOf(d.host.companion), pixels: entry.pixels!, images: entry.unsaved ?? {} });
    let t = 0;
    const later: (() => void)[] = [];
    const w = new CommitWatch({ state: () => ({ design: fresh.design, companion: fresh.companion }), schedule: (run) => void later.push(run), now: () => (t += 1), sliceMs: 4, batch: 8 });
    w.update();
    // 100 tiles of the picture layer, 8 a call, about 4 calls a slice.
    expect(w.checking).toBe(true);
    let slices = 0;
    while (later.length && slices < 100) {
      later.shift()!();
      slices++;
    }
    expect(w.checking).toBe(false);
    expect(slices).toBeGreaterThan(2);
    expect([...w.due]).toEqual([]);
  });
});
