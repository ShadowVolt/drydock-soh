// SPDX-License-Identifier: MIT
// Stands On in the item panel, and forms in the parts list (renderer/view/stands-on-row.ts, view/drawn-forms.ts, model/outliner-rows.ts).
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { formWords, outlinerRows } from '../src/renderer/model/outliner-rows';
import { formsOf, shapedByHand } from '../src/renderer/view/drawn-forms';
import { rowLabel } from '../src/renderer/view/picking';
import { rowOf } from '../src/renderer/view/part-rows';
import { TEXT } from '../src/shared/text';
import { formsFor, standsOver, StandsOnRow } from '../src/renderer/view/stands-on-row';
import type { DocumentHost } from '../src/renderer/worker-host';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { loopHost, settle } from './helpers/loop-host';

const T = TEXT.model.form.standsOn;
const MIRROR = [-1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4;
/** A block 4 ft wide and high, `x` from the middle, its sections 4 ft apart along y from 0. */
const block = (sections: number, x = 0): api.FormShape => ({
  axis: 'y', frame: api.translation([x, 0, 0]), corners: ['a', 'b', 'c', 'd'], half: false, smooth: false, ends: 'both',
  sections: Array.from({ length: sections }, (_, i) => ({ id: `s${i + 1}`, at: 4 * i, places: [[-2, 4 * i, 0], [2, 4 * i, 0], [2, 4 * i, 4], [-2, 4 * i, 4]] as api.Vec3[], radii: [0, 0, 0, 0] })),
});
const box = (x: number, z: number): api.Edit => api.addPartOfType('Mesh', { faces: api.box([x - 1, 3, z], [x + 1, 6, z + 0.2]) });
const none = { ids: [], active: null };

/** Two hull boxes and a mesh one, and a companion in which the parts in `forms` were drawn. */
function ship(forms: Readonly<Record<number, number>>, more: Partial<api.Companion> = {}): { d: api.Design; c: api.Companion } {
  const hull = (x: number): api.Edit => api.addPartOfType('Hull', { faces: api.box([x - 2, 0, 0], [x + 2, 8, 4]) });
  const d = api.applyEdits(api.newDesign('spacecraft', 'Forms'), [hull(10), hull(-10), box(10, 4)]).design;
  const parts = Object.fromEntries(Object.entries(forms).map(([id, n]) => [id, { kind: 'form' as const, steps: [], ...block(n) }]));
  return { d, c: { ...api.EMPTY_COMPANION, drawings: { parts }, ...more } };
}
const linked = (matrix: api.Mat4): Partial<api.Companion> => ({ links: { 'link-1': { parts: [{ id: 1, matrix: api.identity() }, { id: 2, matrix }] } } });

describe('forms in the parts list', () => {
  it('a form has its sections beside its name', () => {
    const { d, c } = ship({ 1: 28 });
    const rows = outlinerRows(d, c, none, '');
    expect(rows.map((r) => r.form)).toEqual([{ sections: 28, bothSides: false }, undefined, undefined]);
    expect(formWords(rows[0]!.form!)).toBe(TEXT.model.form.list.sections(28));
    // A number looks for a part's own.
    expect(outlinerRows(d, c, none, '28')).toEqual([]);
    expect(formsOf(api.EMPTY_COMPANION).size).toBe(0);
  });

  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('a search for the sections finds every form', () => {
    const { d, c } = ship({ 1: 28 });
    expect(outlinerRows(d, c, none, 'sections').map((r) => r.id)).toEqual([1]);
  });

  it('a linked copy has them too, and both say so when one is the other across the middle', () => {
    const both = ship({ 1: 3 }, linked(MIRROR));
    expect(outlinerRows(both.d, both.c, none, '').map((r) => r.form)).toEqual([{ sections: 3, bothSides: true }, { sections: 3, bothSides: true }, undefined]);
    expect(formWords({ sections: 3, bothSides: true })).toBe(TEXT.model.form.list.bothSides(3));
    const moved = ship({ 1: 3 }, linked(api.translation([-20, 0, 0])));
    expect([...formsOf(moved.c).values()].map((f) => f.bothSides)).toEqual([false, false]);
  });

  it('a form shaped by hand since is known as one', () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Forms') as never);
    doc.apply(api.commandOf(api.addForm(block(2))) as never);
    const now = (): [api.Design, api.Companion] => [doc.design as unknown as api.Design, doc.companion as unknown as api.Companion];
    const id = now()[0].parts[0]!.id;
    expect(shapedByHand(...now(), id)).toBe(false);
    doc.apply(api.commandOf(api.moveElements(id, { points: [api.meshTopology(api.shownFaces(now()[0], id)!.faces).points[0]!] }, api.translation([0, 0, 1]))) as never);
    expect(shapedByHand(...now(), id)).toBe(true);
  });
});

describe('what a part can stand on', () => {
  it('every form but itself and its own copies, for Hull and Mesh parts that are of no room', () => {
    const { d, c } = ship({ 1: 2, 2: 2 });
    expect([formsFor(d, c, 3), formsFor(d, c, 1), formsFor(d, c, 2)]).toEqual([[1, 2], [2], [1]]);
    expect(formsFor(d, api.EMPTY_COMPANION, 3)).toEqual([]);
    const pair = ship({ 1: 2 }, linked(MIRROR));
    expect([formsFor(pair.d, pair.c, 3), formsFor(pair.d, pair.c, 1)]).toEqual([[1, 2], []]);
    const rooms = { rooms: { 'room-1': { parts: [{ part: 3 }] } }, links: {} } as unknown as api.RoomsEntry;
    expect(formsFor(d, { ...c, rooms }, 3)).toEqual([]);
    const seat = api.applyEdit(d, api.addPartOfType('StationEngineer', { at: [0, 0, 0], facing: [0, 1, 0] })).design;
    expect(formsFor(seat, c, seat.parts.at(-1)!.id)).toEqual([]);
  });

  it('a circle is found over the forms between', () => {
    const c = { ...api.EMPTY_COMPANION, drawings: { parts: {}, standsOn: { '1': 2, '2': 3, '4': 'none' as const } } };
    expect([standsOver(c, 1, 3), standsOver(c, 2, 3), standsOver(c, 3, 1), standsOver(c, 4, 1)]).toEqual([true, true, false, false]);
    // One that is in the file already doesn't hang the page.
    expect(standsOver({ ...c, drawings: { parts: {}, standsOn: { '1': 2, '2': 1 } } }, 1, 5)).toBe(false);
  });
});

describe('the row Stands On', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => void (dom = installFakeDom()));
  afterEach(() => dom.restore());

  /** Two forms, a plate on the first, and one on nothing; the row, and what it said in the status bar. */
  async function open() {
    const host: DocumentHost = await loopHost(api.saveDesign(api.newDesign('spacecraft', 'Stands')));
    await host.edit('Build', [api.addForm(block(3, 10)), api.addForm(block(3, -10)), box(10, 4), box(10, 20)]);
    await settle();
    const [a, b, plate, loose] = host.design.parts.map((p) => p.id) as [number, number, number, number];
    const said: string[] = [];
    const row = new StandsOnRow({ session: { host }, status: (s: string) => void said.push(s) } as never);
    const root = row.element as unknown as FakeEl;
    const select = root.querySelector('.stands-on')!;
    const pick = async (part: number, value: string): Promise<void> => {
      row.show([part]);
      select.value = value;
      select.fire('change', {});
      await settle();
      row.show([part]);
    };
    const name = (id: number): string => rowLabel(rowOf(host.design, id)!, host.companion);
    const words = (): string[] => select.children.map((o) => o.textContent);
    return { host, row, root, select, said, pick, name, words, a, b, plate, loose };
  }

  it('says what a plate touches, and shows for one Hull or Mesh part alone', async () => {
    const x = await open();
    x.row.show([x.plate]);
    expect(x.root.hidden).toBe(false);
    expect(x.words()).toEqual([T.touches(x.name(x.a)), T.none, x.name(x.a), x.name(x.b)]);
    expect(x.select.value).toBe('touches');
    x.row.show([x.loose]);
    expect(x.words()[0]).toBe(T.nothingNear);
    x.row.show([x.plate, x.loose]);
    expect(x.root.hidden).toBe(true);
    x.row.show([]);
    expect(x.root.hidden).toBe(true);
  });

  it('sets another form, nothing, or what it touches again, each as one step', async () => {
    const x = await open();
    const set = (): unknown => x.host.companion.drawings?.standsOn?.[x.plate];
    await x.pick(x.plate, String(x.b));
    expect(set()).toBe(x.b);
    expect(x.host.undoLabel).toBe(T.label);
    expect([x.select.value, x.words()[0]]).toEqual([String(x.b), T.nothingNear]);
    await x.pick(x.plate, 'none');
    expect(set()).toBe('none');
    await x.pick(x.plate, 'touches');
    expect(set()).toBeUndefined();
    expect(x.words()[0]).toBe(T.touches(x.name(x.a)));
    // The choice there is already is no step.
    const { mark } = x.host;
    await x.pick(x.plate, 'touches');
    expect(x.host.mark).toBe(mark);
  });

  it('a form stands on nothing until it is set, and never in a circle', async () => {
    const x = await open();
    x.row.show([x.a]);
    expect(x.words()).toEqual([T.none, x.name(x.b)]);
    expect(x.select.value).toBe('none');
    await x.pick(x.a, String(x.b));
    expect(x.host.companion.drawings?.standsOn?.[x.a]).toBe(x.b);
    const { mark } = x.host;
    await x.pick(x.b, String(x.a));
    expect(x.said).toEqual([T.circle]);
    expect([x.host.mark, x.select.value]).toEqual([mark, 'none']);
    await x.pick(x.a, 'none');
    expect(x.host.companion.drawings?.standsOn?.[x.a]).toBeUndefined();
  });
});
