// SPDX-License-Identifier: MIT
// The pane while faces are picked: Map in the rows, the ways to lay, Map to Best Strips, Options and the UV commands
// (surface/uv-editor.ts, surface/pane). What the core answers of best strips stands in here; Map on a found sheet is on the core
// itself in trim-on-core.test.ts.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TEXT } from '../src/shared/text';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { registerSheetActions } from '../src/renderer/surface/sheets/sheets-panel';
import { bestLines, bestNow, forgetBest, layNow, mapping, notesShown, renameStrip, stripsOn, ticked } from '../src/renderer/surface/sheets/strips';
import { bandsOf } from '../src/renderer/surface/use-faces';
import { kindWords } from '../src/renderer/surface/use-words';
import { forgetRepeatChoices } from '../src/renderer/surface/uv-editor';
import { formatLength } from '../src/renderer/units';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { key, sheetRig, tick, type SheetRigOptions } from './helpers/sheet-rig';

const core = vi.hoisted(() => ({ best: [] as unknown[], on: null as unknown }));
vi.mock('@drydock-soh/core/api', async (real) => {
  const all = await real<typeof api>();
  return {
    ...all,
    bestStrips: (...a: unknown[]) => core.best[((a[4] as api.BestOptions).attempt ?? 0) % core.best.length],
    stripsOfFaces: (...a: Parameters<typeof api.stripsOfFaces>) => core.on ?? all.stripsOfFaces(...a),
  };
});
vi.mock('../src/renderer/icons', () => ({ icon: () => new FakeEl('svg') }));

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => {
  dom = installFakeDom();
  const w = globalThis.window as unknown as Record<string, unknown>;
  w.addEventListener = w.removeEventListener = () => undefined;
  forgetRepeatChoices();
  forgetBest();
  Object.assign(mapping, { lay: 'proportions', taper: 'auto', flip: false, turn: false, leaveTextured: true, last: null });
  mapping.ticks.clear();
  Object.assign(core, { best: [], on: null });
});
afterEach(() => dom.restore());

type Rig = Awaited<ReturnType<typeof sheetRig>>;
const t = TEXT.surface.pane;
const s = TEXT.surface.sheets;
/** What an unnamed strip or piece is called on the page. */
const strip = (n: number): string => s.picture.stripName(n);
const pieceNo = (n: number): string => s.picture.pieceName(n);
/** The pane with face 0 of part a picked, or those that `pick` names. */
async function editing(o: SheetRigOptions = {}, pick?: (r: Rig) => api.UvSelection[]) {
  const r = await sheetRig(o);
  await r.pickFaces(pick?.(r) ?? [{ part: r.a, faces: [0] }]);
  return r;
}
const button = (r: Rig, text: string): FakeEl | undefined => r.el.all().find((b) => b.tagName === 'button' && b.text() === text);
const map = (r: Rig, id: string) => r.row(id)!.querySelector('.strip-map')!;
const tickOf = (r: Rig, id: string) => r.el.querySelector(`[data-strip="${id}"]`)!.querySelector('.strip-tick')!;
const classed = (r: Rig, cls: string) => r.el.querySelectorAll('.strip-row').filter((x) => x.classList.contains(cls)).map((x) => x.dataset.strip);

describe('the picked faces', () => {
  it('lie on the picture in amber, and their strips are lit; pointing changes only the white', async () => {
    const r = await editing({}, (x) => [{ part: x.a, faces: [0] }, { part: x.b, faces: [1] }]);
    expect(r.ed.view.faces.map((f) => [f.part, f.face])).toEqual([[r.a, 0], [r.b, 1]]);
    expect(r.ed.uvCanvas.baseLines.geometry.getAttribute('position').count).toBeGreaterThan(0);
    expect(classed(r, 'used')).toEqual(['band-1', 'pieces']);
    r.row('band-2')!.fire('pointerenter');
    expect(r.open.hot).toEqual({ place: 'band-2' });
    expect([classed(r, 'used'), classed(r, 'lit')]).toEqual([['band-1', 'pieces'], ['band-2']]);
    r.row('band-2')!.fire('pointerleave');
    expect([classed(r, 'used'), classed(r, 'lit')]).toEqual([['band-1', 'pieces'], []]);
  });

  it("the notes' strips are core's to name", async () => {
    core.on = [{ faces: [], texture: 'tex-1', strip: 'band-2' }, { faces: [], texture: 'tex-2', strip: 'band-1' }, { faces: [], texture: 'tex-1', strip: null }];
    const r = await editing({ notes: true });
    expect(classed(r, 'used')).toEqual(['band-2']);
    expect(r.row('band-2')!.title).toBe(s.strips.litTip(strip(2)));
  });

  it('faces laid far along a strip are in sight at once', async () => {
    const r = await editing({ uvs: [[37.25, 0.8], [38, 0.8], [38, 0.95]] });
    const [x, y] = r.ed.uvCanvas.toPx([37, 1]);
    expect(x).toBeCloseTo(14, 2);
    expect(y).toBeCloseTo(32, 2);
    // The picture repeats along only.
    expect(r.ed.uvCanvas.repeat).toBe('along');
  });

  it('a row has its picture, number, what it is on, its height at true size and Map', async () => {
    const r = await editing();
    const [one] = r.host.use!.places;
    const row = r.row('band-1')!;
    for (const words of ['1', kindWords(one!), formatLength(4, 'm'), s.trim.map]) expect(row.text()).toContain(words);
    expect(row.querySelector('.strip-area')).toBeNull();
    // Of the pieces one is chosen first.
    expect(map(r, 'pieces').textContent).toBe(t.choose);
  });

  it('the figures count what is picked', async () => {
    const r = await editing({}, (x) => [{ part: x.a, faces: [0, 1, 2, 3, 5] }]);
    const on = TEXT.surface.use.strips(2);
    const counts = r.el.querySelector('.uv-picks')!;
    expect(counts.text()).toBe(`${t.picked('3', 3)}${t.on(on)}${t.others}${t.shows('1', 1)}Hull${t.comma}${t.noTexture('1', 1)}${t.end}`);
    // Then the figures of the faces shown.
    expect(r.el.querySelector('.uv-figures')!.textContent).toContain(TEXT.surface.uv.density(r.ed.figures().pxPerFt!.toFixed(1)));
    counts.querySelector('[data-texture="tex-2"]')!.click();
    expect(r.texture.now).toBe('tex-2');
    expect(r.ed.view.faces.map((f) => f.face)).toEqual([3]);
    // The pick stays as it was.
    expect(r.pick.faces()).toEqual([{ part: r.a, faces: [0, 1, 2, 3, 5] }]);
  });
});

describe('a view that was zoomed', () => {
  const EDITS: SheetRigOptions = { edits: true, uvs: [[0.1, 0.8], [0.9, 0.8], [0.9, 0.95]] };
  it('stays through an edit, framed by the key or turned by the wheel', async () => {
    const r = await editing(EDITS);
    r.ed.boxPick([-1e6, -1e6, 1e6, 1e6], 'replace');
    const home = r.ed.uvCanvas.viewSig;
    r.ed.frameSelected();
    const framed = r.ed.uvCanvas.viewSig;
    expect(framed).not.toBe(home);
    expect(await r.ed.flip('u')).toBe(true);
    await tick();
    expect(r.ed.uvCanvas.viewSig).toBe(framed);
    r.area.fire('wheel', { clientX: 60, clientY: 200, deltaY: -1 });
    const turned = r.ed.uvCanvas.viewSig;
    expect(turned).not.toBe(framed);
    await r.ed.flip('u');
    await tick();
    expect(r.ed.uvCanvas.viewSig).toBe(turned);
    // Home puts the picture back.
    r.ed.frameAll();
    expect(r.ed.uvCanvas.viewSig).toBe(home);
  });

  it('goes back with another stage or another texture', async () => {
    const r = await editing(EDITS);
    const corner = () => r.ed.uvCanvas.toPx([0, 1]);
    const home = corner();
    r.area.fire('wheel', { clientX: 60, clientY: 200, deltaY: -1 });
    expect(corner()).not.toEqual(home);
    await r.pickFaces([]);
    expect(corner()).toEqual(home);
    r.area.fire('wheel', { clientX: 60, clientY: 200, deltaY: -1 });
    r.texture.set('tex-2');
    r.texture.set('tex-1');
    await tick();
    expect(corner()).toEqual(home);
  });
});

describe('one number for a strip', () => {
  // A strip was drawn between the first two and one removed: the stored numbers are no longer those of the rows.
  const kept: SheetRigOptions = {
    notes: true,
    strips: (b) => ({ ...b, bands: b.bands.map((x, i) => ({ ...x, name: ['Strip 1', 'Strip 23', 'Strip 2'][i]! })), boxes: b.boxes!.map((x) => ({ ...x, name: 'Piece 7' })) }),
    use: (u) => ({ ...u, places: u.places.map((p, i) => ({ ...p, name: ['Strip 1', 'Strip 23', 'Strip 2', 'Piece 7'][i]! })) }),
  };

  it("the undo step, the list and Snap's menu say the row's", async () => {
    const r = await editing(kept);
    expect(r.row('band-3')!.querySelector('.strip-no')!.textContent).toBe('3');
    expect(map(r, 'band-3').title).toBe(s.trim.mapTip(strip(3)));
    map(r, 'band-3').click();
    await tick();
    expect(r.sent[0]!.label).toBe(s.steps.map(strip(3)));
    r.ed.openMenu('snap');
    const entries = r.el.querySelector('.floating-menu')!.querySelectorAll('button').map((b) => b.textContent);
    expect(entries.slice(1)).toEqual([strip(1), strip(2), strip(3), pieceNo(1)].map((n) => s.snapStrip(n)));
  });

  it('so do the lines under Map to Best Strips, and what core says of a step', async () => {
    const r = await editing(kept);
    core.best = [{ faces: 6, strips: [{ strip: 'band-3', faces: 4 }, { strip: 'band-2', faces: 2 }], none: [], textured: 0, pinned: 0, others: false }];
    Object.assign(r.host, { lastVersion: 1, lastStepVersion: 1 });
    button(r, s.strips.best)!.click();
    await tick();
    expect(bestLines(bestNow(r.host as never)!)).toEqual([[`${strip(3)} 4`, `${strip(2)} 2`].join(', ')]);
    const edits = [api.mapToStrip([{ part: r.a, faces: [0] }], 'tex-1', 'band-2', layNow())];
    expect(notesShown(r.host, edits, ['2 faces laid along Strip 23 of trim.png, on from the faces beside them.', 'cut 1 face of Mesh into 2'])).toEqual([`2 faces laid along ${strip(2)} of trim.png, on from the faces beside them.`, 'cut 1 face of Mesh into 2']);
    expect(notesShown(r.host, [api.mapToStrip([], 'tex-1', 'box-4', {})], ['1 face laid on Piece 7 of trim.png, once on each flat place.'])).toEqual([`1 face laid on ${pieceNo(1)} of trim.png, once on each flat place.`]);
  });

  it('a name that somebody typed is shown as it was typed, and what is stored stays', async () => {
    const typed: SheetRigOptions = { ...kept, strips: (b) => ({ ...b, bands: b.bands.map((x, i) => ({ ...x, name: ['Strip 1', 'Deck 5', 'Strip 2'][i]! })) }) };
    const r = await editing(typed);
    expect(stripsOn(r.host, 'tex-1')!.strips.map((x) => x.name)).toEqual([strip(1), 'Deck 5', strip(3), pieceNo(1)]);
    expect(await renameStrip(r.sheets, 'tex-1', r.host.use!, 'band-1', 'Hem')).toBe(true);
    expect((r.sent[0]!.edits[0]!.args[1] as api.TrimBandsInput).bands.map((b) => b.name)).toEqual(['Hem', 'Deck 5', 'Strip 2']);
    // Another number names nothing.
    expect(await renameStrip(r.sheets, 'tex-1', r.host.use!, 'band-3', 'Strip 8')).toBe(false);
  });
});

describe('Map in the rows', () => {
  it('lays the picked faces, also those of another texture', async () => {
    const r = await editing({ notes: true }, (x) => [{ part: x.a, faces: [0, 3] }]);
    map(r, 'band-2').click();
    await tick();
    expect(r.sent).toEqual([{ label: s.steps.map(strip(2)), edits: [api.mapToStrip([{ part: r.a, faces: [0, 3] }], 'tex-1', 'band-2', layNow())] }]);
    expect(r.texture.now).toBe('tex-1');
    // The strip mapped last says so.
    r.ed.refresh();
    expect(map(r, 'band-2').classList.contains('on')).toBe(true);
  });

  it('on a found sheet keeps the strips in the same step', async () => {
    const r = await editing();
    map(r, 'band-2').click();
    await tick();
    expect(r.sent).toEqual([{ label: s.steps.map(strip(2)), edits: [api.setTrimBands('tex-1', bandsOf(r.host.use!)), api.mapToStrip([{ part: r.a, faces: [0] }], 'tex-1', 'band-2', layNow())] }]);
  });

  it('is gray, with the reason, while Sync shows a part and nothing is picked', async () => {
    const r = await sheetRig();
    r.ed.sync = true;
    await tick();
    expect([map(r, 'band-1').disabled, map(r, 'band-1').title]).toEqual([true, s.pickFaces]);
  });

  it('the ways to lay stand over the rows', async () => {
    const r = await editing();
    const field = (k: string) => r.el.querySelector(`[data-key="${k}"]`);
    expect(r.el.querySelector('.strip-ways')!.text()).toContain(t.mapAs);
    expect(field('lay')!.children.map((o) => [o.value, o.textContent])).toEqual([['proportions', s.strips.lays.proportions], ['fit', s.strips.lays.fit], ['true', s.strips.lays.true]]);
    button(r, s.trim.flip)!.click();
    button(r, s.trim.turn)!.click();
    expect(button(r, s.trim.flip)!.getAttribute('aria-pressed')).toBe('true');
    field('taper')!.value = 'both';
    field('taper')!.fire('change');
    expect(layNow()).toEqual({ flip: true, turn: true, lay: 'proportions', taper: 'both' });
    // Faces that get lower: only where the strip keeps its proportions.
    field('lay')!.value = 'fit';
    field('lay')!.fire('change');
    expect([field('taper'), layNow().lay]).toEqual([null, 'fit']);
    expect(field('lay')!.children[2]!.disabled).toBe(false);
  });

  it('without a scale there is no true size and no best strip, with the reason; Map goes on', async () => {
    const r = await editing({ use: (u) => ({ ...u, pxPerFt: null }) });
    const full = r.el.querySelector('[data-key="lay"]')!.children[2]!;
    expect([full.disabled, full.title]).toEqual([true, s.strips.noScale]);
    expect([button(r, s.strips.best)!.disabled, button(r, s.strips.best)!.title]).toEqual([true, s.strips.bestNoScale]);
    expect(map(r, 'band-1').disabled).toBe(false);
  });

  it('the ticks say which strips Map to Best Strips may use', async () => {
    const r = await editing();
    const piece = { id: 'box-4', name: 'Piece 1', kind: 'piece' } as const;
    const strip = { id: 'band-1', name: 'Strip 1', kind: 'strip' } as const;
    expect([tickOf(r, 'band-1').checked, tickOf(r, 'band-1').classList.contains('turned'), ticked('tex-1', piece)]).toEqual([true, false, false]);
    tickOf(r, 'band-1').checked = false;
    tickOf(r, 'band-1').fire('change');
    // It stays in sight, as it isn't as it starts, and holds when the rows are drawn anew.
    expect(tickOf(r, 'band-1').classList.contains('turned')).toBe(true);
    r.ed.refresh();
    expect([tickOf(r, 'band-1').checked, ticked('tex-1', strip)]).toEqual([false, false]);
  });

  it('Choose opens the pieces as pictures; a click maps, a tick counts for best, and Esc goes back to the rows', async () => {
    const r = await editing({ notes: true });
    r.area.fire('pointerenter');
    map(r, 'pieces').click();
    expect([r.rows(), r.el.querySelectorAll('.strip-piece').map((x) => x.dataset.strip)]).toEqual([[], ['box-4']]);
    expect(r.ed['shapes'].shapes).toEqual([]);
    const piece = r.el.querySelector('.strip-piece')!;
    piece.fire('pointerenter');
    expect(r.open.hot).toEqual({ place: 'box-4' });
    piece.querySelector('button')!.click();
    await tick();
    expect(r.sent).toEqual([{ label: s.steps.map(pieceNo(1)), edits: [api.mapToStrip([{ part: r.a, faces: [0] }], 'tex-1', 'box-4', layNow())] }]);
    tickOf(r, 'box-4').checked = true;
    tickOf(r, 'box-4').fire('change');
    expect(ticked('tex-1', { id: 'box-4', name: 'Piece 1', kind: 'piece' })).toBe(true);
    expect(r.ed.key(key('Escape'))).toBe(true);
    expect(r.rows()).toEqual(['band-1', 'band-2', 'band-3', 'pieces']);
    // With nothing picked the rows are for looking again.
    map(r, 'pieces').click();
    await r.pickFaces([]);
    expect(r.rows()).toHaveLength(4);
  });
});

describe('all of them at once', () => {
  const got = (r: Rig, strip: string, others: boolean) => ({ faces: 214, strips: [{ strip, faces: 200 }, { strip: 'band-2', faces: 14 }], none: [{ part: r.b, faces: [1, 2] }], textured: 30, pinned: 0, others });

  it('Map to Best Strips, Try Another, Leave textured faces and Pick Run stand under the rows', async () => {
    const r = await editing({ notes: true });
    core.best = [got(r, 'band-1', true), got(r, 'band-3', false)];
    const amended: { version: number; edits: readonly api.Edit[] }[] = [];
    Object.assign(r.host, { lastVersion: 1, lastStepVersion: 1, amend: async (version: number, _label: string, edits: readonly api.Edit[]) => (amended.push({ version, edits }), null) });
    expect(r.el.querySelector('.strip-acts')!.children.map((b) => [b.textContent, b.disabled])).toEqual([[s.strips.best, false], [s.strips.another, true], [s.strips.run, false]]);
    const leave = r.el.querySelector('.strip-leave')!;
    expect(leave.text()).toBe(t.leave);
    const box = leave.querySelector('input')!;
    expect(box.checked).toBe(true);
    box.checked = false;
    box.fire('change');
    button(r, s.strips.best)!.click();
    await tick();
    expect(r.sent[0]).toMatchObject({ label: s.strips.bestStep, edits: [{ op: 'mapToBest' }] });
    expect(r.sent[0]!.edits[0]!.args[2]).toEqual({ strips: ['band-1', 'band-2', 'band-3'], leaveTextured: false, flip: false, lay: 'proportions' });
    // What it did stands over the buttons, with the faces it left.
    const foot = () => r.el.querySelector('.strip-foot')!;
    for (const line of bestLines(bestNow(r.host as never)!)) expect(foot().text()).toContain(line);
    expect(foot().text()).toContain(s.strips.fitNone('2', 2));
    expect(button(r, s.strips.another)!.disabled).toBe(false);
    button(r, s.strips.another)!.click();
    await tick();
    expect(amended).toHaveLength(1);
    expect((amended[0]!.edits[0]!.args[2] as api.BestOptions).attempt).toBe(1);
    expect(foot().text()).toContain(`${strip(3)} 200`);
    expect([button(r, s.strips.another)!.disabled, button(r, s.strips.another)!.title]).toEqual([true, s.strips.noOther]);
    button(r, s.strips.pickThem)!.click();
    await tick();
    expect(r.pick.faces()).toEqual([{ part: r.b, faces: [1, 2] }]);
  });

  it('on a found sheet the best strips keep them in the same step, and so does another try', async () => {
    const r = await editing();
    core.best = [got(r, 'band-1', true)];
    const amended: (readonly api.Edit[])[] = [];
    Object.assign(r.host, { lastVersion: 1, lastStepVersion: 1, amend: async (_v: number, _label: string, edits: readonly api.Edit[]) => (amended.push(edits), null) });
    button(r, s.strips.best)!.click();
    await tick();
    expect(r.sent[0]!.edits.map((e) => e.op)).toEqual(['setTrimBands', 'mapToBest']);
    button(r, s.strips.another)!.click();
    await tick();
    expect(amended[0]!.map((e) => e.op)).toEqual(['setTrimBands', 'mapToBest']);
  });

  it('the sheet actions work from the pane', async () => {
    const r = await editing({ notes: true });
    core.best = [got(r, 'band-1', true), got(r, 'band-3', false)];
    Object.assign(r.host, { lastVersion: 1, lastStepVersion: 1, amend: async () => null });
    const said: string[] = [];
    const actions = new ActionRegistry({ status: (x) => void said.push(x), busy: () => false });
    let opened = 0;
    const off = registerSheetActions(actions, { deps: r.sheets, forms: () => { throw new Error('no form is asked for'); }, pane: () => (opened++, r.ed), use: () => r.open.sheet });
    // None was mapped yet.
    expect(actions.available('sheet.mapStrip', 'edit')).toBe(s.noLastStrip);
    map(r, 'band-2').click();
    await tick();
    actions.run('sheet.mapStrip', 'edit');
    await tick();
    expect(r.sent.map((x) => x.label)).toEqual([s.steps.map(strip(2)), s.steps.map(strip(2))]);
    expect(opened).toBe(0);
    actions.run('sheet.mapBest', 'edit');
    await tick();
    expect([r.sent.at(-1)!.label, opened]).toEqual([s.strips.bestStep, 1]);
    actions.run('sheet.tryAnother', 'edit');
    await tick();
    expect([bestNow(r.host as never)!.attempt, opened]).toEqual([1, 2]);
    expect(actions.available('sheet.pickRun', 'edit')).toBe(true);
    off();
  });
});

describe('the two rows over the picture', () => {
  it('Options holds the five settings with their ticks', async () => {
    const r = await editing();
    const menu = () => {
      r.el.querySelector('[data-action="options"]')!.click();
      return r.el.querySelector('.floating-menu')!.querySelectorAll('button');
    };
    const on = () => Object.fromEntries(menu().map((b) => [b.dataset.id, b.classList.contains('current')]));
    expect(menu().map((b) => [b.dataset.id, b.textContent])).toEqual((['sync', 'lines', 'repeat', 'states', 'effect'] as const).map((id) => [id, t.option[id]]));
    expect(on()).toEqual({ sync: false, lines: true, repeat: true, states: false, effect: false });
    const before = { sync: r.ed.sync, lines: r.ed.lines, repeat: r.ed.repeat, states: r.ed.sameInAllStates };
    for (const id of ['sync', 'lines', 'repeat', 'states'] as const) {
      menu().find((b) => b.dataset.id === id)!.click();
      expect(on()[id], id).toBe(!before[id]);
      menu().find((b) => b.dataset.id === id)!.click();
      expect(on()[id], id).toBe(before[id]);
    }
    // Repeat off: the picture alone, at its place.
    r.ed.repeat = false;
    expect(r.ed.uvCanvas.repeat).toBe(false);
    r.ed.repeat = true;
    // The effect's own menu stands in the first row while it is laid out.
    const effect = r.el.querySelector('.pane-first')!.querySelector('[data-field="effect"]')!;
    expect(effect.hidden).toBe(true);
    menu().find((b) => b.dataset.id === 'effect')!.click();
    expect([r.ed.layer, effect.hidden, r.rows()]).toEqual(['effect', false, []]);
    // Looking is at the texture.
    await r.pickFaces([]);
    expect([r.ed.layer, effect.hidden, r.rows().length]).toEqual(['base', true, 4]);
  });

  it('the commands of today stand in row 2 in their order, after the texture picker of another tab', async () => {
    const picker = new FakeEl('label');
    const r = await editing({ editor: { picker: picker as never } });
    const row = r.el.querySelector('.pane-second')!;
    const commands = row.querySelectorAll('[data-command]');
    expect(commands.map((b) => b.dataset.command)).toEqual(['unwrap', 'seams', 'pack', 'weld', 'snap', 'align', 'pin', 'unpin']);
    expect(commands.every((b) => !b.hidden)).toBe(true);
    expect(row.children[0]).toBe(picker);
    // They go while one looks, and the line says what to do next.
    await r.pickFaces([]);
    expect(commands.every((b) => b.hidden)).toBe(true);
    expect(r.el.querySelector('.pane-say')!.hidden).toBe(false);
  });

  it('Corners, Edges and Islands stand in row 1 while faces are laid', async () => {
    const r = await editing();
    const modes = r.el.querySelector('.pane-first')!.querySelectorAll('[data-mode]');
    modes[2]!.click();
    expect([r.ed.mode, modes.map((b) => b.classList.contains('on'))]).toEqual(['islands', [false, false, true]]);
    expect(modes[0]!.parentElement!.hidden).toBe(false);
    await r.pickFaces([]);
    expect(modes[0]!.parentElement!.hidden).toBe(true);
  });
});
