// SPDX-License-Identifier: MIT
// The Surface tab's palette panel (Surface A Task 5): the textures list's rows, the slots list (collapsed at first),
// the meters, and the actions, each one step through the host: a texture dropped on picked faces, a rename, a merge
// after one confirm (and core's sentence when refused), and Pack carrying the texture list's source images (pre-flight
// ruling F3: the app hands core the sources, never repacking from images already reduced).
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { grouped } from '../src/renderer/status-budget';
import { textureRows } from '../src/renderer/surface/texture-rows';
import { areaWords, holdsWords } from '../src/renderer/surface/use-words';
import { slotRows } from '../src/renderer/surface/slot-rows';
import { meterLevel, meters } from '../src/renderer/surface/meters';
import { rememberedRow } from '../src/renderer/surface/chosen-texture';
import { PalettePanel, atlasTarget, proportionsLine, rowMenu, commitPlaced, droppedPicture, dropFaces, applyToFaces, packNow, renameTo, replaceEdit, slotEdit, sourcesById, type PaletteDeps } from '../src/renderer/surface/palette-panel';
import { PaletteFollower } from '../src/renderer/surface/surface-workspace';
import { refreshOnce } from '../src/renderer/surface/refresh-hold';
import { gameTerms, slotMenu } from '../src/renderer/surface/slot-rows';
import type { ImageViewOpen } from '../src/renderer/surface/image-view';
import type { ImageSource } from '../src/renderer/surface/image-source';
import { viewFaces } from '../src/shared/view-faces';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
// Test-only deep import: a small PNG for a palette slot.
import { encodePng } from '../../../tools/test/png';
import { withPalette } from '../../../tools/test/designs';
import { questions } from '../src/shared/questions';

/** The face as the panel's drop finds it. */
const stateFaceOf = (d: api.Design, part: number, face: number): { state: number; face: number; sameInEvery: boolean } | null | undefined => {
  const f = questions.drawnFaces({ design: d, companion: api.EMPTY_COMPANION }, part, [face])[0];
  return f ? (f.state === null ? undefined : { state: f.state, face: f.face, sameInEvery: f.sameInEvery }) : null;
};

type Slot = api.PaletteReport['slots'][number];
const slot = (n: number, o: Partial<Slot> = {}): Slot => ({ slot: n, pinned: n < 2, holds: 'free', ids: [], size: null, depth: null, faces: 0, bytes: 0, ...o });

const VIEWABLE: ImageSource = { kind: 'file', file: 'textures/x.png' };

/** A palette: plates on slot 9 of their own, a sign on the sheet in 10, a library floor on 3; slots 0 and 1 pinned. */
const REPORT: api.PaletteReport = {
  textures: [
    { id: 'tex-1', name: 'Hull plates', kind: 'image', repeats: true, place: { slot: 9 }, faces: 12, area: 60, strips: 0, pieces: 0, found: false, bytes: 262_144, noSource: false },
    { id: 'tex-2', name: 'Deck sign', kind: 'image', repeats: false, place: { slot: 10, rect: [0, 0, 128, 32] }, faces: 2, area: 4, strips: 0, pieces: 0, found: false, bytes: 4_096, noSource: false },
    { id: 'tex-3', name: 'Floor', kind: 'library', repeats: true, place: { slot: 3 }, faces: 6, area: 30, strips: 0, pieces: 0, found: false, bytes: 0, noSource: false },
  ],
  slots: Array.from({ length: 15 }, (_, n) =>
    n === 0 ? slot(0, { holds: 'library', faces: 40 })
      : n === 3 ? slot(3, { holds: 'library', ids: ['tex-3'], faces: 6 })
        : n === 9 ? slot(9, { holds: 'texture', ids: ['tex-1'], size: [512, 512], depth: 8, faces: 12, bytes: 262_144 })
          : n === 10 ? slot(10, { holds: 'sheet', ids: ['tex-2'], size: [256, 64], depth: 1, faces: 2, bytes: 4_096 })
            : slot(n),
  ),
  used: 4,
  memory: { bytes: 41_000_000, limit: 120_000_000, share: 41 / 120 },
  compressed: { rule: 'v2', limit: 14_000_000, ceiling: 28_000_000, zlib: 13_000_000, v2: 12_600_000, v2Bound: 13_500_000, v2Estimate: 12_600_000, codec: 'zstd', ok: true, percent: 90, shown: 12_600_000, shownLimit: 14_000_000, reportError: false, caveat: '', exact: false } as never,
};

/** A host over a new design that records each edit; `refuse` makes the next edit fail with core's words. */
function host(companion: api.Companion = api.EMPTY_COMPANION) {
  const sent: { label: string; edits: api.Edit[] }[] = [];
  const plans: Record<string, Uint8Array>[] = [];
  let refuse: string | null = null;
  const h = {
    design: api.newDesign('spacecraft', 'Test'),
    companion,
    mark: 'm1',
    sent,
    plans,
    refuseNext(words: string) {
      refuse = words;
    },
    async edit(label: string, edits: readonly api.Edit[]) {
      if (refuse) {
        const err = Object.assign(new Error(refuse), { name: 'SohError' });
        refuse = null;
        throw err;
      }
      sent.push({ label, edits: [...edits] });
      return { kind: 'design', notes: [] } as unknown as api.ChangeEvent;
    },
    atlasAsked: [] as unknown[],
    async planAtlas(target: unknown, sources: Record<string, Uint8Array>) {
      h.atlasAsked.push({ target, sources });
      return { ok: true as const, plan: { textures: ['tex-2'], faces: 2, sheetPx: [64, 64], pxPerFt: 20, waste: 0.5, decodedBytes: 4096, compressedBytes: 900, freedSlots: [], tilingLost: [], refused: [], notes: [], thumb: new Uint8Array(4) } as never };
    },
    async planPack(sources: Record<string, Uint8Array>) {
      plans.push(sources);
      return { ok: true as const, plan: { before: REPORT, after: REPORT, freed: [4], sheets: [], reductions: [], apart: [], notes: [] } as never };
    },
    async libraryTexture() {
      return { ok: false as const, reason: 'missing' as const };
    },
    async previewImage() {
      return { ok: false as const, refused: 'no' };
    },
  };
  return h;
}

function deps(h: ReturnType<typeof host>, o: Partial<PaletteDeps> = {}): PaletteDeps & { said: [string, string | undefined][]; asked: string[]; unplaced: string[][]; kept: string[][] } {
  const said: [string, string | undefined][] = [];
  const asked: string[] = [];
  const unplaced: string[][] = [];
  const kept: string[][] = [];
  return {
    unplace: async (files) => void unplaced.push([...files]),
    keep: (files) => void kept.push([...files]),
    view: () => undefined,
    closeView: () => undefined,
    pixelsUrl: () => null,
    unplaced,
    kept,
    host: () => h as never,
    status: (t, k) => void said.push([t, k]),
    ask: async (m) => {
      asked.push(m);
      return 0;
    },
    readSources: async () => ({}),
    said,
    asked,
    ...o,
  };
}

describe('the palette panel', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  /** A panel in a fake page, over `h`, with parts `ids` picked in object mode. */
  function panel(h: ReturnType<typeof host>, ids: number[] = [], d: PaletteDeps = deps(h)): { p: PalettePanel; root: FakeEl } {
    const ctx = {
      session: { host: h },
      status: d.status,
      units: () => 'ft' as const,
      selection: { ids, setMany: () => undefined },
      view: { edit: { on: false, part: null, selection: null } },
    };
    const root = new FakeEl('div');
    const p = new PalettePanel(ctx as never, root as never, d);
    return { p, root };
  }

  it("the textures list shows each texture's place, its area on the ship and its cost", () => {
    const rows = textureRows(REPORT, 'ft');
    expect(rows.map((r) => r.place)).toEqual([TEXT.surface.place.own(9), TEXT.surface.place.sheet(10), TEXT.surface.place.own(3)]);
    expect(rows.map((r) => r.use)).toEqual([60, 4, 30].map((a) => areaWords(a, 'ft')));
    expect(rows[0]!.cost).toBe(TEXT.surface.cost(grouped(262_144)));
    expect(rows[2]!.cost).toBe(TEXT.surface.noCost);
    // The cost column is narrow in a narrow window: what a library texture costs is one short word that fits whole, and its tooltip says why.
    expect(TEXT.surface.noCost.length).toBeLessThanOrEqual(5);
    const shown = panel(host());
    shown.p.refresh(REPORT);
    expect(shown.root.querySelector('[data-texture="tex-3"]')!.querySelector('.cost')!.title).toBe(TEXT.surface.noCostTip);
    expect(shown.root.querySelector('[data-texture="tex-1"]')!.querySelector('.cost')!.title).toBe(TEXT.surface.cost(grouped(262_144)));
    // A texture no face uses yet says so.
    expect(textureRows({ textures: [{ ...REPORT.textures[0]!, place: null }] }, 'ft')[0]!.place).toBe(TEXT.surface.place.none);
    // A Picture whose faces run past its edge says so in its row (Task 6 re-review); the others say nothing.
    expect(textureRows({ textures: [{ ...REPORT.textures[1]!, place: { slot: 10 }, kindDiffers: true }] }, 'ft')[0]!.note).toBe(TEXT.surface.kindDiffers);
    expect(rows.map((r) => r.note)).toEqual([null, null, null]);
    // The panel draws a row a texture.
    const { p, root } = panel(host());
    p.refresh(REPORT);
    expect(root.querySelectorAll('.tex-row').map((r) => r.dataset.texture)).toEqual(['tex-1', 'tex-2', 'tex-3']);
    expect(root.querySelector('[data-texture="tex-2"]')!.text()).toContain(TEXT.surface.place.sheet(10));
  });

  it('a row says how much of the ship shows its texture and what strips it holds, and counts no faces', () => {
    const { p, root } = panel(host());
    const [sheet, sign, floor] = REPORT.textures;
    p.refresh({ ...REPORT, textures: [{ ...sheet!, area: 1406.2, strips: 6, pieces: 25, found: true }, { ...sign!, faces: 0, area: 0 }, floor!] });
    const said = (id: string): string => root.querySelector(`[data-texture="${id}"]`)!.querySelector('.faces')!.textContent;
    expect(said('tex-1')).toBe([areaWords(1406.2, 'ft'), holdsWords(6, 25)].join(TEXT.surface.use.comma));
    expect(said('tex-2')).toBe(TEXT.surface.use.notUsed);
    expect(said('tex-3')).toBe(areaWords(30, 'ft'));
    expect(root.querySelectorAll('.tex-row').map((r) => r.text()).join()).not.toContain(TEXT.surface.faces(12));
  });

  it('a texture that only walked spaces, barriers or jigs show is not used, and its slot is not free', () => {
    // Such faces are counted, and have no area in the core's report.
    const [row] = textureRows({ textures: [{ ...REPORT.textures[0]!, faces: 12, area: 0 }] }, 'm');
    expect([row!.use, row!.used]).toEqual([TEXT.surface.use.notUsed, true]);
  });

  it('a guess that was put away counts no strips in its row, and strips from the notes always count', () => {
    const [found, kept] = REPORT.textures.map((x) => ({ ...x, area: 60, strips: 22, pieces: 1 }));
    const h = host();
    const away = new Set<string>();
    const { p, root } = panel(h, [], deps(h, { putAway: (id) => away.has(id) }));
    p.refresh({ ...REPORT, textures: [{ ...found!, found: true }, { ...kept!, found: false }] });
    const said = (): string[] => root.querySelectorAll('.faces').slice(0, 2).map((x) => x.textContent);
    const counted = [areaWords(60, 'ft'), holdsWords(22, 1)].join(TEXT.surface.use.comma);
    expect(said()).toEqual([counted, counted]);
    away.add('tex-1').add('tex-2');
    p.redraw();
    expect(said()).toEqual([areaWords(60, 'ft'), counted]);
  });

  it('a picture more than three times as high as wide is squeezed into its thumbnail', () => {
    const sized = (w: number, h: number): string | undefined => {
      const hst = host({ ...api.EMPTY_COMPANION, surface: { textures: [{ id: 'tex-1', name: 'Strips', source: { slot: 9 }, depth: 'auto', dither: false, repeats: true, place: { slot: 9 } }], pins: [0, 1], repeatSize: null } } as never);
      hst.design = withPalette(hst.design, { 9: encodePng(w, h, new Uint8Array(w * h * 3).fill(90)) });
      const { p, root } = panel(hst);
      p.refresh({ ...REPORT, textures: [REPORT.textures[0]!] });
      const { style } = root.querySelector('.thumb')!;
      expect(style.backgroundImage).toMatch(/^url\(blob:/);
      return style.backgroundSize;
    };
    expect([sized(8, 32), sized(8, 24), sized(32, 8)]).toEqual(['100% 100%', undefined, undefined]);
  });

  it('where a click opens a texture, it leaves the selection alone, and the tip says so', () => {
    const listed = (id: string, slot: number): object => ({ id, name: id, source: { slot }, depth: 'auto', dither: false, repeats: true, place: { slot } });
    const h = host({ ...api.EMPTY_COMPANION, surface: { textures: [listed('tex-1', 9), listed('tex-3', 3)], pins: [0, 1], repeatSize: null } } as never);
    let opens = true;
    const ids: number[] = [];
    const { p, root } = panel(h, ids, deps(h, { opens: () => opens }));
    const set: number[][] = [];
    p['ctx'].selection.setMany = ((to: number[]) => void set.push([...to])) as never;
    p.refresh(REPORT);
    const row = (id: string): FakeEl => root.querySelector(`[data-texture="${id}"]`)!;
    expect(row('tex-1').title).toBe(TEXT.surface.column.rowTip);
    row('tex-1').click();
    expect([p.chosen, set]).toEqual(['tex-1', []]);
    // The other half of the tab.
    opens = false;
    p.redraw();
    expect(row('tex-3').title).toBe(TEXT.surface.rowTip);
    row('tex-3').click();
    expect([p.chosen, set.length]).toEqual(['tex-3', 1]);
  });

  /** The page's listeners, which an open menu puts there and takes away. */
  const listens = (): void => void Object.assign(globalThis.window, { addEventListener: () => undefined, removeEventListener: () => undefined });

  it('New has the file and each thing that is made, and says which was chosen', () => {
    listens();
    const h = host();
    const made: string[] = [];
    const { p } = panel(h, [], deps(h, { make: (what) => void made.push(what) }));
    const [make] = p.heading as unknown as FakeEl[];
    const items = TEXT.surface.column.make.items;
    const open = (): FakeEl[] => (make!.click(), (p.element as unknown as FakeEl).querySelector('.floating-menu')!.querySelectorAll('button'));
    expect(open().map((b) => b.textContent)).toEqual([items.file, items.trim, items.screen, items.text, items.style, items.color]);
    for (const what of ['trim', 'screen', 'text', 'style', 'color']) open().find((b) => b.dataset.id === what)!.click();
    expect(made).toEqual(['trim', 'screen', 'text', 'style', 'color']);
    p.dispose();
  });

  it("a row's menu says Edit Strips for a texture that has strips, and Use as Trim Sheet for any other", () => {
    listens();
    const h = host();
    const opened: string[] = [];
    const { p, root } = panel(h, [], deps(h, { trim: { has: (id) => id === 'tex-1', why: (id) => (id === 'tex-3' ? 'No picture.' : null), open: (id) => void opened.push(id) } }));
    p.refresh(REPORT);
    const entry = (id: string): FakeEl => {
      root.querySelector(`[data-texture="${id}"]`)!.fire('contextmenu');
      return (p.element as unknown as FakeEl).querySelector('.floating-menu')!.querySelector('[data-id="trim"]')!;
    };
    expect(entry('tex-1').textContent).toBe(TEXT.surface.column.texture.edit);
    entry('tex-1').click();
    expect(opened).toEqual(['tex-1']);
    expect(entry('tex-2').textContent).toBe(TEXT.surface.sheets.picture.menu);
    expect([entry('tex-3').disabled, entry('tex-3').title]).toEqual([true, 'No picture.']);
    p.dispose();
  });

  it('the textures list keeps its place when its rows are made again, and a pick scrolls nothing', () => {
    const { p, root } = panel(host());
    p.refresh(REPORT);
    const list = root.querySelector('.tex-list')!;
    const scrolled: string[] = [];
    for (const e of root.all()) (e as unknown as { scrollIntoView(): void }).scrollIntoView = () => void scrolled.push(e.className);
    list.scrollTop = 38;
    const replace = list.replaceChildren.bind(list);
    // As a page may: a list emptied is a list scrolled to its top.
    list.replaceChildren = (...c) => ((list.scrollTop = 0), replace(...c));
    root.querySelector('[data-texture="tex-3"]')!.click();
    expect(list.scrollTop).toBe(38);
    p.refresh(REPORT);
    expect(list.scrollTop).toBe(38);
    expect(scrolled).toEqual([]);
    expect(p.chosen).toBe('tex-3');
    p.choose('tex-1');
    expect(p.chosen).toBe('tex-1');
    expect(root.querySelectorAll('.tex-row').filter((r) => r.classList.contains('on')).map((r) => r.dataset.texture)).toEqual(['tex-1']);
    p.dispose();
  });

  it('the slots list starts collapsed and lists pinned and free slots', () => {
    const { p, root } = panel(host());
    p.refresh(REPORT);
    const list = root.querySelector('.slot-list')!;
    expect(list.hidden).toBe(true);
    expect(root.querySelector('.slots')!.querySelector('button')!.getAttribute('aria-expanded')).toBe('false');
    const rows = root.querySelectorAll('.slot-row');
    expect(rows).toHaveLength(15);
    expect(rows.filter((r) => r.text().includes(TEXT.surface.pinned)).map((r) => r.dataset.slot)).toEqual(['0', '1']);
    expect(rows.filter((r) => r.classList.contains('free')).map((r) => r.dataset.slot)).toEqual(['1', '2', '4', '5', '6', '7', '8', '11', '12', '13', '14']);
    // The words: what each holds, with its textures' names.
    const words = slotRows(REPORT, new Map([['tex-1', 'Hull plates']]));
    expect(words[9]!.holds).toContain('Hull plates');
    expect(words[4]!.holds).toBe(TEXT.surface.holds.free);
  });

  it('the meters warn from 90%', () => {
    const [memory, compressed] = meters(REPORT);
    expect(memory!.level).toBe('ok');
    expect(compressed!.level).toBe('warning');
    expect(compressed!.text).toBe(TEXT.surface.meters.compressed('90'));
    expect(meterLevel(89, false)).toBe('ok');
    expect(meterLevel(90, false)).toBe('warning');
    expect(meterLevel(100, true)).toBe('problem');
    const { p, root } = panel(host());
    p.refresh(REPORT);
    expect(root.querySelector('[data-meter="compressed"]')!.classList.contains('warning')).toBe(true);
    expect(root.querySelector('[data-meter="memory"]')!.classList.contains('warning')).toBe(false);
  });

  // Final review I3: the meters show the game's whole percent, truncated (Percent, OpenShoresMain@1c4a45c
  // src/lib/data/designs/aubpv2.h:85-91; memory's perc, OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:388-404),
  // and turn to a problem only when the game
  // reports one: memory from 101%, the compressed size when core's reportError says so.
  it("the meters use the game's percent and its error rule", () => {
    const cmp = (shown: number, percent: number, reportError: boolean) => ({ ...(REPORT.compressed as object), shown, percent, reportError, ok: !reportError }) as api.CompressedSizeCheck;
    // 99.6% of each limit: 99, a warning, not a rounded 100.
    const [m996, c996] = meters({ memory: { bytes: 119_520_000, limit: 120_000_000, share: 0.996 }, compressed: cmp(13_944_000, 99, false) });
    expect([m996!.text, c996!.text]).toEqual([TEXT.surface.meters.memory('99'), TEXT.surface.meters.compressed('99')]);
    expect([m996!.level, c996!.level]).toEqual(['warning', 'warning']);
    // 100.5%: the game says 100 and passes it; only 101 and up is an error.
    const [m1005, c1005] = meters({ memory: { bytes: 120_600_000, limit: 120_000_000, share: 1.005 }, compressed: cmp(14_070_000, 100, false) });
    expect([m1005!.text, c1005!.text]).toEqual([TEXT.surface.meters.memory('100'), TEXT.surface.meters.compressed('100')]);
    expect([m1005!.level, c1005!.level]).toEqual(['warning', 'warning']);
    const [m101, c101] = meters({ memory: { bytes: 121_200_000, limit: 120_000_000, share: 1.01 }, compressed: cmp(14_140_000, 101, true) });
    expect([m101!.level, c101!.level]).toEqual(['problem', 'problem']);
  });

  it("putting a texture of another shape on faces says the texture's proportions were kept, with core's notes as the tip", async () => {
    const png = (w: number, h: number): Uint8Array => encodePng(w, h, new Uint8Array(w * h * 3).map((_, i) => (i * 37) % 251));
    const made = api.applyEdit(api.newDesign('spacecraft', 'Box'), api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [8, 6, 4]) })).design;
    const doc = new api.DesignDocument(api.applyEdit(made, api.applyTexture([{ part: 1 }], { library: 3 }, { projection: 'facing', size: 2 })).design as never);
    const said: [string, string | undefined, string | undefined][] = [];
    const live = {
      get design() { return doc.design; },
      get companion() { return doc.companion; },
      async edit(label: string, edits: readonly api.Edit[]) { return doc.apply(api.commandOfEdits(edits, label)); },
    };
    const d = { ...deps(host()), host: () => live as never, status: (t: string, k?: string, tip?: string) => void said.push([t, k, tip]) } as unknown as PaletteDeps;
    const sel = [{ part: 1 }];
    const wide = (name: string, w: number, h: number): api.ApplySource => ({ png: png(w, h), name, repeats: true });
    expect(await applyToFaces(d, sel, wide('Square', 16, 16), 'Square')).toBe(true);
    expect(said).toEqual([]);
    expect(await applyToFaces(d, sel, wide('Wide', 32, 16), 'Wide')).toBe(true);
    expect(said.map((x) => x.slice(0, 2))).toEqual([[TEXT.surface.proportionsKept(6), 'note']]);
    expect(said[0]![2]).toContain('Wide is on slot');
    // Again: nothing to say. An imported picture, and a step that sets the finish too, say it the same way.
    expect(await applyToFaces(d, sel, wide('Wide 2', 64, 32), 'Wide 2')).toBe(true);
    expect(said).toHaveLength(1);
    expect(await commitPlaced(d, 'Import', api.applyTexture([{ part: 1, faces: [0] }], wide('Tall', 16, 32)), [])).toBe(true);
    expect(said.at(-1)!.slice(0, 2)).toEqual([TEXT.surface.proportionsKept(1), 'note']);
    const two = doc.apply(api.commandOfEdits([api.applyTexture(sel, wide('Square 2', 16, 16)), api.setFinish(sel, { shine: 0.5 } as never)], 'From face'));
    expect(proportionsLine(two.notes ?? [])).toBe(TEXT.surface.proportionsKept(6));
  });

  it('Apply on what the click on its own row picked says how many faces it would lay anew, and does so on a yes alone', async () => {
    const h = host();
    h.companion = { ...api.EMPTY_COMPANION, surface: { textures: [{ id: 'tex-1', name: 'Hull plates', source: { slot: 9 }, depth: 'auto', dither: false, repeats: true, place: { slot: 9 } }], pins: [0, 1], repeatSize: null } } as never;
    for (const x of [0, 9]) h.design = api.applyEdit(h.design, api.addPartOfType('Mesh', { faces: api.box([x, 0, 0], [x + 1, 1, 1]) })).design;
    const parts = h.design.parts.map((x) => x.id);
    for (const id of parts) h.design = api.applyEdit(h.design, api.setFaceAttributes(id, 'all', { texIndex: 9 })).design;
    let answer = 1;
    const said = deps(h), asked: string[] = [];
    const ids: number[] = [];
    const { p, root } = panel(h, ids, { ...said, ask: async (m) => (asked.push(m), answer) });
    p['ctx'].selection.setMany = ((to: number[]) => void ids.splice(0, ids.length, ...to)) as never;
    p.refresh(REPORT);
    root.querySelector('[data-texture="tex-1"]')!.click();
    expect(ids).toEqual(parts);
    await p['applyChosen']();
    expect(asked).toEqual([TEXT.surface.layAgain.ask('Hull plates', '12', 2)]);
    expect(h.sent).toEqual([]);
    answer = 0;
    await p['applyChosen']();
    expect(h.sent.map((x) => x.edits[0]!.op)).toEqual(['applyTexture']);
    // Another pick is the user's own: no question.
    ids.pop();
    await p['applyChosen']();
    expect(asked).toHaveLength(2);
    expect(h.sent).toHaveLength(2);
  });

  it("a click on a row leaves the user's own pick alone; with nothing picked, or what a row picked, it picks the row's faces", () => {
    const h = host();
    const row = (id: string, slot: number): object => ({ id, name: id, source: { slot }, depth: 'auto', dither: false, repeats: true, place: { slot } });
    h.companion = { ...api.EMPTY_COMPANION, surface: { textures: [row('tex-1', 9), row('tex-2', 10)], pins: [0, 1], repeatSize: null } } as never;
    for (const x of [0, 9, 18]) h.design = api.applyEdit(h.design, api.addPartOfType('Mesh', { faces: api.box([x, 0, 0], [x + 1, 1, 1]) })).design;
    const [a, b, c] = h.design.parts.map((x) => x.id) as [number, number, number];
    for (const [id, slot] of [[a, 9], [b, 10], [c, 10]] as const) h.design = api.applyEdit(h.design, api.setFaceAttributes(id, 'all', { texIndex: slot })).design;
    const ids: number[] = [];
    const { p, root } = panel(h, ids);
    p['ctx'].selection.setMany = ((to: number[]) => void ids.splice(0, ids.length, ...to)) as never;
    p.refresh(REPORT);
    const click = (id: string): void => root.querySelector(`[data-texture="${id}"]`)!.click();
    // Going through the list with nothing picked shows each texture's faces.
    click('tex-1');
    expect(ids).toEqual([a]);
    click('tex-2');
    expect(ids).toEqual([b, c]);
    // The user's own pick stays, and the row is still the one Apply uses.
    ids.splice(0, ids.length, c);
    click('tex-1');
    expect(ids).toEqual([c]);
    expect(p.chosen).toBe('tex-1');
    // Faces picked in edit mode stay too; with none picked, the click picks the part's faces with the texture.
    const pick = { mode: 'faces', picked: [2] as number[], setMany: (to: number[]) => void (pick.picked = [...to]) };
    (p['ctx'].view as { edit: unknown }).edit = { on: true, part: b, selection: pick, setMode: () => undefined };
    click('tex-2');
    expect(pick.picked).toEqual([2]);
    pick.picked = [];
    click('tex-2');
    expect(pick.picked).toHaveLength(6);
  });

  it('dropping a texture on picked faces sends one applyTexture', async () => {
    const h = host();
    const { p } = panel(h, [2]);
    p.refresh(REPORT);
    await p.dropped('tex-1', { part: 2, face: 3 });
    expect(h.sent).toHaveLength(1);
    expect(h.sent[0]!.edits.map((e) => e.op)).toEqual(['applyTexture']);
    const [faces, texture] = h.sent[0]!.edits[0]!.args as [api.UvSelection[], string];
    expect(faces).toEqual([{ part: 2, faces: 'all', state: 'all' }]);
    expect(texture).toBe('tex-1');
    // Off the pick it goes on the face under the pointer.
    expect(dropFaces({ part: 5, face: 7 }, [{ part: 2, faces: 'all', state: 'all' }], () => undefined)).toEqual({ faces: [{ part: 5, faces: [7] }], note: null });
    expect(dropFaces(null, [], () => undefined)).toBeNull();
  });

  it('a texture dropped on one face of a door goes on that face only, found through the state it shows', async () => {
    // A sliding door made by moving one mesh: 6 faces in each of its 11 states, the same faces in the same order.
    let d = api.applyEdit(api.newDesign('spacecraft'), api.addPartOfType('Mesh', { faces: api.box([30, 0, 0], [31, 4, 7]) })).design;
    const id = d.parts.at(-1)!.id;
    d = api.applyEdit(d, api.makeDoor([id], { motion: { kind: 'slide', direction: 'left', distanceFt: 3 }, states: true } as never)).design;
    const door = d.parts.find((p) => p.kind === 'state')!.id;
    expect(viewFaces(d, door)!.faces).toHaveLength(6);
    const at = stateFaceOf(d, door, 4)!;
    expect(at).toEqual({ state: api.storedStates(d, door)!.current, face: 4, sameInEvery: true });
    expect(dropFaces({ part: door, face: 4 }, [], (p, f) => stateFaceOf(d, p, f))).toEqual({ faces: [{ part: door, faces: [4], state: 'all' }], note: TEXT.surface.drop.everyState });
    // A state built on its own (here, state 5's face 4 on another slot) doesn't match face by face: that state alone.
    const other = api.applyEdit(d, api.applyTexture([{ part: door, faces: [4], state: 5 }], { library: 3 })).design;
    expect(stateFaceOf(other, door, 4)).toEqual({ state: api.storedStates(other, door)!.current, face: 4, sameInEvery: false });
    // A turret never takes every state: its Base and Gun are drawn together and its other states are its fire frames.
    const turret = api.applyEdit(api.newDesign('spacecraft'), api.addPartOfType('Turret' as never, { faces: api.box([0, 0, 0], [2, 2, 2]) } as never)).design;
    const tid = turret.parts.find((p) => p.kind === 'state')!.id;
    expect(stateFaceOf(turret, tid, 2)).toEqual({ state: 0, face: 2, sameInEvery: false });
    // States whose meshes differ: that state alone, and the note says so; a part with no states isn't mapped.
    expect(dropFaces({ part: 9, face: 2 }, [], () => ({ state: 3, face: 1, sameInEvery: false }))).toEqual({ faces: [{ part: 9, faces: [1], state: 3 }], note: TEXT.surface.drop.oneState(null) });
    // A door's or a gear's state is said by its name.
    expect(dropFaces({ part: 9, face: 2 }, [], () => ({ state: 3, face: 1, sameInEvery: false }), undefined, () => 'Open 30 %')!.note).toBe(TEXT.surface.drop.oneState('Open 30 %'));
    expect(stateFaceOf(api.applyEdit(api.newDesign('spacecraft'), api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) })).design, 1, 0)).toBeUndefined();
    // The panel's drop sends that one face, and says what it did.
    const h = { ...host(), design: d };
    const dd = deps(h);
    const { p } = panel(h, [], dd);
    p.refresh(REPORT);
    await p.dropped('tex-1', { part: door, face: 4 });
    expect(h.sent[0]!.edits[0]!.args[0]).toEqual([{ part: door, faces: [4], state: 'all' }]);
    expect(dd.said).toContainEqual([TEXT.surface.drop.everyState, 'note']);
  });

  it('renaming sends one renameTexture', async () => {
    const h = host();
    expect(await renameTo(deps(h), 'tex-1', 'Hull plates', '  Plates ')).toBe(true);
    expect(h.sent.map((s) => s.edits.map((e) => [e.op, ...e.args]))).toEqual([[['renameTexture', 'tex-1', 'Plates']]]);
    // The same name, or none, sends nothing.
    await renameTo(deps(h), 'tex-1', 'Hull plates', 'Hull plates');
    await renameTo(deps(h), 'tex-1', 'Hull plates', '   ');
    expect(h.sent).toHaveLength(1);
  });

  it('Merge into asks once, then sends one mergeSlots', async () => {
    const h = host();
    const d = deps(h);
    expect(await slotEdit(d, 'merge', 4, { target: 9 })).toBe(true);
    expect(d.asked).toEqual([TEXT.surface.confirm.merge(4, 9)]);
    expect(h.sent).toHaveLength(1);
    expect(h.sent[0]!.edits.map((e) => [e.op, e.args[0], e.args[1]])).toEqual([['mergeSlots', 4, 9]]);
    // A no sends nothing.
    const no = deps(h, { ask: async () => 1 });
    expect(await slotEdit(no, 'merge', 4, { target: 9 })).toBe(false);
    expect(h.sent).toHaveLength(1);
  });

  it('Free on a slot faces still use asks where they go, then sends one freeSlot into that slot', async () => {
    const h = host();
    const d = deps(h);
    // The menu's Free offers the slots to go to when faces use the slot, and none when no face does.
    expect(slotMenu(REPORT.slots[9]!, REPORT.slots).find((m) => m.action === 'free')!.targets).toContain(4);
    expect(slotMenu(REPORT.slots[4]!, REPORT.slots).find((m) => m.action === 'free')!.targets).toBeNull();
    expect(await slotEdit(d, 'free', 9, { faces: 12, target: 4 })).toBe(true);
    expect(d.asked).toEqual([TEXT.surface.confirm.freeInto(9, 4, 12)]);
    expect(h.sent[0]!.edits.map((e) => [e.op, e.args[0], (e.args[1] as { into?: number }).into])).toEqual([['freeSlot', 9, 4]]);
    // With faces and no slot named, nothing is sent.
    expect(await slotEdit(d, 'free', 9, { faces: 12 })).toBe(false);
    expect(h.sent).toHaveLength(1);
  });

  it("Replace image is on a texture's row, by its id, keeps the original file, and a refusal takes back the copied files", async () => {
    // A sheet's slot offers no Replace (its pieces are replaced from their rows); a slot of one texture does.
    expect(slotMenu({ ...REPORT.slots[10]!, ids: ['tex-2', 'tex-4'] }, REPORT.slots).find((m) => m.action === 'replace')!.enabled).toBe(false);
    expect(slotMenu(REPORT.slots[9]!, REPORT.slots).find((m) => m.action === 'replace')!.enabled).toBe(true);
    const img = { png: Uint8Array.of(0x89, 0x50), file: 'textures/sign.png', original: 'textures/sign.jpg', name: 'sign' };
    const e = replaceEdit('tex-2', { depth: 8, dither: false, repeats: false }, img, { 'tex-1': img.png });
    expect(e.op).toBe('replaceTextureImage');
    expect(e.args[0]).toBe('tex-2');
    expect(e.args[2]).toEqual({ depth: 8, dither: false, file: 'textures/sign.png', original: 'textures/sign.jpg', sources: { 'tex-1': img.png } });
    const h = host();
    const d = deps(h);
    h.refuseNext("edit 1 (replaceTextureImage): the new picture doesn't fit the sheet in slot 10. Nothing was changed.");
    expect(await commitPlaced(d, 'Replace', e, ['textures/sign.jpg', 'textures/sign.png'])).toBe(false);
    expect(d.unplaced).toEqual([['textures/sign.jpg', 'textures/sign.png']]);
    expect(d.kept).toEqual([]);
    // Accepted: main is told the files are the list's now, never to be taken back.
    expect(await commitPlaced(d, 'Replace', e, ['textures/sign.png'])).toBe(true);
    expect(d.unplaced).toHaveLength(1);
    expect(d.kept).toEqual([['textures/sign.png']]);
  });

  it('exposes the picked row and tells a listener when it changes or goes', () => {
    const h = host();
    const { p, root } = panel(h, [3]);
    p.refresh(REPORT);
    const told: (string | null)[] = [];
    const off = p.onChosenChange(() => told.push(p.chosen));
    expect(p.chosen).toBeNull();
    root.querySelector('[data-texture="tex-1"]')!.click();
    expect(p.chosen).toBe('tex-1');
    // The texture leaves the list: the row is cleared, and the listener hears it.
    p.refresh({ ...REPORT, textures: REPORT.textures.filter((t) => t.id !== 'tex-1') });
    expect(p.chosen).toBeNull();
    expect(told).toEqual(['tex-1', null]);
    off();
    p.refresh(REPORT);
    root.querySelector('[data-texture="tex-1"]')!.click();
    expect(told).toHaveLength(2);
  });

  it('a typed repeat size goes with the faces projected, so they show the size the field shows', async () => {
    const h = host();
    const { p, root } = panel(h, [3]);
    p.refresh(REPORT);
    root.querySelector('[data-texture="tex-1"]')!.click();
    const apply = root.querySelector('.pal-tools')!.children[1]!;
    // Before a size is typed: no size and no projection (the list's size, usable UVs kept).
    apply.click();
    await new Promise((r) => setTimeout(r, 0));
    expect(h.sent.at(-1)!.edits[0]!.args[2]).toEqual({ sources: {} });
    const field = root.querySelector('input.size')!;
    field.value = '4';
    field.fire('change');
    apply.click();
    await new Promise((r) => setTimeout(r, 0));
    expect(h.sent.at(-1)!.edits[0]!.args[2]).toEqual({ size: 4, projection: 'repeat', sources: {} });
    // The typed size is the design's: another design in the tab starts from its own list's size, re-laying nothing.
    const other = { ...host(), design: api.newDesign('spacecraft', 'Other') };
    (p as unknown as { deps: { host: () => unknown } }).deps.host = () => other;
    apply.click();
    await new Promise((r) => setTimeout(r, 0));
    expect(other.sent.at(-1)!.edits[0]!.args[2]).toEqual({ sources: {} });
  });

  it("a typed repeat size equal to the list's size re-lays nothing", async () => {
    const entry: api.SurfaceEntry = { textures: [], pins: [0, 1], repeatSize: 4 };
    const h = host({ ...api.EMPTY_COMPANION, surface: entry } as never);
    const { p, root } = panel(h, [3]);
    p.refresh(REPORT);
    root.querySelector('[data-texture="tex-1"]')!.click();
    const field = root.querySelector('input.size')!;
    field.value = '4';
    field.fire('change');
    root.querySelector('.pal-tools')!.children[1]!.click();
    await new Promise((r) => setTimeout(r, 0));
    expect(h.sent.at(-1)!.edits[0]!.args[2]).toEqual({ sources: {} });
  });

  it("a file dropped on a library texture's row is refused, and a drop of several files says only the first is taken", async () => {
    const h = host();
    const d = deps(h);
    const { p } = panel(h, [], d);
    p.refresh(REPORT);
    const png = Uint8Array.of(0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13);
    const file = (name: string) => ({ name, size: png.length, arrayBuffer: async () => png.slice().buffer }) as unknown as File;
    await p.dropFiles([file('a.png')], 'tex-3', null);
    expect(d.said).toEqual([[TEXT.surface.dropNotImage('Floor'), 'problem']]);
    expect(h.sent).toEqual([]);
    d.said.length = 0;
    await p.dropFiles([file('a.png'), file('b.png')], null, 'none');
    expect(d.said[0]).toEqual([TEXT.surface.dropFirstOnly('a.png', 2), 'note']);
  });

  it('slot thumbnails are let go when their image changes, their row goes, or the panel closes', () => {
    const made: string[] = [];
    const revoked: string[] = [];
    const U = globalThis.URL as unknown as Record<string, unknown>;
    const saved = { c: U.createObjectURL, r: U.revokeObjectURL };
    U.createObjectURL = () => {
      made.push(`blob:${made.length}`);
      return made.at(-1);
    };
    U.revokeObjectURL = (u: string) => void revoked.push(u);
    try {
      const png = (v: number): Uint8Array => encodePng(2, 2, new Uint8Array(12).fill(v));
      const at9 = (v: number): api.Design => api.applyEdit(api.newDesign('spacecraft', 'T'), api.setPaletteSlot(9, { texLibId: 0, image: png(v), imageName: 'plates' })).design;
      const h = { ...host(), design: at9(1) };
      const { p } = panel(h);
      const only9 = { ...REPORT, textures: [REPORT.textures[0]!] };
      p.refresh(only9);
      p.refresh(only9);
      expect(made).toEqual(['blob:0']);
      h.design = at9(2);
      p.refresh(only9);
      expect(revoked).toEqual(['blob:0']);
      p.refresh({ ...REPORT, textures: [] });
      expect(revoked).toEqual(['blob:0', 'blob:1']);
      p.refresh(only9);
      p.dispose();
      expect(revoked).toEqual(['blob:0', 'blob:1', 'blob:2']);
    } finally {
      U.createObjectURL = saved.c;
      U.revokeObjectURL = saved.r;
    }
  });

  it('a click on a row rebuilds what follows it once: the row, the mode and the pick change under one hold (Minor 3)', () => {
    const h = host();
    const d = deps(h);
    // What the UV editor and the Finish panel do: each follows the row, the mode and the pick through refreshOnce.
    const editor = {};
    let rebuilt = 0;
    const follow = (): void => refreshOnce(editor, () => void rebuilt++);
    const root = new FakeEl('div');
    const ctx = {
      session: { host: h },
      status: d.status,
      units: () => 'ft' as const,
      selection: { ids: [], setMany: follow },
      view: { edit: { on: false, part: null as number | null, selection: { mode: 'faces', picked: [], setMany: follow } as unknown, setMode: follow } },
    };
    const p = new PalettePanel(ctx as never, root as never, d);
    p.onChosenChange(follow);
    p.refresh(REPORT);
    (p as unknown as { useRow(id: string): void }).useRow('tex-2');
    expect(rebuilt).toBe(1);
    // In edit mode the mode and the face pick change too: still once.
    ctx.view.edit.on = true;
    ctx.view.edit.part = 1;
    rebuilt = 0;
    (p as unknown as { useRow(id: string): void }).useRow('tex-3');
    expect(rebuilt).toBe(1);
    p.dispose();
  });

  it('the picked row is remembered for the design it was picked in, not the one open when the panel goes', () => {
    const a = host(), b = host();
    let current = a;
    const d = deps(a, { host: () => current as never });
    const { p } = panel(a, [], d);
    p.refresh(REPORT);
    const row = (p as unknown as { useRow(id: string): void });
    row.useRow('tex-2');
    // The window swaps to another design under the mounted tab, and the panel goes then.
    current = b;
    p.dispose();
    expect(rememberedRow(a as never)).toBe('tex-2');
    expect(rememberedRow(b as never)).toBeNull();
  });

  it('the picked texture row is kept for the window, per open design; a row whose texture is gone is dropped', () => {
    const h = host(), other = host();
    const first = panel(h);
    first.p.refresh(REPORT);
    first.root.querySelector('[data-texture="tex-2"]')!.click();
    expect(first.p.chosen).toBe('tex-2');
    // Leaving the tab: the panel goes, and the row is remembered for this design.
    first.p.dispose();
    expect(rememberedRow(h as never)).toBe('tex-2');
    expect(rememberedRow(other as never)).toBeNull();
    // Coming back: the new panel picks it again when its report arrives, and says so to whoever follows it (the UV editor).
    const back = panel(h);
    let told = 0;
    back.p.onChosenChange(() => void told++);
    expect(back.p.chosen).toBeNull();
    back.p.refresh(REPORT);
    expect(back.p.chosen).toBe('tex-2');
    expect(told).toBe(1);
    expect(back.root.querySelector('[data-texture="tex-2"]')!.classList.contains('on')).toBe(true);
    // The texture is gone from the list meanwhile: nothing is picked, and nothing is kept for later.
    const gone = panel(h);
    gone.p.refresh({ ...REPORT, textures: REPORT.textures.filter((t) => t.id !== 'tex-2') });
    expect(gone.p.chosen).toBeNull();
    gone.p.refresh(REPORT);
    expect(gone.p.chosen).toBeNull();
    // Nothing picked clears what was kept: the panel that dropped it leaves nothing, and another design never got it.
    gone.p.dispose();
    expect(rememberedRow(h as never)).toBeNull();
    const fresh = panel(other);
    fresh.p.refresh(REPORT);
    expect(fresh.p.chosen).toBeNull();
  });

  it('Show in game terms names the library id or the image name', () => {
    expect(gameTerms(3, { kind: 'library', id: 70, plate: false } as never, null)).toBe(TEXT.surface.gameTerms(3, TEXT.surface.gameLibrary(api.TEXTURE_LIBRARY[70]!.label, 70)));
    expect(gameTerms(9, { kind: 'image', slot: 9, fallback: 0 } as never, 'plates')).toBe(TEXT.surface.gameTerms(9, TEXT.surface.gameImage('plates')));
  });

  it('a palette report for a design no longer open is dropped and asked again', async () => {
    const r1 = { ...REPORT, used: 1 };
    const h1 = { mark: 'a', paletteReport: async () => ({ ok: true as const, report: r1 }) };
    const h2 = { mark: 'b', paletteReport: async () => ({ ok: true as const, report: { ...REPORT, used: 2 } }) };
    let open: unknown = h1;
    const got: number[] = [];
    const f = new PaletteFollower(() => open as never, (_h, _m, r) => void got.push(r.used));
    const asked = h1.paletteReport;
    h1.paletteReport = async () => {
      open = h2; // the window opens another design while this one is asked
      return asked();
    };
    f.changed();
    await new Promise((r) => setTimeout(r, 0));
    await new Promise((r) => setTimeout(r, 0));
    expect(got).toEqual([2]);
  });

  it("a dropped file comes in only as main reads pictures: a PNG, JPEG or WebP of at most 64 MB", async () => {
    const file = (name: string, bytes: Uint8Array, size = bytes.length) => ({ name, size, arrayBuffer: async () => bytes.slice().buffer });
    const png = Uint8Array.of(0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13);
    expect(await droppedPicture(file('a.png', png))).toEqual({ ok: true, name: 'a.png', bytes: png });
    expect(await droppedPicture(file('a.txt', Uint8Array.of(1, 2, 3)))).toEqual({ ok: false, reason: TEXT.reference.notImage('a.txt') });
    expect(await droppedPicture(file('big.png', png, 65 * 1024 * 1024))).toEqual({ ok: false, reason: TEXT.reference.tooBig('big.png') });
  });

  it("a refused merge shows core's sentence", async () => {
    const h = host();
    const d = deps(h);
    const words = 'Slot 4 holds a repeating image, so its faces would show part of the sheet. Nothing was changed.';
    h.refuseNext(`edit 1 (mergeSlots): ${words}`);
    expect(await slotEdit(d, 'merge', 4, { target: 9 })).toBe(false);
    expect(d.said).toEqual([[words, 'problem']]);
    expect(h.sent).toHaveLength(0);
  });

  it("the sources skip a file core holds as an unsaved image (Surface B Task 4, R15)", async () => {
    const entry: api.SurfaceEntry = {
      textures: [
        { id: 'tex-1', name: 'Plates', source: { file: 'textures/plates.png' }, depth: 8, dither: false, repeats: true, place: { slot: 9 } },
        { id: 'tex-2', name: 'Hull', source: { file: 'textures/hull-relaid-1.png' }, depth: 32, dither: false, repeats: false, place: { slot: 4 } },
      ],
      pins: [0, 1],
      repeatSize: null,
      unsaved: { 'textures/hull-relaid-1.png': 'iVBORw0KGgo=' },
    };
    const h = host({ ...api.EMPTY_COMPANION, surface: entry } as never);
    const BYTES = Uint8Array.of(0x89, 0x50, 0x4e, 0x47, 1, 2, 3);
    const reads: string[][] = [];
    // A file an earlier save left under the unsaved image's name is on disk: it must not stand in for the new picture.
    const d = deps(h, { readSources: async (files) => (reads.push([...files]), { 'textures/plates.png': BYTES, 'textures/hull-relaid-1.png': BYTES }) });
    expect(await sourcesById(d)).toEqual({ 'tex-1': BYTES });
    expect(reads).toEqual([['textures/plates.png']]);
  });

  it('Free Its Slot is there for a texture no face uses, and says why it is gray otherwise', () => {
    const m = TEXT.surface.rowMenu;
    const size: api.Vec2 = [64, 64];
    const free = (at: number | null, on: Slot, own = 0): unknown => rowMenu({ kind: 'image', slot: at, used: own > 0 }, VIEWABLE, [on]).find((c) => c.id === 'free');
    expect(free(9, slot(9, { ids: ['tex-1'], size }))).toMatchObject({ enabled: true, label: m.free });
    expect(free(9, slot(9, { holds: 'texture', ids: ['tex-1'], size, faces: 3 }), 3)).toMatchObject({ enabled: false, why: m.freeInUse });
    // On a sheet others use: its own faces are the reason when it has some.
    expect(free(9, slot(9, { holds: 'sheet', ids: ['tex-1', 'tex-2'], size, faces: 3 }))).toMatchObject({ enabled: false, why: m.freeShared });
    expect(free(9, slot(9, { holds: 'sheet', ids: ['tex-1', 'tex-2'], size, faces: 3 }), 1)).toMatchObject({ enabled: false, why: m.freeInUse });
    // The game's own textures take no room: freeing one would only take it off its slot.
    expect(free(3, slot(3, { holds: 'library', ids: ['tex-3'] }))).toMatchObject({ enabled: false, why: m.freeGame });
    expect(free(null, slot(9))).toMatchObject({ enabled: false, why: m.freeNoSlot });
  });

  it('on a new ship, whose slots hold the game\'s own textures alone, no texture offers Free Its Slot', () => {
    const d = api.newDesign('spacecraft', 'New');
    const report = api.paletteReport(d, api.EMPTY_COMPANION);
    const rows = textureRows(report, 'ft');
    expect(rows.length).toBeGreaterThan(0);
    expect(rows.filter((r) => rowMenu(r, VIEWABLE, report.slots).find((c) => c.id === 'free')!.enabled).map((r) => r.name)).toEqual([]);
  });

  it('Free Its Slot, on a texture no face uses, empties the slot in one step, and one undo puts it all back', async () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Spare') as never);
    doc.apply(api.commandOf(api.setPaletteSlot(9, { texLibId: 0, image: encodePng(2, 2, new Uint8Array(12).fill(200)), imageName: 'weave' })));
    const now = (): unknown => JSON.parse(JSON.stringify([api.paletteReport(doc.design, doc.companion).slots[9], api.surfaceOf(doc.design, doc.companion).textures]));
    const before = now();
    // The Slots list calls such a slot free already, so its menu has nothing to offer.
    expect(api.paletteReport(doc.design, doc.companion).slots[9]).toMatchObject({ holds: 'free', size: [2, 2] });
    const h = Object.assign(host(doc.companion), { design: doc.design });
    const { p } = panel(h);
    p.refresh(api.paletteReport(doc.design, doc.companion));
    const id = api.surfaceOf(doc.design, doc.companion).textures.find((t) => t.place?.slot === 9)!.id;
    expect(await p.freeTexture(id)).toBe(true);
    expect(h.sent.map((s) => s.edits.map((e) => [e.op, e.args[0]]))).toEqual([[['freeSlot', 9]]]);
    doc.apply(api.commandOf(h.sent[0]!.edits[0]!));
    expect(api.paletteReport(doc.design, doc.companion).slots[9]).toMatchObject({ holds: 'free', size: null });
    doc.undo();
    expect(now()).toEqual(before);
  });

  it('Atlas into one sheet opens the preview with the texture\'s faces', async () => {
    (globalThis as Record<string, unknown>).URL = Object.assign(Object.create(URL), { createObjectURL: () => 'blob:x', revokeObjectURL: () => undefined });
    // On every texture row's menu, after Rename.
    expect(rowMenu({ kind: 'image', slot: 9, used: true }, VIEWABLE, REPORT.slots).map((c) => c.id)).toEqual(['view', 'replace', 'rename', 'atlas', 'free']);
    expect(rowMenu({ kind: 'library', slot: null, used: false }, VIEWABLE, []).find((c) => c.id === 'atlas')).toMatchObject({ enabled: true, label: TEXT.surface.uv.atlas.menu });
    // Nothing picked: the plan is asked for the texture's faces, and the preview shows it before anything is sent.
    const h = host();
    const { p } = panel(h);
    p.refresh(REPORT);
    const done = p.atlas('tex-2');
    await new Promise((res) => setTimeout(res, 0));
    expect(h.atlasAsked).toEqual([{ target: { textures: ['tex-2'] }, sources: {} }]);
    const dialog = dom.body.querySelector('dialog')!;
    expect(dialog.classList.contains('atlas-preview')).toBe(true);
    expect(dialog.text()).toContain(TEXT.surface.uv.atlas.textures(1));
    expect(h.sent).toEqual([]);
    dialog.querySelector('[data-action="cancel"]')!.click();
    expect(await done).toBe(false);
    expect(h.sent).toEqual([]);
    // Parts picked: the row's texture, with each picked face's own texture (review M5: the row is never left out; N4:
    // a slot holding no picture gives its list texture).
    const entry = {
      textures: [
        { id: 'tex-2', name: 'Deck sign', source: { slot: 10 }, depth: 8, dither: false, repeats: false, place: { slot: 10 } },
        { id: 'tex-5', name: 'Plate', source: { slot: 4 }, depth: 8, dither: false, repeats: false, place: { slot: 4 } },
        { id: 'tex-6', name: 'Elsewhere', source: { slot: 7 }, depth: 8, dither: false, repeats: false, place: { slot: 7 } },
      ],
      pins: [0, 1],
      repeatSize: null,
    };
    const h2 = host({ ...api.EMPTY_COMPANION, surface: entry } as never);
    h2.design = api.applyEdit(h2.design, api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) })).design;
    const id = h2.design.parts.at(-1)!.id;
    h2.design = api.applyEdit(h2.design, api.setFaceAttributes(id, api.facesOf(h2.design, id).map((_, i) => i), { texIndex: 4 })).design;
    const { p: p2 } = panel(h2, [id]);
    const done2 = p2.atlas('tex-2');
    await new Promise((res) => setTimeout(res, 0));
    expect((h2.atlasAsked[0] as { target: unknown }).target).toEqual({ textures: ['tex-2', 'tex-5'] });
    expect(rowMenu({ kind: 'image', slot: null, used: false }, VIEWABLE, []).find((c) => c.id === 'atlas')!.why).toBe(TEXT.surface.uv.atlas.menuTip);
    dom.body.querySelector('[data-action="apply"]')!.click();
    expect(await done2).toBe(true);
    expect(h2.sent.map((x) => x.edits[0]!.op)).toEqual(['atlasTextures']);
    // A shared sheet (review N4): only the piece the picked faces' UVs lie in, not every piece of the slot.
    const sheet = {
      textures: [
        { id: 'tex-7', name: 'Left', source: { slot: 6 }, depth: 32, dither: false, repeats: false, place: { slot: 6, rect: [0, 0, 32, 64] } },
        { id: 'tex-8', name: 'Right', source: { slot: 6 }, depth: 32, dither: false, repeats: false, place: { slot: 6, rect: [32, 0, 32, 64] } },
      ],
      pins: [0, 1],
      repeatSize: null,
    };
    let d3 = api.applyEdit(api.newDesign('spacecraft', 'Sheet'), api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) })).design;
    const b3 = d3.parts.at(-1)!.id;
    d3 = api.applyEdits(d3, [
      api.setPaletteSlot(6, { texLibId: 0, image: encodePng(64, 64, new Uint8Array(64 * 64 * 3).fill(80)), imageName: 'Sheet' }),
      api.setFaceAttributes(b3, api.facesOf(d3, b3).map((_, i) => i), { texIndex: 6 }),
      ...api.facesOf(d3, b3).map((f, i) => api.setUVs({ part: b3, face: i }, f.tris.flat().map((_, k): [number, number] => [0.1 + 0.05 * (k % 3), 0.2 + 0.1 * (k % 2)]))),
    ]).design;
    expect(atlasTarget(d3, { ...api.EMPTY_COMPANION, surface: sheet } as never, 'tex-7', [{ part: b3 }])).toEqual({ textures: ['tex-7'] });
    expect(atlasTarget(d3, { ...api.EMPTY_COMPANION, surface: sheet } as never, 'tex-8', [{ part: b3 }])).toEqual({ textures: ['tex-8', 'tex-7'] });
  });

  it('Pack carries the source images to the plan and to the one packPalette it sends', async () => {
    const entry: api.SurfaceEntry = {
      textures: [
        { id: 'tex-1', name: 'Plates', source: { file: 'textures/plates.png' }, depth: 8, dither: false, repeats: true, place: { slot: 9 } },
        { id: 'tex-2', name: 'Floor', source: { library: 44 }, depth: 'auto', dither: false, repeats: true, place: null },
      ],
      pins: [0, 1],
      repeatSize: null,
    };
    const h = host({ ...api.EMPTY_COMPANION, surface: entry } as never);
    const BYTES = Uint8Array.of(0x89, 0x50, 0x4e, 0x47, 1, 2, 3);
    const reads: string[][] = [];
    const d = deps(h, {
      readSources: async (files) => {
        reads.push([...files]);
        return { 'textures/plates.png': BYTES };
      },
    });
    expect(await sourcesById(d)).toEqual({ 'tex-1': BYTES });
    expect(await packNow(d, async () => true)).toBe(true);
    // One read of the textures folder for the plan, one for the step; each a single call naming the file.
    expect(reads.every((r) => r.length === 1 && r[0] === 'textures/plates.png')).toBe(true);
    expect(h.plans).toEqual([{ 'tex-1': BYTES }]);
    expect(h.sent).toHaveLength(1);
    const [edit] = h.sent[0]!.edits;
    expect(edit!.op).toBe('packPalette');
    expect((edit!.args[0] as { sources: Record<string, Uint8Array> }).sources).toEqual({ 'tex-1': BYTES });
    // Cancel in the preview sends nothing.
    expect(await packNow(d, async () => false)).toBe(false);
    expect(h.sent).toHaveLength(1);
  });
  describe('View image', () => {
    const quad = (x: number): api.Face => {
      const c = (px: number, py: number) => ({ pos: [px, py, 0], uv: [px / 2, py / 2], normal: [0, 0, 1], extra: new Uint8Array([0]) });
      const a = c(x, 0), b = c(x, 1), cc = c(x + 1, 1), d = c(x + 1, 0);
      return { type: 2, attr: new Uint8Array([0]), tris: [[a, b, cc], [a, cc, d]], edges: [] } as unknown as api.Face;
    };
    /** Plates (a picture of its own on slot 2), DirtHeavy (the library, slot 3), Spare (a file, on no slot), Hull material. */
    function withImages() {
      const doc = new api.DesignDocument(api.applyEdits(api.newDesign('spacecraft', 'T'), [api.addPartOfType('Mesh', { faces: [quad(0), quad(2)] })]).design as never);
      const png = encodePng(16, 16, new Uint8Array(16 * 16 * 3).fill(90));
      doc.apply(api.commandOf(api.applyTexture([{ part: 1, faces: [0] }], { png, name: 'Plates', repeats: true })));
      doc.apply(api.commandOf(api.applyTexture([{ part: 1, faces: [1] }], { library: 12 })));
      doc.apply(api.commandOf(api.addTexture({ png, name: 'Spare', file: 'textures/spare.png' })));
      const d = doc.design as unknown as api.Design, c = doc.companion as unknown as api.Companion;
      const h = host(c);
      h.design = d;
      const report = api.paletteReport(d, c);
      const idOf = (name: string): string => report.textures.find((t) => t.name === name)!.id;
      return { h, report, idOf, png };
    }
    /** A panel that records what the image view is asked to open. */
    function viewPanel(h: ReturnType<typeof host>, o: Partial<PaletteDeps> = {}) {
      const opened: ImageViewOpen[] = [];
      const d = deps(h, { view: (v) => void opened.push(v), pixelsUrl: () => 'data:library', ...o });
      return { ...panel(h, [], d), opened, d };
    }
    const rowEl = (root: FakeEl, id: string): FakeEl => root.querySelectorAll('.tex-row').find((r) => r.dataset.texture === id)!;

    it("a double click on a row's thumbnail opens the picture at its full size, with its name, size and depth", () => {
      const { h, report, idOf } = withImages();
      const { p, root, opened } = viewPanel(h);
      p.refresh(report);
      rowEl(root, idOf('Plates')).querySelector('.thumb')!.fire('dblclick');
      expect(opened).toHaveLength(1);
      expect(opened[0]).toMatchObject({ title: 'Plates', size: [16, 16], depth: 'one', rect: null });
      expect(opened[0]!.url).toMatch(/^blob:/);
      // The view's own URL is freed when it closes; the panel's thumbnail URL stays (the row still shows it).
      expect(typeof opened[0]!.onClose).toBe('function');
      opened[0]!.onClose!();
      expect(rowEl(root, idOf('Plates')).querySelector('.thumb')!.style.backgroundImage).toMatch(/^url\(blob:/);
    });

    it('a double click on the name still renames, and opens nothing', () => {
      const { h, report, idOf } = withImages();
      const { p, root, opened } = viewPanel(h);
      p.refresh(report);
      const row = rowEl(root, idOf('Plates'));
      row.querySelector('.name')!.fire('dblclick');
      expect(opened).toEqual([]);
      expect(row.querySelector('.rename')).not.toBeNull();
    });

    it("a row on a shared sheet opens on its own piece of the sheet", async () => {
      const { h, report, idOf } = withImages();
      const { p, root, opened } = viewPanel(h);
      const sheet = { ...report, textures: report.textures.map((t) => (t.name === 'Plates' ? { ...t, place: { slot: 2, rect: [4, 0, 8, 16] as const } } : t)) } as api.PaletteReport;
      p.refresh(sheet);
      rowEl(root, idOf('Plates')).querySelector('.thumb')!.fire('dblclick');
      expect(opened[0]).toMatchObject({ size: [16, 16], rect: [4, 0, 8, 16] });
    });

    it('a library texture opens at its full size from the worker', async () => {
      const { h, report, idOf } = withImages();
      const asked: [number, number][] = [];
      (h as { libraryTexture: unknown }).libraryTexture = async (id: number, max: number) => {
        // The row's thumbnail asks too (a small size, not drawn here); the view asks for the full size.
        if (max <= 64) return { ok: false as const, reason: 'missing' as const };
        asked.push([id, max]);
        return { ok: true as const, id, shownId: id, w: 4, h: 2, px: new Uint8Array(4 * 2 * 4), level: 0, wrapV: 'repeat' as const };
      };
      const { p, root, opened } = viewPanel(h);
      p.refresh(report);
      rowEl(root, idOf('DirtHeavy')).querySelector('.thumb')!.fire('dblclick');
      await new Promise((r) => setTimeout(r, 0));
      // Past the largest of the library's, 256 x 8192.
      expect(asked).toEqual([[12, 8192]]);
      expect(opened).toHaveLength(1);
      expect(opened[0]).toMatchObject({ title: 'DirtHeavy', url: 'data:library', size: [4, 2], depth: null, rect: null });
    });

    it("a texture on no slot yet shows its file from the textures folder, or says it can't be read", async () => {
      const { h, report, idOf, png } = withImages();
      const read: string[][] = [];
      const { p, root, opened, d } = viewPanel(h, { readSources: async (files) => (read.push([...files]), { 'textures/spare.png': png }) });
      p.refresh(report);
      rowEl(root, idOf('Spare')).querySelector('.thumb')!.fire('dblclick');
      await new Promise((r) => setTimeout(r, 0));
      expect(read).toEqual([['textures/spare.png']]);
      expect(opened[0]).toMatchObject({ title: 'Spare', size: [16, 16], rect: null });
      // The file gone: a sentence, no view.
      const gone = viewPanel(h);
      gone.p.refresh(report);
      rowEl(gone.root, idOf('Spare')).querySelector('.thumb')!.fire('dblclick');
      await new Promise((r) => setTimeout(r, 0));
      expect(gone.opened).toEqual([]);
      expect(gone.d.said).toEqual([[TEXT.surface.imageView.cantRead('Spare'), 'problem']]);
      void d;
    });

    it('the hull material has nothing to show: View image is grayed with the reason, and a double click says it', () => {
      const { h, report, idOf } = withImages();
      const { p, root, opened, d } = viewPanel(h);
      p.refresh(report);
      const hull = report.textures.find((t) => t.kind === 'material')!;
      expect(hull.id).toBe(idOf('Hull material'));
      const entry = rowMenu({ kind: 'material', slot: null, used: false }, { kind: 'none', why: TEXT.surface.imageView.noImageMaterial }, []).find((c) => c.id === 'view')!;
      expect(entry).toMatchObject({ enabled: false, why: TEXT.surface.imageView.noImageMaterial, label: TEXT.surface.rowMenu.view });
      rowEl(root, hull.id).querySelector('.thumb')!.fire('dblclick');
      expect(opened).toEqual([]);
      expect(d.said).toEqual([[TEXT.surface.imageView.noImageMaterial, 'note']]);
    });

    it("a slot's menu starts with View image, which shows the slot's whole picture", async () => {
      const { h, report } = withImages();
      const entries = slotMenu(report.slots[2]!, report.slots);
      expect(entries[0]).toMatchObject({ action: 'view', label: TEXT.surface.slotMenu.view, enabled: true });
      expect(slotMenu({ ...report.slots[9]! }, report.slots)[0]).toMatchObject({ action: 'view', enabled: false, why: TEXT.surface.imageView.noImageSlot });
      const { p, opened } = viewPanel(h);
      p.refresh(report);
      await p.viewSlot(2);
      expect(opened[0]).toMatchObject({ title: TEXT.surface.slotLabel(2), size: [16, 16], depth: 'one', rect: null });
    });

    it('a late answer is dropped once the panel is gone, and the view it opened earlier is closed with it', async () => {
      const { h, report, idOf, png } = withImages();
      // The worker's answer for a library texture is held until the test lets it go.
      let release!: () => void;
      const gate = new Promise<void>((r) => (release = r));
      (h as { libraryTexture: unknown }).libraryTexture = async (id: number, max: number) => {
        if (max <= 64) return { ok: false as const, reason: 'missing' as const };
        await gate;
        return { ok: true as const, id, shownId: id, w: 4, h: 2, px: new Uint8Array(32), level: 0, wrapV: 'repeat' as const };
      };
      let closed = 0;
      const { p, root, opened } = viewPanel(h, { closeView: () => void closed++ });
      p.refresh(report);
      rowEl(root, idOf('DirtHeavy')).querySelector('.thumb')!.fire('dblclick');
      p.dispose();
      expect(closed).toBe(1);
      release();
      await new Promise((r) => setTimeout(r, 0));
      expect(opened).toEqual([]);
      // The same for a file read: the panel gone before the bytes come back.
      let give!: (b: Record<string, Uint8Array>) => void;
      const late = new Promise<Record<string, Uint8Array>>((r) => (give = r));
      const f = viewPanel(h, { readSources: () => late });
      f.p.refresh(report);
      rowEl(f.root, idOf('Spare')).querySelector('.thumb')!.fire('dblclick');
      f.p.dispose();
      give({ 'textures/spare.png': png });
      await new Promise((r) => setTimeout(r, 0));
      expect(f.opened).toEqual([]);
    });

    it('a slower answer never replaces the view asked for after it', async () => {
      const { h, report, idOf, png } = withImages();
      let give!: (b: Record<string, Uint8Array>) => void;
      const slow = new Promise<Record<string, Uint8Array>>((r) => (give = r));
      const { p, root, opened } = viewPanel(h, { readSources: () => slow });
      p.refresh(report);
      // First View image on the file (slow), then on a picture of its own (at once).
      rowEl(root, idOf('Spare')).querySelector('.thumb')!.fire('dblclick');
      rowEl(root, idOf('Plates')).querySelector('.thumb')!.fire('dblclick');
      expect(opened.map((o) => o.title)).toEqual(['Plates']);
      give({ 'textures/spare.png': png });
      await new Promise((r) => setTimeout(r, 0));
      expect(opened.map((o) => o.title)).toEqual(['Plates']);
    });

    it('the row and slot tips name the double click and the menu', () => {
      expect(TEXT.surface.rowTip).toContain(TEXT.surface.rowMenu.view);
      expect(TEXT.surface.slotTip).toContain(TEXT.surface.slotMenu.view);
      const { h, report, idOf } = withImages();
      const { p, root } = viewPanel(h);
      p.refresh(report);
      expect(rowEl(root, idOf('Plates')).title).toBe(TEXT.surface.rowTip);
    });
  });
});
