// SPDX-License-Identifier: MIT
// The cards of the open texture and of the strip that is kept lit (surface/sheets/texture-card.ts, strip-card.ts), and the lines
// on the strip's picture (strip-picture.ts).
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TEXT } from '../src/shared/text';
import type { SheetsDeps } from '../src/renderer/surface/sheets/form';
import { StripCard } from '../src/renderer/surface/sheets/strip-card';
import { stripLines } from '../src/renderer/surface/sheets/strip-picture';
import { TextureCard } from '../src/renderer/surface/sheets/texture-card';
import { bandsOf, litFaces, selectionOf } from '../src/renderer/surface/use-faces';
import { areaWords, holdsWords } from '../src/renderer/surface/use-words';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { layeredDoc } from './helpers/layers-harness';
import { sampleUse } from './helpers/trim-use';
import { rigDesign, rigHost, rigOpen, ROW_COMPANION } from './helpers/uv-rig';

vi.mock('../src/renderer/icons', () => ({ icon: () => new FakeEl('svg') }));

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => (dom = installFakeDom()));
afterEach(() => dom.restore());

const settle = (): Promise<void> => new Promise((r) => setTimeout(r, 0));
const t = TEXT.surface.column.texture, s = TEXT.surface.column.strip, u = TEXT.surface.use;

/** The rig's texture tex-1 with strips in the notes. */
const KEPT = { ...api.EMPTY_COMPANION, surface: { ...ROW_COMPANION.surface!, textures: [{ ...ROW_COMPANION.surface!.textures[0]!, trim: { size: [64, 256], pxPerFt: 16, bands: [{ id: 'band-1', name: 'Strip 1', top: 0, bottom: 64 }, { id: 'band-2', name: 'Strip 2', top: 80, bottom: 96 }, { id: 'band-3', name: 'Strip 3', top: 112, bottom: 240 }], boxes: [{ id: 'box-4', name: 'Piece 1', rect: [8, 244, 16, 10] }] } }] } } as unknown as api.Companion;

/** Both cards over texture tex-1, which the core answers `use` for. Edits are written down and not made. */
async function world(use: api.TrimUse, companion: api.Companion = ROW_COMPANION, o: Partial<SheetsDeps> = {}) {
  const host = rigHost(rigDesign().d, companion);
  host.use = use;
  const sent: { label: string; edits: readonly api.Edit[] }[] = [], picked: (readonly api.UvSelection[])[] = [], opened: string[] = [], shown: Uint8Array[] = [];
  let faces: api.UvSelection[] = [];
  const { open, sheets } = rigOpen(host, 'tex-1', {
    commit: async (label, edits) => (sent.push({ label, edits }), true),
    faces: () => faces, pick: (x) => void picked.push(x), openPicture: (id) => void opened.push(id),
    ...o,
  });
  const texture = new TextureCard(sheets, open), strip = new StripCard(sheets, open, (x) => void shown.push(x));
  await settle();
  const [a, b] = [texture.element, strip.element] as unknown as [FakeEl, FakeEl];
  const button = (el: FakeEl, text: string): FakeEl | undefined => el.querySelectorAll('button').find((x) => x.textContent === text);
  /** The strip's facts, by their names. */
  const facts = (): Record<string, string> => {
    const [names, values] = [b.querySelectorAll('dt'), b.querySelectorAll('dd')];
    return Object.fromEntries(names.map((x, i) => [x.textContent, values[i]!.textContent]));
  };
  return { host, open, texture, strip, sent, picked, opened, shown, a, b, button, facts, pick: (x: api.UvSelection[]) => ((faces = x), texture.redraw(), strip.redraw()) };
}
type World = Awaited<ReturnType<typeof world>>;
const labels = (el: FakeEl): string[] => el.querySelectorAll('.sc-acts').flatMap((x) => x.querySelectorAll('button')).map((x) => x.textContent);
const lines = (el: FakeEl): string[] => el.querySelectorAll('p').map((x) => x.textContent);

describe("the open texture's card", () => {
  it('shows a guess as one, and keeps it in one step', async () => {
    const use = sampleUse(), w = await world(use);
    expect(w.a.querySelector('.is')!.textContent).toBe('Hull');
    expect(lines(w.a)).toEqual([t.found(holdsWords(3, 1))]);
    expect(labels(w.a)).toEqual([t.use, t.notTrim, t.pickAll, t.startLayers]);
    w.button(w.a, t.use)!.click();
    expect(w.sent).toEqual([{ label: TEXT.surface.sheets.picture.steps.use, edits: [api.setTrimBands('tex-1', bandsOf(use))] }]);
    expect(w.opened).toEqual([]);
  });

  it('says so once they are kept, and shows the guess again when that is undone', async () => {
    const w = await world(sampleUse());
    const step = async (c: api.Companion, use: api.TrimUse): Promise<void> => {
      Object.assign(w.host, { companion: c, mark: `${w.host.mark}+`, use });
      w.open.stepped();
      w.texture.redraw();
      await settle();
    };
    await step(KEPT, sampleUse({ from: 'notes' }));
    expect(lines(w.a)).toEqual([t.kept(holdsWords(3, 1))]);
    expect(labels(w.a)).toEqual([t.edit, t.pickAll, t.startLayers]);
    w.button(w.a, t.edit)!.click();
    expect(w.opened).toEqual(['tex-1']);
    await step(ROW_COMPANION, sampleUse());
    expect(lines(w.a)).toEqual([t.found(holdsWords(3, 1))]);
  });

  it('Not a Trim Sheet puts the guess away, and the texture is a picture', async () => {
    const w = await world(sampleUse());
    w.button(w.a, t.notTrim)!.click();
    expect(lines(w.a)).toEqual([t.picture(3, areaWords(97, 'm'))]);
    expect(labels(w.a)).toEqual([t.use, t.pickAll, t.startLayers]);
    // There is no guess to keep now, so the strips are drawn by hand.
    w.button(w.a, t.use)!.click();
    expect([w.opened, w.sent]).toEqual([['tex-1'], []]);
  });

  it('Pick All Its Faces picks them, and has nothing to pick where no face shows it', async () => {
    const use = sampleUse(), w = await world(use);
    w.button(w.a, t.pickAll)!.click();
    expect(w.picked).toEqual([selectionOf(use, null)]);
    const none = await world(sampleUse({ sheet: false, places: [], faces: 0, parts: 0, area: 0, faceRows: new Int32Array(), storedRows: new Int32Array() }));
    expect(lines(none.a)).toEqual([t.unused]);
    const all = none.button(none.a, t.pickAll)!;
    expect([all.disabled, all.title]).toEqual([true, t.unused]);
  });

  it('a button that is gray says why', async () => {
    const shared = { ...ROW_COMPANION, surface: { ...ROW_COMPANION.surface!, textures: [{ ...ROW_COMPANION.surface!.textures[0]!, place: { slot: 0, rect: [0, 0, 8, 8] } }] } } as unknown as api.Companion;
    const w = await world(sampleUse({ sheet: false, places: [] }), shared);
    const use = w.button(w.a, t.use)!;
    expect([use.disabled, use.title]).toEqual([true, TEXT.surface.sheets.picture.shared]);
  });

  it('puts lettering on the picked faces, and asks for some first', async () => {
    const d = layeredDoc();
    await d.host.edit('Text', [api.addLayer('tex-3', { kind: 'text', text: { text: 'ONE' } } as never)]);
    const host = Object.assign(rigHost(d.host.design, d.host.companion), { use: sampleUse({ sheet: false, places: [] }) });
    const sent: { label: string; edits: readonly api.Edit[] }[] = [];
    let faces: api.UvSelection[] = [];
    const { open, sheets } = rigOpen(host, 'tex-3', { faces: () => faces, commit: async (label, edits) => (sent.push({ label, edits }), true) });
    const card = new TextureCard(sheets, open), el = card.element as unknown as FakeEl;
    await settle();
    expect(labels(el)).toEqual([t.use, t.pickAll, t.place, t.decal]);
    const button = (text: string): FakeEl => el.querySelectorAll('button').find((x) => x.textContent === text)!;
    expect([button(t.place).disabled, button(t.place).title]).toEqual([true, TEXT.surface.sheets.pickFaces]);
    faces = [{ part: host.design.parts[0]!.id, faces: [0] }];
    card.redraw();
    for (const x of [t.place, t.decal]) button(x).click();
    await settle();
    const steps = TEXT.surface.sheets.steps;
    expect(sent).toEqual([
      { label: steps.place('Panel'), edits: [api.applyTexture(faces, 'tex-3', { projection: 'fit', sources: {} })] },
      { label: steps.decal('Panel'), edits: [api.placeDecal('tex-3', { faces }, { sources: {} })] },
    ]);
  });
});

describe("the lit strip's card", () => {
  const held = async (place: string, use = sampleUse()): Promise<World> => {
    const w = await world(use);
    w.open.hold({ place });
    return w;
  };
  const heading = (w: World): string => w.b.querySelector('.gh')!.text();

  it('says the facts of a strip at true size', async () => {
    const w = await held('band-1');
    expect(heading(w)).toBe(TEXT.surface.sheets.picture.stripName(1) + u.kinds.walls);
    expect(w.facts()).toEqual({
      [s.onShip]: s.share(areaWords(64, 'm'), 66),
      [s.onPicture]: s.rows(0, 63, 64),
      [s.atTrueSize]: s.high('1.22 m'),
      [s.faces]: s.about('1.22 m', false),
      [s.laid]: u.laid.trueSize,
    });
  });

  it('says between which heights, and how much larger than drawn', async () => {
    const w = await held('band-2');
    expect(heading(w)).toBe(TEXT.surface.sheets.picture.stripName(2) + u.and(u.kinds.doors, u.kindsAfter.walls));
    expect(w.facts()).toEqual({
      [s.onShip]: s.share(areaWords(31, 'm'), 32),
      [s.onPicture]: s.rows(80, 95, 16),
      [s.atTrueSize]: s.high('0.30 m'),
      [s.faces]: s.between('0.30', '2.13 m', false),
      [s.laid]: [u.laid.partly, s.larger('1.6')].join(s.comma),
    });
  });

  it.each([[14, s.asDrawn], [32, s.smaller('2.0')], [1, s.larger('16')]] as const)('laid at %d px a foot on a sheet of 16', async (px, words) => {
    const use = sampleUse(), places = use.places.map((p) => (p.id === 'band-2' ? { ...p, scale: [px, px] as const } : p));
    expect((await held('band-2', { ...use, places })).facts()[s.laid]).toBe([u.laid.partly, words].join(s.comma));
  });

  it('leaves out the true size where the scale is not known, and the share under 1%', async () => {
    const use = sampleUse({ pxPerFt: null, area: 9700 });
    const facts = (await held('band-1', use)).facts();
    expect(facts[s.atTrueSize]).toBeUndefined();
    expect(facts[s.onShip]).toBe(s.shareUnder(areaWords(64, 'm')));
  });

  it('says that no face shows a strip, and offers nothing to look at', async () => {
    const w = await held('band-3');
    expect(heading(w)).toBe(TEXT.surface.sheets.picture.stripName(3) + u.none);
    expect(w.facts()).toEqual({ [s.onShip]: u.none, [s.onPicture]: s.rows(112, 239, 128), [s.atTrueSize]: s.high('2.44 m') });
    expect([s.show, s.pick, s.rename].map((x) => w.button(w.b, x)!.disabled)).toEqual([true, true, false]);
    expect(w.b.querySelector('.sc-rooms')).toBeNull();
    expect(w.b.text()).not.toMatch(/NaN|Infinity/);
  });

  it('says of one piece how often it is laid, and of all of them on how many parts', async () => {
    const w = await held('box-4');
    expect(heading(w)).toBe(TEXT.surface.sheets.picture.pieceName(1) + u.kinds.furniture);
    expect(w.facts()).toEqual({ [s.onShip]: s.pieceLaid(2) + s.comma + areaWords(2, 'm'), [s.onPicture]: s.pieceSize(16, 10) });
    // Two pieces, one of them laid once: the row of all pieces stands for the islands of both.
    const use = sampleUse(), piece = use.places[3]!, faceRows = use.faceRows.slice();
    faceRows[7 * 4] = 4;
    const two = { ...use, faceRows, places: [...use.places.slice(0, 3), { ...piece, faces: 1, area: 1 }, { ...piece, id: 'box-5', name: 'Piece 2', rect: [30, 244, 8, 8] as const, faces: 1, area: 1 }] };
    const all = await world(two);
    all.open.hold({ place: null, islands: [5, 6] });
    expect(heading(all)).toBe(u.pieces(2));
    expect(all.facts()).toEqual({ [s.onShip]: s.share(areaWords(2, 'm'), 2), [s.laid]: s.piecesOn(u.pieces(2), 1) });
    expect(all.button(all.b, s.rename)).toBeUndefined();
    // A spot of the picture that is on no piece has no card.
    all.open.hold({ place: null, islands: [0] });
    expect(all.b.children).toEqual([]);
  });

  it('a room lights alone, and a second click lights all; the doors stand beside the rooms', async () => {
    const use = sampleUse(), w = await held('band-2', use);
    const rooms = (): FakeEl[] => w.b.querySelector('.sc-rooms')!.querySelectorAll('button');
    expect(rooms().map((b) => b.text())).toEqual([s.doors + areaWords(21, 'm'), `Bridge${areaWords(10, 'm')}`]);
    rooms()[1]!.click();
    expect([...w.open.lit()!]).toEqual([0, 0, 0, 1, 0, 0, 0, 0]);
    expect(rooms().map((b) => b.classList.contains('on'))).toEqual([false, true]);
    rooms()[1]!.click();
    expect([...w.open.lit()!]).toEqual([...litFaces(use, { place: 'band-2' }, null)]);
    rooms()[0]!.click();
    expect([...w.open.lit()!]).toEqual([0, 0, 0, 0, 1, 1, 0, 0]);
  });

  it('its buttons show the faces, pick them, and go to the next strip', async () => {
    const use = sampleUse(), w = await held('band-1', use);
    const lit = litFaces(use, { place: 'band-1' }, null);
    w.button(w.b, s.show)!.click();
    expect(w.shown.map((x) => [...x])).toEqual([[...lit]]);
    w.button(w.b, s.pick)!.click();
    expect(w.picked).toEqual([selectionOf(use, lit)]);
    const [up, down, close] = w.b.querySelector('.gh-acts')!.querySelectorAll('button');
    down!.click();
    expect(w.open.held).toEqual({ place: 'band-2' });
    up!.click();
    expect(w.open.held).toEqual({ place: 'band-1' });
    close!.click();
    expect([w.open.held, w.b.children]).toEqual([null, []]);
  });

  it('is gone while something is picked, and there again after', async () => {
    const w = await held('band-1');
    w.pick([{ part: 1, faces: [0] }]);
    expect(w.b.children).toEqual([]);
    w.pick([]);
    expect(heading(w)).toContain(u.kinds.walls);
  });

  it('stays as it is while the pointer is over another strip', async () => {
    const w = await held('band-1');
    const facts = w.b.querySelector('.sc-facts');
    w.open.point({ place: 'band-2' });
    expect(w.b.querySelector('.sc-facts')).toBe(facts);
  });

  it('the name is typed in the heading: Enter keeps it, and Esc puts the old one back', async () => {
    const w = await held('band-1', sampleUse({ from: 'notes' }));
    const field = (): FakeEl | null => w.b.querySelector('.sc-name');
    const rename = (): void => w.button(w.b, s.rename)!.click();
    rename();
    expect([field()!.value, w.b.querySelector('.gh')!.hidden]).toEqual(['', true]);
    // A step meanwhile leaves the field, and what is typed.
    field()!.value = 'Base';
    w.strip.redraw();
    expect(field()!.value).toBe('Base');
    field()!.fire('keydown', { key: 'Escape' });
    expect([field(), w.b.querySelector('.gh')!.hidden, w.sent]).toEqual([null, false, []]);
    // Left as it was, it is no step.
    rename();
    field()!.fire('blur');
    expect(w.sent).toEqual([]);
    rename();
    field()!.value = 'Baseboard';
    field()!.fire('keydown', { key: 'Enter' });
    await settle();
    expect(w.sent).toHaveLength(1);
    const bands = (w.sent[0]!.edits[0]!.args[1] as api.TrimBandsInput).bands;
    expect(bands.map((b) => b.name)).toEqual(['Baseboard', 'Strip 2', 'Strip 3']);
  });

  it('a sheet that Drydock draws has its names in its form', async () => {
    const w = await held('band-1', sampleUse({ from: 'notes', drawn: true }));
    const rename = w.button(w.b, s.rename)!;
    expect([rename.disabled, rename.title]).toEqual([true, TEXT.surface.sheets.picture.drawnSheet]);
  });
});

describe("the lines on a strip's picture", () => {
  it('start in the first copy of the picture, without the line that it runs on across', () => {
    const use = sampleUse();
    const lines = stripLines(use, litFaces(use, { place: 'band-1' }, null), 0);
    // Three faces of four lines, less the one between the first two, on both sides.
    expect(lines.length / 4).toBe(10);
    const x = [...lines].filter((_, i) => i % 2 === 0), y = [...lines].filter((_, i) => i % 2 === 1);
    // The second face is laid from 1 to 2 along the strip, and the third from 0.5 to 2.5.
    expect([Math.min(...x), Math.max(...x)]).toEqual([0, 160]);
    expect([Math.min(...y), Math.max(...y)]).toEqual([0, 64]);
  });

  it('count from the top of the strip', () => {
    const use = sampleUse(), y = [...stripLines(use, litFaces(use, { place: 'band-2' }, 0), 80)].filter((_, i) => i % 2 === 1);
    expect([Math.min(...y), Math.max(...y)]).toEqual([0, 16]);
  });
});
