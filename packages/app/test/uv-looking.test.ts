// SPDX-License-Identifier: MIT
// The pane while nothing is picked: the open texture's strips, what each is used for, and lighting them; and Edit Strips on the
// same picture (surface/uv-editor.ts, surface/pane).
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TEXT } from '../src/shared/text';
import { mapping } from '../src/renderer/surface/sheets/strips';
import { bandsOf } from '../src/renderer/surface/use-faces';
import { acrossWords, areaWords, kindWords, laidWord, roomWords } from '../src/renderer/surface/use-words';
import { SurfaceTools } from '../src/renderer/surface/surface-tools';
import { forgetRepeatChoices } from '../src/renderer/surface/uv-editor';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { key, sheetRig, tick } from './helpers/sheet-rig';

vi.mock('../src/renderer/icons', () => ({ icon: () => new FakeEl('svg') }));

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => {
  dom = installFakeDom();
  const w = globalThis.window as unknown as Record<string, unknown>;
  w.addEventListener = w.removeEventListener = () => undefined;
  forgetRepeatChoices();
  Object.assign(mapping, { lay: 'proportions', taper: 'auto', flip: false, turn: false, last: null });
  mapping.ticks.clear();
});
afterEach(() => dom.restore());

/** The sample's strips as they are after one was drawn and named by the next free number. */
const renumbered = (b: api.TrimBandsInput): api.TrimBandsInput => ({ ...b, bands: b.bands.map((x) => ({ ...x, name: x.id === 'band-2' ? 'Strip 23' : x.id === 'band-3' ? 'Pipes' : x.name })), boxes: b.boxes!.map((x) => ({ ...x, name: 'Piece 9' })) });

type Rig = Awaited<ReturnType<typeof sheetRig>>;
const t = TEXT.surface.pane;
const strip = (n: number) => TEXT.surface.sheets.picture.stripName(n);
const say = (r: Rig) => r.el.querySelector('.pane-say')!.textContent;
const near = (a: readonly number[], b: readonly number[]) => a.forEach((x, i) => expect(Math.abs(x - b[i]!)).toBeLessThan(0.01));
const corners = (r: Rig) => [...r.ed.uvCanvas.toPx([0, 1]), ...r.ed.uvCanvas.toPx([1, 0])];
const turn = (r: Rig, name: string) => r.el.querySelector(`[data-toggle="${name}"]`)!.click();

describe('opening a texture', () => {
  it('picks nothing, and shows its strips and its pieces', async () => {
    const r = await sheetRig();
    expect(r.ed.stage).toBe('looking');
    expect([r.pick.faces(), r.w.selection.ids, r.sent, r.host.sent]).toEqual([[], [], [], []]);
    expect(r.rows()).toEqual(['band-1', 'band-2', 'band-3', 'pieces']);
    expect([r.el.querySelector('.pane-name')!.textContent, r.el.querySelector('.pane-kind')!.textContent]).toEqual(['trim.png', TEXT.surface.use.sheet(TEXT.surface.use.and(TEXT.surface.use.strips(3), TEXT.surface.use.pieces(1)))]);
    expect(say(r)).toBe(t.say.point);
    // Three strips of 64, 16 and 128 of 256 rows; 16 and 148 rows that no face shows.
    expect(r.el.querySelector('.uv-figures')!.textContent).toBe(`${t.share('81')} ${t.hatched(164)}`);
  });

  it('a row says what its strip is used for', async () => {
    const r = await sheetRig();
    const u = r.host.use!;
    const [one, , three] = u.places;
    const row = r.row('band-1')!;
    for (const words of ['1', kindWords(one!), roomWords(one!, u), areaWords(one!.area, 'm'), laidWord(one!, u), acrossWords(one!, 'm')]) expect(row.text()).toContain(words);
    expect(r.row('band-3')!.text()).toContain(TEXT.surface.use.none);
    expect(three!.area).toBe(0);
    expect(r.row('band-3')!.querySelector('.strip-bar')!.style.width).toBe('0px');
    expect(r.row('pieces')!.text()).toContain(TEXT.surface.use.pieces(1));
    expect(r.row('pieces')!.text()).toContain(t.onParts(1));
  });

  it('a name goes first', async () => {
    const r = await sheetRig({ use: (u) => ({ ...u, places: u.places.map((p) => (p.id === 'band-1' ? { ...p, name: 'Baseboard' } : p)) }) });
    const what = r.row('band-1')!.querySelector('.strip-what')!;
    expect(what.children.map((c) => c.textContent)).toEqual(['Baseboard', t.onIn(TEXT.surface.use.kinds.walls, TEXT.surface.use.everyRoomAfter)]);
  });

  it('a sheet that no face shows divides nothing by zero', async () => {
    const none = { faces: 0, parts: 0, doors: 0, area: 0, kinds: [], rooms: [], laid: { trueSize: 0, even: 0, stretched: 0 }, across: [0, 0, 0], scale: [0, 0] } as const;
    const r = await sheetRig({ notes: true, use: (u) => ({ ...u, faces: 0, parts: 0, area: 0, places: u.places.map((p) => ({ ...p, ...none })), faceRows: new Int32Array(0), storedRows: new Int32Array(0), edgeAt: new Float32Array(0), edgeUv: new Float32Array(0), edgeOf: new Int32Array(0) }) });
    expect(r.rows()).toHaveLength(4);
    for (const id of r.rows()) {
      expect(r.row(id!)!.text()).toContain(TEXT.surface.use.none);
      expect(r.row(id!)!.text()).not.toMatch(/NaN|Infinity|undefined/);
      expect(r.row(id!)!.querySelector('.strip-bar')!.style.width).toBe('0px');
    }
    expect(say(r)).toBe(t.say.unused);
    r.row('band-1')!.fire('pointerenter');
    expect(r.open.lit()).toBeNull();
  });

  it('strips in the notes stand with their names before the core has answered, and the picture stands where it will', async () => {
    const r = await sheetRig({ notes: true, use: null });
    expect(r.rows()).toEqual(['band-1', 'band-2', 'band-3', 'pieces']);
    expect(r.row('band-2')!.text()).toContain(strip(2));
    const before = corners(r);
    const known = await sheetRig({ notes: true });
    near(corners(known), before);
    // A picture as tall as a sheet's waits there too, with nothing beside it.
    const found = await sheetRig({ use: null });
    near(corners(found), before);
    expect(found.rows()).toEqual([]);
  });

  it('the picture stands at one place and size in both states', async () => {
    for (const size of [[1000, 600], [560, 600], [1180, 940]] as const) {
      const r = await sheetRig({ size, uvs: [[0.1, 0.8], [0.9, 0.8], [0.9, 0.95]] });
      const before = corners(r);
      near(before.slice(0, 2), [14, 32]);
      await r.pickFaces([{ part: r.a, faces: [0] }]);
      expect(r.ed.stage).toBe('editing');
      near(corners(r), before);
      await r.pickFaces([]);
      expect(r.ed.stage).toBe('looking');
      near(corners(r), before);
    }
  });

  it('with none open the pane says how to begin, and it shows the last one again when it is opened anew', async () => {
    const r = await sheetRig({ open: null });
    expect(say(r)).toBe(TEXT.surface.uv.openOne);
    expect(r.rows()).toEqual([]);
    r.texture.set('tex-1');
    await tick();
    expect(r.rows()).toHaveLength(4);
    // The pane closes with the tab, and the open texture stays: a new editor on it has the rows at once.
    r.ed.dispose();
    expect(r.open.use).not.toBeNull();
    const { UvEditor } = await import('../src/renderer/surface/uv-editor');
    const { CountingRenderer, manualSchedule } = await import('./helpers/uv-rig');
    const el = new FakeEl('div');
    const again = new UvEditor(r.w.ctx, el as never, r.pick, { renderer: () => new CountingRenderer(), schedule: manualSchedule().schedule, chosen: () => r.texture.now, onChosen: (fn) => r.texture.onChange(fn), open: r.open, sheets: r.sheets });
    expect(el.querySelectorAll('.strip-row')).toHaveLength(4);
    again.dispose();
  });
});

describe('lighting', () => {
  it('pointing lights, a click keeps, a second click or Esc lets go: on the picture, on the shape and on the row', async () => {
    const r = await sheetRig();
    const shape = r.ed['shapes'].shapes.find((s) => s.id === 'band-1')!;
    const spots: [string, () => void, () => void, () => void][] = [
      ['picture', () => r.over(r.at(32, 30)), () => r.click(r.at(32, 30)), () => r.area.fire('pointerleave')],
      ['shape', () => r.over([(shape.x0 + shape.x1) / 2, (shape.a + shape.b + shape.c + shape.d) / 4]), () => r.click([(shape.x0 + shape.x1) / 2, (shape.a + shape.b + shape.c + shape.d) / 4]), () => r.area.fire('pointerleave')],
      ['row', () => r.row('band-1')!.fire('pointerenter'), () => r.row('band-1')!.fire('click', { detail: 1 }), () => r.row('band-1')!.fire('pointerleave')],
    ];
    for (const [where, point, click, leave] of spots) {
      point();
      expect(r.open.hot, where).toEqual({ place: 'band-1' });
      expect(r.row('band-1')!.classList.contains('lit'), where).toBe(true);
      expect(r.row('band-2')!.classList.contains('lit'), where).toBe(false);
      click();
      expect(r.open.held, where).toEqual({ place: 'band-1' });
      expect(r.row('band-1')!.getAttribute('aria-pressed'), where).toBe('true');
      expect(say(r), where).toBe(t.say.held(strip(1)));
      leave();
      expect([r.open.hot, r.open.held], where).toEqual([null, { place: 'band-1' }]);
      click();
      expect(r.open.held, where).toBeNull();
      leave();
    }
    expect(say(r)).toBe(t.say.point);
    // A click on nothing lets go too.
    r.click(r.at(32, 30));
    r.click(r.at(32, 70));
    expect(r.open.held).toBeNull();
    expect([r.pick.faces(), r.sent]).toEqual([[], []]);
  });

  it('a held strip stays lit as the pane is drawn anew, and what the ship lights is not put out by that', async () => {
    const r = await sheetRig();
    r.open.hold({ place: 'band-2' });
    r.open.point({ place: 'band-1' });
    r.ed.refresh();
    expect([r.open.held, r.open.hot]).toEqual([{ place: 'band-2' }, { place: 'band-1' }]);
    expect(r.row('band-1')!.classList.contains('lit')).toBe(true);
    // What the pane itself lit goes out as it closes; what is kept stays.
    r.over(r.at(32, 30));
    r.ed.dispose();
    expect([r.open.held, r.open.hot]).toEqual([{ place: 'band-2' }, null]);
  });

  it('pointing at a piece lights its places on the ship, and its row all of them', async () => {
    const r = await sheetRig();
    r.over(r.at(16, 249));
    expect(r.open.hot).toEqual({ place: 'box-4', islands: [5, 6] });
    expect(r.row('pieces')!.classList.contains('lit')).toBe(true);
    r.row('pieces')!.fire('pointerenter');
    expect(r.open.hot).toEqual({ place: null, islands: [5, 6] });
    r.row('pieces')!.fire('click', { detail: 1 });
    expect(say(r)).toBe(t.say.heldPieces);
  });

  it('Up and Down go to the next strip, and not while a name is typed; Esc lets go', async () => {
    const r = await sheetRig();
    // As the page asks it, before the pane and the view: with the pane open, or the strip's card alone.
    const state = { editor: r.ed as typeof r.ed | null, open: r.open, detailing: true, editorOpen: true, aims: new Set<string>(), faces: () => r.pick.faces() };
    const press = (code: string, target?: unknown): boolean => SurfaceTools.prototype['lookKey'].call(state as never, key(code, target));
    const held = () => r.open.held?.place ?? null;
    // With none kept and the pointer elsewhere the keys are the view's.
    expect([press('ArrowDown'), press('Escape'), held()]).toEqual([false, false, null]);
    r.area.fire('pointerenter');
    expect([press('ArrowDown'), held()]).toEqual([true, 'band-1']);
    r.area.fire('pointerleave');
    expect([press('ArrowDown'), held()]).toEqual([true, 'band-2']);
    expect([press('ArrowUp'), press('ArrowUp'), held()]).toEqual([true, true, 'box-4']);
    expect([press('ArrowDown', { tagName: 'INPUT' }), press('Escape', { tagName: 'INPUT' }), held()]).toEqual([false, false, 'box-4']);
    // Not while a tool aims at faces, nor in Materials with the pane closed.
    state.aims.add('mark');
    expect([press('Escape'), held()]).toEqual([false, 'box-4']);
    state.aims.clear();
    Object.assign(state, { detailing: false, editorOpen: false });
    expect(press('Escape')).toBe(false);
    Object.assign(state, { detailing: true, editorOpen: true });
    // The Pan button goes off first: that Esc is the editor's.
    r.ed.panTool = true;
    expect([press('Escape'), held()]).toEqual([false, 'box-4']);
    r.ed.panTool = false;
    // With the pane closed they work for the card.
    Object.assign(state, { editor: null, editorOpen: false });
    expect([press('ArrowUp'), held()]).toEqual([true, 'band-3']);
    expect([press('Escape'), held()]).toEqual([true, null]);
    // While faces are laid every key is as it was.
    await r.pickFaces([{ part: r.a, faces: [0] }]);
    r.open.hold({ place: 'band-1' });
    expect([press('ArrowDown'), press('Escape'), held()]).toEqual([false, false, 'band-1']);
  });

  it('a double click renames, and saves a found sheet with it', async () => {
    const r = await sheetRig();
    const row = () => r.row('band-1')!;
    row().fire('click', { detail: 1 });
    row().fire('click', { detail: 2 });
    row().fire('dblclick');
    expect(r.open.held).toEqual({ place: 'band-1' });
    const box = row().querySelector('.strip-name')!;
    expect((document as unknown as { activeElement: unknown }).activeElement).toBe(box);
    // An answer that comes meanwhile leaves the field, and what is typed in it.
    box.value = 'Baseboard';
    r.ed.refresh();
    expect(row().querySelector('.strip-name')).toBe(box);
    box.fire('keydown', { code: 'Enter' });
    await tick();
    expect(r.sent).toHaveLength(1);
    expect(r.sent[0]).toEqual({ label: TEXT.surface.sheets.picture.steps.rename('Baseboard'), edits: [api.setTrimBands('tex-1', bandsOf(r.host.use!, new Map([['band-1', 'Baseboard']])))] });
    // Esc leaves the name as it was.
    row().fire('dblclick');
    const again = row().querySelector('.strip-name')!;
    again.value = 'Other';
    again.fire('keydown', { code: 'Escape' });
    await tick();
    expect([r.sent.length, row().querySelector('.strip-name')]).toEqual([1, null]);
  });
});

describe('the switches', () => {
  it('Strips off gives the picture the whole pane and brings back Repeat', async () => {
    const r = await sheetRig();
    const repeat = r.el.querySelector('[data-toggle="repeat"]')!;
    expect(repeat.hidden).toBe(true);
    turn(r, 'strips');
    expect(r.rows()).toEqual([]);
    expect([repeat.hidden, say(r)]).toEqual([false, t.say.stripsOff]);
    const b = r.ed.frameBox();
    expect(b).toEqual([0, 0, 1, 1]);
    expect(r.ed.uvCanvas.pxPerUv).toBeCloseTo(0.9 * Math.min(1000 / 0.25, 600), 6);
    // A spot of the picture lights what shows it.
    r.over(r.at(32, 30));
    expect(r.open.hot).toEqual({ place: null, islands: [0, 1] });
    turn(r, 'strips');
    expect(r.rows()).toHaveLength(4);
    near(corners(r).slice(0, 2), [14, 32]);
  });

  it('a texture without strips opens that way, and a spot lights its faces', async () => {
    const r = await sheetRig({ use: (u) => ({ ...u, sheet: false, places: [], unused: [], faceRows: u.faceRows.map((v, i) => (i % 4 ? v : -1)) }) });
    expect([r.rows(), r.el.querySelector('[data-toggle="strips"]')!.hidden, say(r)]).toEqual([[], true, t.say.picture]);
    expect(r.el.querySelector('.uv-figures')!.textContent).toBe(t.covers('7', 7, areaWords(97, 'm')));
    r.over(r.at(48, 30));
    expect(r.open.hot).toEqual({ place: null, islands: [0, 1] });
    r.over(r.at(48, 70));
    expect(r.open.hot).toBeNull();
    r.click(r.at(48, 30));
    expect([r.open.held, say(r)]).toEqual([{ place: null, islands: [0, 1] }, t.say.heldSpot]);
  });

  it('Faces draws the faces over the picture', async () => {
    const r = await sheetRig();
    const { traceLines } = r.ed.uvCanvas;
    expect(traceLines.visible).toBe(false);
    turn(r, 'faces');
    const p = traceLines.geometry.getAttribute('position') as THREE.BufferAttribute;
    const lines = Array.from({ length: p.count / 2 }, (_, i) => [p.getX(i * 2), p.getY(i * 2), p.getX(i * 2 + 1), p.getY(i * 2 + 1)]);
    expect(lines.flat().every((v) => v >= 0 && v <= 1)).toBe(true);
    // Face 2 runs from u 0.5 to 2.5: its lower edge is drawn in three pieces.
    const low = lines.filter((l) => Math.abs(l[1]! - 0.75) < 1e-6 && Math.abs(l[3]! - 0.75) < 1e-6).map((l) => [l[0], l[2]]);
    expect(low).toEqual(expect.arrayContaining([[0.5, 1], [0, 1], [0, 0.5]]));
    // Off while faces are laid.
    await r.pickFaces([{ part: r.a, faces: [0] }]);
    expect(traceLines.visible).toBe(false);
  });
});

describe('the room there is', () => {
  it("rows that don't fit scroll, and the shapes follow", async () => {
    const r = await sheetRig({ size: [560, 600], use: (u) => ({ ...u, places: Array.from({ length: 60 }, (_, i) => ({ ...u.places[0]!, id: `band-${i + 1}`, name: `Strip ${i + 1}`, rect: [0, i * 4, 64, 4] as const })) }) });
    const list = r.el.querySelector('.strip-list')!;
    const shape = () => r.ed['shapes'].shapes[2]!;
    const [before, top] = [shape(), Number.parseFloat(r.row('band-3')!.style.top!)];
    list.fire('wheel', { deltaY: 44, deltaMode: 0 });
    expect([shape().d, shape().a]).toEqual([before.d - 44, before.a]);
    expect(Number.parseFloat(r.row('band-3')!.style.top!)).toBe(top - 44);
    // Not past the ends.
    list.fire('wheel', { deltaY: -500, deltaMode: 0 });
    expect(shape()).toEqual(before);
    // A strip that is kept lit by the keys comes into sight: the last of 60 rows of 22 px, over 6 px that stay free.
    r.open.step(1);
    r.open.step(-1);
    expect(r.open.held).toEqual({ place: 'band-60' });
    const row = r.row('band-60')!;
    expect(32 + Number.parseFloat(row.style.top!) + 22).toBe(600 - 6);
    r.open.step(1);
    expect(Number.parseFloat(r.row('band-1')!.style.top!)).toBe(0);
  });

  it('holds from a wide pane to a narrow one, where the bars go', async () => {
    const r = await sheetRig({ size: [1000, 600] });
    expect(r.row('band-1')!.querySelector('.strip-bar')).not.toBeNull();
    r.ed.resized(560, 400);
    expect(r.row('band-1')!.querySelector('.strip-bar')).toBeNull();
    expect(r.row('band-1')!.text()).toContain(areaWords(64, 'm'));
    near(corners(r).slice(0, 2), [14, 32]);
  });

  // The stand-in gives each letter 7 px, so what fits is a matter of the English words' length.
  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('in a narrow pane what a strip is on is not cut: the bars go, then how it is laid, which the tip has', async () => {
    const mixed = (u: api.TrimUse): api.TrimUse => ({ ...u, places: u.places.map((p) => (p.id === 'band-1' ? { ...p, kinds: [{ kind: 'walls', area: 34 }, { kind: 'ceilings', area: 30 }] } : p)) });
    const r = await sheetRig({ use: mixed, size: [1000, 600] });
    const u = r.host.use!;
    const words = kindWords(u.places[0]!);
    expect(words).toBe(TEXT.surface.use.and(TEXT.surface.use.kinds.walls, TEXT.surface.use.kindsAfter.ceilings));
    /** What the use has left of the row, and how wide it is by the stand-in's 7 px a letter. */
    const room = (): number => {
      const list = Number.parseFloat(r.el.querySelector('.strip-list')!.style.width!) - 8;
      const fixed = [...r.row('band-1')!.style.gridTemplateColumns!.matchAll(/(\d+)px/g)].map((m) => Number(m[1])).filter((v) => v > 0);
      return list - fixed.reduce((n, v) => n + v, 0) - 8 * fixed.length;
    };
    const heads = () => r.el.querySelector('.strip-heads')!.children.map((x) => x.textContent);
    expect(heads()).toEqual([t.heads.strip, t.heads.area, t.heads.laid]);
    // As it opens in a window of 1280 x 720.
    r.ed.resized(468, 500);
    expect(room()).toBeGreaterThanOrEqual(words.length * 7);
    expect(heads()).toEqual([t.heads.strip, t.heads.areaShort]);
    expect(r.row('band-1')!.querySelector('.strip-laid')).toBeNull();
    expect(r.row('band-1')!.title).toContain(laidWord(u.places[0]!, u));
    expect(r.row('band-1')!.text()).toContain(areaWords(64, 'm'));
  });

  it('a zoom and a pan take the shapes along, and Home puts the picture back', async () => {
    const r = await sheetRig();
    const before = corners(r);
    r.area.fire('wheel', { clientX: 40, clientY: 100, deltaY: -1 });
    r.flush();
    const s = r.ed['shapes'].shapes[0]!;
    expect(s.a).toBeCloseTo(r.at(0, 0)[1], 6);
    r.area.fire('pointerenter');
    r.ed.key(key('Home'));
    near(corners(r), before);
  });
});

describe('other states', () => {
  it('the key for a box does nothing while one looks, and leaves no crosshair', async () => {
    const r = await sheetRig();
    r.area.fire('pointerenter');
    expect(r.ed.key(key('KeyB'))).toBe(true);
    expect([r.el.classList.contains('box-armed'), r.ed.escapes]).toEqual([false, false]);
    await r.pickFaces([{ part: r.a, faces: [0] }]);
    r.ed.key(key('KeyB'));
    expect(r.el.classList.contains('box-armed')).toBe(true);
  });

  it('Sync with a part open in edit mode is editing with nothing picked', async () => {
    const r = await sheetRig();
    r.ed.sync = true;
    await tick();
    expect(r.ed.stage).toBe('editing');
    expect(r.ed.view.faces.map((f) => [f.part, f.face])).toEqual([[r.a, 0], [r.a, 1], [r.a, 2]]);
    expect(r.el.querySelector('.uv-picks')!.hidden).toBe(true);
    r.ed.sync = false;
    expect(r.ed.stage).toBe('looking');
  });

  it('a texture on a shared sheet shows its own piece', async () => {
    const r = await sheetRig({ use: (u) => ({ ...u, sheet: false, places: [], unused: [], problem: 'shared' }) });
    const { surface } = r.host.companion as unknown as { surface: { textures: { id: string }[] } };
    r.host.companion = { ...r.host.companion, surface: { ...surface, textures: surface.textures.map((x) => (x.id === 'tex-1' ? { ...x, place: { slot: 4, rect: [0, 0, 32, 64] } } : x)) } } as never;
    r.ed.refresh();
    expect(r.rows()).toEqual([]);
    expect(r.ed.uvCanvas.background.rect).toEqual([0, 0.75, 0.5, 1]);
    // The rest of the sheet is dimmed, the piece isn't.
    expect(r.ed.uvCanvas.mask.visible || r.ed.uvCanvas.dims.children.length > 0).toBe(true);
  });

  it('a guess that was put away is a picture', async () => {
    const r = await sheetRig();
    r.open.putAway();
    expect([r.rows(), r.el.querySelector('.pane-kind')!.textContent, say(r)]).toEqual([[], TEXT.surface.use.pictureSize(64, 256), t.say.picture]);
  });
});

describe('Edit Strips in place', () => {
  it("the picture doesn't move when Edit Strips starts or ends", async () => {
    const r = await sheetRig();
    const before = corners(r);
    r.ed.editStrips(true);
    await tick();
    expect(r.ed.stage).toBe('strips');
    near(corners(r), before);
    // The rows stand with their names, and the strips that were found lie dashed on the picture.
    expect(r.rows()).toEqual(['band-1', 'band-2', 'band-3', 'pieces']);
    expect(r.row('band-1')!.text()).toContain(strip(1));
    expect(r.el.querySelectorAll('.tp-mark.dashed')).toHaveLength(4);
    r.ed.editStrips(false);
    expect([r.ed.stage, r.el.querySelector('.trim-picture')]).toEqual(['looking', null]);
    near(corners(r), before);
  });

  it('on a sheet of the notes a row takes its strip in hand, and the marks lie on the picture', async () => {
    const r = await sheetRig({ notes: true });
    r.ed.editStrips(true);
    await tick();
    r.row('band-2')!.fire('click');
    expect(r.el.querySelector('.tp-mark.on')!.dataset.region).toBe('band-2');
    expect(r.row('band-2')!.classList.contains('picked')).toBe(true);
    const marks = () => r.el.querySelector('.tp-marks')!.style;
    const [x, y] = r.at(0, 0);
    expect([Number.parseFloat(marks().left!), Number.parseFloat(marks().top!)]).toEqual([x, y]);
    r.area.fire('wheel', { clientX: 40, clientY: 100, deltaY: -1 });
    r.flush();
    expect(Number.parseFloat(marks().top!)).toBeCloseTo(r.at(0, 0)[1], 6);
    // Pointing and clicking light nothing meanwhile, and nothing is picked.
    r.over(r.at(32, 30));
    r.click(r.at(32, 30));
    expect([r.open.hot, r.open.held, r.pick.faces()]).toEqual([null, null, []]);
  });

  it('the boxes on the picture say what the rows say, for strips that were numbered otherwise', async () => {
    const r = await sheetRig({ notes: true, strips: renumbered, use: (u) => ({ ...u, places: u.places.map((p) => (p.id === 'band-1' ? p : { ...p, name: p.id === 'band-2' ? 'Strip 23' : p.id === 'band-3' ? 'Pipes' : 'Piece 9' })) }) });
    r.ed.editStrips(true);
    await tick();
    const box = (id: string) => r.el.querySelector(`[data-name="${id}"]`)!.value;
    expect([box('band-1'), box('band-2'), box('band-3'), box('box-4')]).toEqual([strip(1), strip(2), 'Pipes', TEXT.surface.sheets.picture.pieceName(1)]);
    for (const id of ['band-1', 'band-2', 'band-3']) expect(r.row(id)!.text(), id).toContain(box(id));
  });

  it('Esc ends it, Done says where to go on, and another texture ends it too', async () => {
    const r = await sheetRig({ notes: true });
    r.area.fire('pointerenter');
    r.ed.editStrips(true);
    await tick();
    expect(r.ed.key(key('KeyG'))).toBe(true);
    expect(r.ed.busy).toBe(false);
    expect(r.ed.key(key('Escape'))).toBe(true);
    expect(r.ed.stage).toBe('looking');
    expect(r.w.said.at(-1)).toBe(TEXT.surface.sheets.picture.next);
    r.ed.editStrips(true);
    r.texture.set('tex-2');
    expect(r.ed.stage).toBe('looking');
    expect(r.el.querySelector('.trim-picture')).toBeNull();
  });
});
