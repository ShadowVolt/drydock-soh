// SPDX-License-Identifier: MIT
// A finished picture as a trim sheet: the strips marked on it by hand, on the pane's own picture, and faces laid on them. The rows
// they are laid from are in uv-editing.test.ts. The core's answers stand in here (its own tests are in rust/src/texture/sheets); what is asked of it is the real edits.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TEXT } from '../src/shared/text';
import { formatLength } from '../src/renderer/units';
import { KEYMAP } from '../src/shared/keys';
import type { SheetsDeps } from '../src/renderer/surface/sheets/form';
import { bestLines, bestNow, forgetBest, mapBest, mapFaces, mapping, noteMapped, renameStrip, stripsOn, tryAnother, whyNoRun } from '../src/renderer/surface/sheets/strips';
import { TrimPicture, whyNoTrim } from '../src/renderer/surface/sheets/trim-picture';
import { bandsOf as foundBands } from '../src/renderer/surface/use-faces';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { sampleUse } from './helpers/trim-use';

const core = vi.hoisted(() => ({ propose: null as unknown, info: null as unknown, best: [] as unknown[], asked: [] as unknown[][], tall: { stripFt: 2, tallestFt: 0, faces: [] } as unknown, on: [] as unknown }));
vi.mock('@drydock-soh/core/api', async (real) => ({
  ...(await real<typeof api>()),
  trimOf: () => core.info,
  proposeTrim: () => {
    if (!core.propose) throw new Error('nothing to go by');
    return core.propose;
  },
  bestStrips: (...a: unknown[]) => (core.asked.push(a), core.best[((a[4] as api.BestOptions).attempt ?? 0) % core.best.length]),
  tooTall: () => core.tall,
  stripsOfFaces: () => core.on,
}));
vi.mock('../src/renderer/icons', () => ({ icon: () => new FakeEl('svg') }));

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => {
  dom = installFakeDom();
  Object.assign(core, { propose: null, info: null, best: [], asked: [], tall: { stripFt: 2, tallestFt: 0, faces: [] }, on: [] });
  Object.assign(mapping, { flip: false, turn: false, lay: 'proportions', taper: 'auto', leaveTextured: true, last: null });
  mapping.ticks.clear();
  forgetBest();
});
afterEach(() => dom.restore());

const t = TEXT.surface.sheets;
const FACES: api.UvSelection[] = [{ part: 1, faces: [0, 1] }];

/** A design whose texture tex-1 is a 100 x 100 picture, and a host that takes setTrimBands as core does: an id for each new one. */
function world(trim?: api.TrimBands) {
  const sent: { label: string; edits: readonly api.Edit[] }[] = [], amended: { version: number; edits: readonly api.Edit[] }[] = [], said: string[] = [], asked: string[] = [];
  let answer = 0, closed = 0, refits = 0, n = 9, view: TrimPicture | null = null, found: api.TrimUse | null = null;
  const surface = (x?: api.TrimBands) => ({ ...api.EMPTY_COMPANION, surface: { textures: [{ id: 'tex-1', name: 'Walls', source: { slot: 5 }, depth: 'auto', dither: false, repeats: true, place: { slot: 5 }, ...(x ? { trim: x } : {}) }], pins: [0, 1], repeatSize: null } }) as unknown as api.Companion;
  const host = {
    design: api.newDesign('spacecraft', 'T'), companion: surface(trim), lastVersion: 1 as number | null, lastStepVersion: 1 as number | null,
    amend: async (version: number, _label: string, edits: readonly api.Edit[]) => (amended.push({ version, edits }), (host.lastVersion = host.lastStepVersion = version + 1), null),
  };
  const deps = {
    host: () => host as never, chosen: () => 'tex-1', choose: () => undefined, status: (x: string) => void said.push(x), units: () => 'ft' as const,
    commit: async (label: string, edits: readonly api.Edit[]) => {
      sent.push({ label, edits });
      host.lastVersion = host.lastStepVersion = host.lastVersion! + 1;
      for (const e of edits) {
        if (e.op !== 'setTrimBands') continue;
        const b = e.args[1] as api.TrimBandsInput | null;
        if (!b) {
          host.companion = surface();
          continue;
        }
        host.companion = surface({ ...b, bands: b.bands.map((x) => ({ ...x, id: x.id ?? `band-${++n}` })), ...(b.boxes ? { boxes: b.boxes.map((x) => ({ ...x, id: x.id ?? `box-${++n}` })) } : {}) } as api.TrimBands);
      }
      view?.refresh();
      return true;
    },
    sources: async () => ({}), faces: () => FACES, ask: async (m: string) => (asked.push(m), answer),
    picture: () => ({ url: 'blob:x', size: [100, 100] as const, rect: null }),
    keymap: () => KEYMAP, emulate: () => false, deletes: (e: { code: string }) => e.code === 'Delete', close: () => void closed++,
    found: () => found, hand: () => false, refit: () => void refits++, changed: () => undefined,
  };
  const open = async () => {
    // The pane: its picture fills the stand-in's 100 x 100 box, and the two rows have the bar and the line.
    const root = new FakeEl('div');
    const [w, h] = found?.size ?? [100, 100];
    view = new TrimPicture(deps as never, 'tex-1', { toPx: (uv) => [uv[0] * w, (1 - uv[1]) * h], toUv: (px) => [px[0] / w, 1 - px[1] / h] }, root as never);
    root.append(view.bar as never, view.say as never);
    view.start();
    await new Promise((r) => setTimeout(r, 0));
    const port = root.querySelector('.trim-picture')!;
    // The stand-in's box is 100 x 100 at 0, 0, so a pixel of the screen is one of the picture.
    const press = async (from: [number, number], to: [number, number]) => {
      const e = (x: [number, number]) => ({ button: 0, shiftKey: false, ctrlKey: false, metaKey: false, altKey: false, clientX: x[0], clientY: x[1], pointerId: 1, target: port });
      port.fire('pointerdown', e(from));
      port.fire('pointermove', e(to));
      port.fire('pointerup', e(to));
      await new Promise((r) => setTimeout(r, 0));
    };
    const button = (text: string): FakeEl | undefined => root.all().find((b) => b.tagName === 'button' && b.textContent === text);
    return { view, root, port, press, button };
  };
  return { host, deps: deps as unknown as SheetsDeps, sent, amended, said, asked, open, answer: (x: number) => (answer = x), closed: () => closed, refits: () => refits, find: (u: api.TrimUse | null) => (found = u) };
}
const bandsOf = (e: readonly api.Edit[]) => (e[0]!.args[1] as api.TrimBandsInput).bands;
const two: api.TrimBands = { size: [100, 100], pxPerFt: 32, bands: [{ id: 'band-1', name: 'Wall', top: 0, bottom: 40 }, { id: 'band-2', name: 'Skirting', top: 40, bottom: 50 }], boxes: [{ id: 'box-1', name: 'Vent', rect: [10, 60, 20, 20] }] };
const info = (faces: number) => ({ drawn: false, size: [100, 100], pxPerFt: 32, problem: null, strips: [{ id: 'band-1', name: 'Wall', kind: 'strip', rect: [0, 0, 100, 40], heightFt: 1.25, widthFt: 3, faces, off: 0 }, { id: 'band-2', name: 'Skirting', kind: 'strip', rect: [0, 40, 100, 10], heightFt: 0.3, widthFt: 3, faces: 0, off: 0 }] });

describe('strips marked on a picture', () => {
  it('shows what Drydock proposes and changes nothing until it is taken', async () => {
    core.propose = { from: 'faces', bands: two, faces: 214, used: 200, across: 14, tiled: 0 };
    const w = world(), x = await w.open();
    const say = x.root.querySelector('.tp-say')!.text();
    expect(say).toContain(t.picture.fromFaces(2, 1, '200', 200));
    expect(say).toContain(t.picture.leftOut('14', 14));
    expect(x.root.querySelectorAll('.tp-mark')).toHaveLength(3);
    expect(w.sent).toEqual([]);
    x.button(t.picture.use)!.click();
    await new Promise((r) => setTimeout(r, 0));
    expect(w.sent).toEqual([{ label: t.picture.steps.use, edits: [api.setTrimBands('tex-1', two)] }]);
    expect(x.root.querySelectorAll('.tp-mark')).toHaveLength(3);
  });

  it('on a found sheet it starts with the strips found, and asks for no others', async () => {
    const u = sampleUse();
    const w = world();
    w.find(u);
    // Core would have others.
    core.propose = { from: 'picture', bands: two, faces: 0, used: 0, across: 0, tiled: 0 };
    const x = await w.open();
    expect(x.root.querySelector('.tp-say')!.text()).toContain(t.picture.fromFaces(3, 1, '7', 7));
    expect(x.view.places.map((p) => [p.id, p.kind, p.rect])).toEqual(u.places.map((p) => [p.id, p.kind, p.rect]));
    x.button(t.picture.use)!.click();
    await new Promise((r) => setTimeout(r, 0));
    expect(w.sent).toEqual([{ label: t.picture.steps.use, edits: [api.setTrimBands('tex-1', foundBands(u))] }]);
  });

  it("with nothing found it looks at the picture's colors", async () => {
    core.propose = { from: 'picture', bands: two, faces: 0, used: 0, across: 0, tiled: 0 };
    const w = world(), x = await w.open();
    expect(x.root.querySelector('.tp-say')!.text()).toContain(t.picture.fromPicture(2, 1));
    // Clear puts them away, and the first strip is drawn by hand.
    x.button(t.picture.clear)!.click();
    expect(x.root.querySelectorAll('.tp-mark')).toHaveLength(0);
    await x.press([5, 10], [9, 40]);
    expect(bandsOf(w.sent[0]!.edits)).toEqual([{ name: t.picture.stripName(1), top: 10, bottom: 40 }]);
  });

  it('undo while it is open shows the strips as they are then', async () => {
    const w = world(two), x = await w.open();
    const before = w.host.companion;
    await x.press([90, 40], [90, 45]);
    expect(x.view.places[0]!.rect).toEqual([0, 0, 100, 45]);
    w.host.companion = before;
    x.view.refresh();
    expect(x.view.places[0]!.rect).toEqual([0, 0, 100, 40]);
    expect(x.root.querySelectorAll('.tp-mark')).toHaveLength(3);
  });

  it('Fit and Home put the picture back at its place, and the marks lie on the picture', async () => {
    const w = world(two), x = await w.open();
    x.button(t.picture.fit)!.click();
    x.port.fire('keydown', { code: 'Home' });
    expect(w.refits()).toBe(2);
    expect(x.root.querySelector('.tp-marks')!.style).toMatchObject({ left: '0px', top: '0px', width: '100px', height: '100px' });
  });

  it('presses that slide the picture and the wheel go on to the pane', async () => {
    const w = world(two), x = await w.open();
    let stopped = 0;
    const e = (button: number) => ({ button, shiftKey: false, ctrlKey: false, metaKey: false, altKey: false, clientX: 50, clientY: 20, pointerId: 1, target: x.port, stopPropagation: () => void stopped++ });
    x.port.fire('pointerdown', e(1));
    expect(stopped).toBe(0);
    x.port.fire('pointerdown', e(0));
    expect(stopped).toBe(1);
  });

  it('a drag makes a strip, a step each, and its name is typed in place', async () => {
    const w = world(), x = await w.open();
    await x.press([5, 10], [9, 40]);
    await x.press([5, 60], [9, 30]);
    expect(w.sent.map((s) => s.label)).toEqual([t.picture.steps.addStrip, t.picture.steps.addStrip]);
    expect(bandsOf(w.sent[1]!.edits).map((b) => [b.name, b.top, b.bottom])).toEqual([[t.picture.stripName(1), 10, 40], [t.picture.stripName(2), 40, 60]]);
    const name = x.root.querySelector('[data-name="band-11"]')!;
    expect((document as unknown as { activeElement: unknown }).activeElement).toBe(name);
    name.value = 'Pipes';
    name.fire('change');
    await new Promise((r) => setTimeout(r, 0));
    expect(bandsOf(w.sent[2]!.edits)[1]).toMatchObject({ id: 'band-11', name: 'Pipes' });
    x.port.fire('keydown', { code: 'Delete' });
    await new Promise((r) => setTimeout(r, 0));
    expect(bandsOf(w.sent[3]!.edits).map((b) => b.name)).toEqual([t.picture.stripName(1)]);
    // The last one gone, the texture is a plain one again.
    x.root.querySelector('[data-name="band-10"]')!.fire('focus');
    x.port.fire('keydown', { code: 'Delete' });
    await new Promise((r) => setTimeout(r, 0));
    expect(w.sent[4]!.edits).toEqual([api.setTrimBands('tex-1', null)]);
    x.port.fire('keydown', { code: 'Escape' });
    expect(w.closed()).toBe(1);
  });

  it('with Piece in hand a drag makes a box, on a strip too', async () => {
    const w = world(two), x = await w.open();
    x.button(t.picture.tools.piece)!.click();
    await x.press([50, 5], [70, 25]);
    expect((w.sent[0]!.edits[0]!.args[1] as api.TrimBandsInput).boxes!.at(-1)).toEqual({ name: t.picture.pieceName(1), rect: [50, 5, 20, 20] });
  });

  it('a moved edge moves no face: it says how many lie on the strip, and fits them again from where it was', async () => {
    core.info = info(12);
    const w = world(two), x = await w.open();
    // The edge that Wall and Skirting share.
    await x.press([90, 40], [90, 45]);
    expect(w.sent[0]!.edits.map((e) => e.op)).toEqual(['setTrimBands']);
    expect(bandsOf(w.sent[0]!.edits).map((b) => [b.top, b.bottom])).toEqual([[0, 45], [45, 50]]);
    expect(x.root.querySelector('.tp-say')!.text()).toContain(t.picture.loose('12', 12, ['Wall']));
    x.button(t.picture.fitAgain)!.click();
    await new Promise((r) => setTimeout(r, 0));
    expect(w.sent[1]).toEqual({ label: t.picture.steps.fit, edits: [api.refitStrip('tex-1', 'band-1', { was: [0, 0, 100, 40] })] });
    expect(x.button(t.picture.fitAgain)).toBeUndefined();
  });

  it('while the strips are first set up nothing is said of faces, until one was mapped', async () => {
    core.info = info(12);
    const w = world(), x = await w.open();
    await x.press([5, 10], [9, 40]);
    await x.press([90, 40], [90, 45]);
    expect(x.button(t.picture.fitAgain)).toBeUndefined();
    noteMapped(w.host, 'tex-1');
    core.info = { ...info(12), strips: [{ ...info(12).strips[0]!, id: 'band-10' }] };
    await x.press([90, 45], [90, 50]);
    expect(x.button(t.picture.fitAgain)).toBeDefined();
  });

  it('a texture that Drydock draws, and the hull material, say why not', () => {
    const w = world();
    expect(whyNoTrim(w.host, 'tex-1')).toBeNull();
    expect(whyNoTrim(w.host, null)).toBe(t.picture.pickTexture);
    const [tex] = w.host.companion.surface!.textures;
    w.host.companion = { ...w.host.companion, surface: { ...w.host.companion.surface!, textures: [{ ...tex!, place: { slot: 5, rect: [0, 0, 50, 50] } }] } };
    expect(whyNoTrim(w.host, 'tex-1')).toBe(t.picture.shared);
  });
});

describe('faces laid on them', () => {
  it('Map lays as the row of three is set, and asks before it cuts faces too tall for true size', async () => {
    const w = world(two);
    await mapFaces(w.deps, 'tex-1', 'band-1');
    expect(w.sent[0]!.edits).toEqual([api.mapToStrip(FACES, 'tex-1', 'band-1', { flip: false, turn: false, lay: 'proportions' })]);
    Object.assign(mapping, { lay: 'fit', taper: 'both' });
    await mapFaces(w.deps, 'tex-1', 'band-1');
    expect(w.sent.pop()!.edits[0]!.args[3]).toEqual({ flip: false, turn: false, lay: 'fit' });
    mapping.lay = 'true';
    core.tall = { stripFt: 2, tallestFt: 8, faces: [{ part: 1, faces: [1] }] };
    w.answer(1);
    expect(await mapFaces(w.deps, 'tex-1', 'band-1')).toBe(false);
    expect(w.sent).toHaveLength(1);
    expect(w.asked[0]).toBe(t.strips.cutAsk(1, 'Wall', formatLength(2, 'ft'), formatLength(8, 'ft')));
    w.answer(0);
    await mapFaces(w.deps, 'tex-1', 'band-1');
    expect(w.sent[1]!.edits[0]!.args[3]).toMatchObject({ lay: 'true', cut: true });
  });

  it('the best strips: the ticked ones take part, it says once what it did, and Try Another takes its place', async () => {
    const got = (strip: string, others: boolean) => ({ faces: 214, strips: [{ strip, faces: 200 }, { strip: 'band-2', faces: 14 }], none: [{ part: 3, faces: [1, 2] }], textured: 30, pinned: 0, others });
    core.best = [got('band-1', true), got('band-1', false)];
    const w = world(two), before = w.host.design;
    await mapBest(w.deps, 'tex-1');
    // Pieces start without a tick.
    expect(w.sent[0]!.edits[0]!.args[2]).toEqual({ strips: ['band-1', 'band-2'], leaveTextured: true, flip: false, lay: 'proportions' });
    expect(w.said).toEqual([t.strips.laid('214', 214, 2, '2', 2)]);
    const list = () => ((b) => (b ? bestLines(b).join('\n') : ''))(bestNow(w.host as never, 'tex-1'));
    expect(list()).toContain('Wall 200, Skirting 14');
    expect(list()).toContain(t.strips.textured('30', 30));
    w.host.design = api.newDesign('spacecraft', 'After');
    // The window draws the panel anew at the step, before the amend has answered.
    const { amend } = w.host;
    w.host.amend = async (...a: Parameters<typeof amend>) => {
      w.host.lastStepVersion = a[0] + 1;
      list();
      return amend(...a);
    };
    expect(await tryAnother(w.deps)).toBe(true);
    expect(w.amended[0]).toMatchObject({ version: 2 });
    expect(core.asked[1]![0]).toBe(before);
    expect((core.asked[1]![4] as api.BestOptions).attempt).toBe(1);
    expect(w.sent).toHaveLength(1);
    expect(await tryAnother(w.deps)).toBe(false);
    expect(w.said.at(-1)).toBe(t.strips.noOther);
    // Another step came after it.
    w.host.lastStepVersion = 99;
    await tryAnother(w.deps);
    expect(w.said.at(-1)).toBe(t.strips.noLastBest);
  });

  it('a picture of no known scale takes no best strips, and says what is missing', async () => {
    const { pxPerFt: _, ...bare } = two;
    const w = world(bare);
    expect(await mapBest(w.deps, 'tex-1')).toBe(false);
    expect(w.said).toEqual([t.strips.bestNoScale]);
  });

  it('the kinds of what lies on a picture', () => {
    expect(stripsOn(world(two).host, 'tex-1')!.strips.map((s) => s.kind)).toEqual(['strip', 'strip', 'piece']);
  });

  it('a strip is renamed in one step, which puts a found sheet in the notes; its own number again saves nothing', async () => {
    const u = sampleUse();
    const w = world();
    expect(await renameStrip(w.deps, 'tex-1', u, 'band-1', '  ')).toBe(false);
    expect(await renameStrip(w.deps, 'tex-1', u, 'band-1', t.picture.stripName(1))).toBe(false);
    expect(w.sent).toEqual([]);
    expect(await renameStrip(w.deps, 'tex-1', u, 'band-1', ' Baseboard ')).toBe(true);
    expect(w.sent).toEqual([{ label: t.picture.steps.rename('Baseboard'), edits: [api.setTrimBands('tex-1', foundBands(u, new Map([['band-1', 'Baseboard']])))] }]);
    // From the notes after that: the other names stay.
    expect(await renameStrip(w.deps, 'tex-1', u, 'box-4', 'Vent')).toBe(true);
    const now = w.sent[1]!.edits[0]!.args[1] as api.TrimBandsInput;
    expect([now.bands.map((b) => b.name), now.boxes!.map((b) => b.name)]).toEqual([['Baseboard', 'Strip 2', 'Strip 3'], ['Vent']]);
    // Emptied, it is called by its number again.
    const named = { ...u, places: u.places.map((p) => (p.id === 'band-1' ? { ...p, name: 'Baseboard' } : p)) };
    await renameStrip(w.deps, 'tex-1', named, 'band-1', '');
    expect(bandsOf(w.sent[2]!.edits)[0]!.name).toBe(t.picture.stripName(1));
  });

  it('Pick Run goes on from faces, not from whole parts', () => {
    expect(whyNoRun(FACES)).toBeNull();
    expect(whyNoRun([{ part: 1, faces: 'all' }])).toBe(t.strips.runNeedsFaces);
    expect(whyNoRun([])).toBe(t.strips.runNeedsFaces);
  });
});
