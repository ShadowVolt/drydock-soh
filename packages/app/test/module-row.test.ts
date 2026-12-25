// SPDX-License-Identifier: MIT
// The module row (Systems S2 Task 3): the module of the selected station, console or turret with the modules that fit
// it, over a real document worker in this thread and a stand-in for the page's DOM. Every design here is
// built by its test.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { ROW_PREVIEW_DELAY_MS, ModuleRow, rowState } from '../src/renderer/systems/module-row';
import type { DocumentHost } from '../src/renderer/worker-host';
import { partWords } from '../src/renderer/view/part-names';
import { TEXT } from '../src/shared/text';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { loopDoc, settle } from './helpers/loop-host';

/** The line on the module: the first of its kind is the help on a transporter's pads. */
const lineOf = (root: FakeEl): FakeEl => root.querySelectorAll('.part-line').at(-1)!;

const T = TEXT.systems.partModule;

/** A spacecraft with a box hull and the named parts, in order; the ids of the parts follow, in the same order. */
function built(names: readonly string[]): { bytes: Uint8Array; ids: number[] } {
  let d = api.applyEdit(api.newDesign('spacecraft', 'Row'), api.addPartOfType('Hull', { faces: api.reverseFacing(api.box([-60, -60, -20], [60, 60, 20])) })).design;
  const ids: number[] = [];
  names.forEach((name, i) => {
    const e =
      name === 'Turret'
        ? api.addPartOfType('Turret', { faces: api.box([i * 8, 0, 0], [i * 8 + 4, 6, 8]) }, {}, { group: 'Gun' })
        : api.addPartOfType(name, { at: [i * 6, 12, 2.4], facing: [0, 1, 0] }, {}, { group: 'Bridge' });
    d = api.applyEdit(d, e).design;
    ids.push(d.parts[d.parts.length - 1]!.id);
  });
  return { bytes: api.saveDesign(d), ids };
}

const hullId = (d: api.Design): number => d.parts.find((p) => p.type === api.PART_TYPES.Hull)!.id;
const bytes = (h: { design: api.Design }): Uint8Array => api.saveDesign(h.design);
const moduleOf = (h: { design: api.Design }, id: number): number => api.partModule(h.design, id)!.module;

describe('the module row', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  async function setup(names: readonly string[]) {
    const { bytes: b, ids } = built(names);
    const doc = loopDoc();
    const { host } = await doc.open(b, null);
    const said: string[] = [];
    const row = new ModuleRow({ host: () => host as DocumentHost, status: (t: string) => void said.push(t) });
    // The page's DOM is the test's stand-in (FakeEl), which has the click, fire and text a test needs.
    const root = row.element as unknown as FakeEl;
    const options = () => root.querySelectorAll('.option');
    const optionOf = (cid: number) => root.querySelector(`[data-cid="${cid}"]`)!;
    const rest = async (): Promise<void> => {
      await new Promise<void>((r) => setTimeout(r, ROW_PREVIEW_DELAY_MS + 40));
      await settle();
    };
    return { row, root, host: host as DocumentHost, ids, said, options, optionOf, rest };
  }

  it('shows for a station, a console and a turret, and not for a hull', async () => {
    const t = await setup(['StationShield', 'ConsoleSensor', 'Turret', 'StationHelm']);
    const [station, console_, turret, helm] = t.ids as [number, number, number, number];
    for (const id of [station, console_, turret]) {
      t.row.show([id]);
      expect(t.root.hidden, String(id)).toBe(false);
      expect(t.root.dataset.state).toBe('swap');
      expect(t.options().length).toBe(api.partModule(t.host.design, id)!.fits.length);
    }
    // A hull and a station that holds no module a user picks have no row.
    for (const id of [hullId(t.host.design), helm]) {
      t.row.show([id]);
      expect(t.root.hidden, String(id)).toBe(true);
    }
    t.row.show([]);
    expect(t.root.hidden).toBe(true);
    t.row.dispose();
  });

  it('a new part says it has no module yet, and the list shows no module as current', async () => {
    const t = await setup(['StationFireControl']);
    t.row.show([t.ids[0]!]);
    expect(moduleOf(t.host, t.ids[0]!)).toBe(0);
    expect(t.root.querySelector('.part-module')!.text()).toContain(T.none);
    expect(lineOf(t.root).text()).toBe(T.noneFitted);
    expect(t.root.querySelectorAll('.current').length).toBe(0);
    t.row.dispose();
  });

  it('hover changes nothing and makes no step', async () => {
    const t = await setup(['StationFireControl']);
    const id = t.ids[0]!;
    t.row.show([id]);
    const other = api.partModule(t.host.design, id)!.fits[0]!.cid;
    const before = t.host.design;
    const bytesBefore = bytes(t.host);
    const label = t.host.undoLabel;
    t.optionOf(other).fire('pointerenter');
    await t.rest();
    // The preview is on screen: its heading, and the lines or the words for none.
    expect(t.root.querySelector('.row-preview')!.hidden).toBe(false);
    expect(t.root.querySelector('.row-preview')!.text()).toContain(TEXT.systems.previewHead);
    expect(t.host.design).toBe(before);
    expect(bytes(t.host)).toEqual(bytesBefore);
    expect(t.host.undoLabel).toBe(label);
    t.optionOf(other).fire('pointerleave');
    await t.rest();
    expect(t.root.querySelector('.row-preview')!.hidden).toBe(true);
    expect(t.host.undoLabel).toBe(label);
    t.row.dispose();
  });

  it('a preview answered late is not shown for another module, nor after the pointer left', async () => {
    const t = await setup(['StationFireControl']);
    const id = t.ids[0]!;
    t.row.show([id]);
    const [a, b] = api.partModule(t.host.design, id)!.fits;
    // The worker answers the first module's preview only when the test lets it.
    const real = t.host.systems.bind(t.host);
    let release: (() => void) | null = null;
    let slow = true;
    (t.host as unknown as { systems: typeof real }).systems = async (q, edits) => {
      const answer = await real(q, edits);
      if (edits && slow) {
        slow = false;
        await new Promise<void>((r) => (release = r));
      }
      return answer;
    };
    t.optionOf(a!.cid).fire('pointerenter');
    await t.rest();
    expect(release).not.toBeNull();
    // The pointer goes to another module and off it before the first answer comes.
    t.optionOf(a!.cid).fire('pointerleave');
    t.optionOf(b!.cid).fire('pointerenter');
    t.optionOf(b!.cid).fire('pointerleave');
    await t.rest();
    release!();
    await settle();
    expect(t.root.querySelector('.row-preview')!.hidden).toBe(true);
    t.row.dispose();
  });

  it('arrowing to a module with the keys shows its preview, and leaving it takes it away', async () => {
    const t = await setup(['StationFireControl']);
    const id = t.ids[0]!;
    t.row.show([id]);
    const want = api.partModule(t.host.design, id)!.fits[0]!;
    const label = t.host.undoLabel;
    t.optionOf(want.cid).fire('focus');
    await t.rest();
    expect(t.root.querySelector('.row-preview')!.hidden).toBe(false);
    t.optionOf(want.cid).fire('blur');
    await t.rest();
    expect(t.root.querySelector('.row-preview')!.hidden).toBe(true);
    expect(t.host.undoLabel).toBe(label);
    t.row.dispose();
  });

  it('a click fits the module as one step, and undo brings back the old module and the old bytes', async () => {
    const t = await setup(['StationFireControl']);
    const id = t.ids[0]!;
    t.row.show([id]);
    const before = bytes(t.host);
    const fits = api.partModule(t.host.design, id)!.fits;
    const want = fits[1]!;
    t.optionOf(want.cid).click();
    await settle();
    expect(moduleOf(t.host, id)).toBe(want.cid);
    expect(t.host.undoLabel).toBe(T.label(want.name, 1));
    expect(t.optionOf(want.cid).classList.contains('current')).toBe(true);
    await t.host.undo();
    expect(t.host.undoLabel).toBeNull();
    expect(bytes(t.host)).toEqual(before);
    expect(moduleOf(t.host, id)).toBe(0);
    t.row.dispose();
  });

  it('a click on the module it holds makes no step', async () => {
    const t = await setup(['StationFireControl']);
    const id = t.ids[0]!;
    t.row.show([id]);
    const cid = api.partModule(t.host.design, id)!.fits[0]!.cid;
    t.optionOf(cid).click();
    await settle();
    const [label, after] = [t.host.undoLabel, bytes(t.host)];
    t.optionOf(cid).click();
    await settle();
    expect(t.host.undoLabel).toBe(label);
    expect(bytes(t.host)).toEqual(after);
    await t.host.undo();
    expect(t.host.undoLabel).toBeNull();
    t.row.dispose();
  });

  it("two bays swap together in one step, and a bay and a shield station don't offer it", async () => {
    const t = await setup(['StationFireControl', 'ConsoleFireControl', 'StationShield']);
    const [bay1, bay2, shield] = t.ids as [number, number, number];
    t.row.show([bay1, bay2]);
    expect(t.root.dataset.state).toBe('swap');
    expect(t.root.querySelector('.part-name')!.text()).toBe(T.many(2));
    const want = api.partModule(t.host.design, bay1)!.fits[2]!;
    t.optionOf(want.cid).click();
    await settle();
    expect(moduleOf(t.host, bay1)).toBe(want.cid);
    expect(moduleOf(t.host, bay2)).toBe(want.cid);
    expect(t.host.undoLabel).toBe(T.label(want.name, 2));
    await t.host.undo();
    expect(t.host.undoLabel).toBeNull();
    expect(moduleOf(t.host, bay1)).toBe(0);
    expect(moduleOf(t.host, bay2)).toBe(0);
    // A bay and a shield station: one sentence, no list.
    t.row.show([bay1, shield]);
    expect(t.root.dataset.state).toBe('say');
    expect(lineOf(t.root).text()).toBe(T.mixed);
    expect(t.options().length).toBe(0);
    t.row.dispose();
  });

  it("a bay that holds the picked module already is left out of the step, and the step's name counts one part", async () => {
    const t = await setup(['StationFireControl', 'ConsoleFireControl']);
    const [bay1, bay2] = t.ids as [number, number];
    const want = api.partModule(t.host.design, bay1)!.fits[2]!;
    await t.host.edit('fit', [api.setPartModule(bay1, want.cid)]);
    await settle();
    expect(moduleOf(t.host, bay1)).toBe(want.cid);
    t.row.show([bay1, bay2]);
    t.optionOf(want.cid).click();
    await settle();
    expect(moduleOf(t.host, bay2)).toBe(want.cid);
    expect(t.host.undoLabel).toBe(T.label(want.name, 1));
    t.row.dispose();
  });

  it('a design changed by Claude while the list is open refreshes it', async () => {
    const t = await setup(['StationFireControl']);
    const id = t.ids[0]!;
    t.row.show([id]);
    const fits = api.partModule(t.host.design, id)!.fits;
    // Claude fits another module, through the same document.
    await t.host.edit('Claude swaps', [api.setPartModule(id, fits[3]!.cid)]);
    await settle();
    expect(t.optionOf(fits[3]!.cid).classList.contains('current')).toBe(true);
    expect(t.options().filter((o) => o.classList.contains('current')).length).toBe(1);
    expect(t.root.querySelector('.part-module')!.text()).toContain(fits[3]!.name);
    // The part goes away: the row goes with it.
    await t.host.edit('Claude deletes', [api.deletePart(id)]);
    await settle();
    expect(t.root.hidden).toBe(true);
    t.row.dispose();
  });

  it('the second shield station names the first, and says a swap there changes nothing yet', async () => {
    const t = await setup(['StationShield', 'StationShield']);
    const [first, second] = t.ids as [number, number];
    t.row.show([first]);
    expect(lineOf(t.root).text()).not.toContain(T.notCountedGame);
    t.row.show([second]);
    const pm = api.partModule(t.host.design, second)!;
    expect(pm.counts).toBe(false);
    expect(pm.first).toBe(first);
    const named = partWords(t.host.design, t.host.companion, first)!;
    expect(lineOf(t.root).text()).toBe([T.notCounted(named), T.notCountedGame].join(' '));
    // The swap itself still works, as one step: the second station's module is stored, though the ship doesn't use it yet.
    const want = pm.fits[0]!;
    t.optionOf(want.cid).click();
    await settle();
    expect(moduleOf(t.host, second)).toBe(want.cid);
    expect(t.host.undoLabel).toBe(T.label(want.name, 1));
    t.row.dispose();
  });

  it('shows the checks a swap would start or clear along with the report lines', async () => {
    const t = await setup(['StationFireControl']);
    const id = t.ids[0]!;
    const fits = api.partModule(t.host.design, id)!.fits;
    // The worker's preview answer carries the problems; its titles are what the row prints.
    const a = await t.host.systems(125, [api.setPartModule(id, fits[0]!.cid)]);
    expect(a.ok).toBe(true);
    if (!a.ok) return;
    expect(a.view.problems).toBeDefined();
    const plain = await t.host.systems(125);
    if (!plain.ok) return;
    expect(plain.view.problems).toBeUndefined();
    t.row.dispose();
  });

  it('rowState reads what the selection holds', async () => {
    const t = await setup(['StationShield', 'StationFireControl', 'StationHelm']);
    const d = t.host.design;
    const [shield, bay, helm] = t.ids as [number, number, number];
    expect(rowState(d, [shield]).kind).toBe('swap');
    expect(rowState(d, [shield, bay]).kind).toBe('say');
    expect(rowState(d, [helm]).kind).toBe('none');
    expect(rowState(d, [helm, bay])).toMatchObject({ kind: 'swap', ids: [bay] });
    expect(rowState(d, [])).toEqual({ kind: 'none' });
    t.row.dispose();
  });

  it("a swap on a placed prop's console is one step, a module override of that copy, and undo brings the same bytes and volumes back", async () => {
    // A prop library holding a console, and a ship with the console placed from it, linked.
    const libDoc = new api.DesignDocument(api.newDesign('spacecraft', 'Props') as never, { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-row', next: 1, props: {} } } } as never);
    libDoc.apply(api.commandOf(api.addPartOfType('ConsoleFireControl', { at: [0, 0, 0], facing: [0, 1, 0] })) as never);
    const consolePart = (libDoc.design as unknown as api.Design).parts.at(-1)!.id;
    libDoc.apply(api.commandOfCompanionEdit(api.makeProp('Console', [consolePart])) as never);
    const libCompanion = libDoc.companion as unknown as api.Companion;
    const key = Object.keys(api.libraryOf(libCompanion)!.props)[0]!;
    const ship = api.applyEdit(api.newDesign('spacecraft', 'Ship'), api.addPartOfType('Hull', { faces: api.reverseFacing(api.box([-60, -60, -20], [60, 60, 20])) })).design;
    const doc = loopDoc();
    const { host } = (await doc.open(api.saveDesign(ship), null)) as { host: DocumentHost };
    await host.edit('Place', [api.placeProps({ design: libDoc.design as unknown as api.Design, companion: libCompanion, path: 'Props.SoH' }, [{ prop: key, matrix: api.translation([5, 5, 0]), roomGroup: null }])]);
    await settle();
    const placed = Object.values(api.placedPropsOf(host.companion).placed)[0]!;
    const id = placed.parts[0]!.id;
    const row = new ModuleRow({ host: () => host, status: () => undefined });
    const root = row.element as unknown as FakeEl;
    row.show([id]);
    expect(root.hidden).toBe(false);
    const before = api.saveDesign(host.design);
    const text = host.companionText;
    const volumes = api.allocations(host.design);
    const labelBefore = host.undoLabel;
    const want = api.partModule(host.design, id)!.fits[1]!;
    root.querySelector(`[data-cid="${want.cid}"]`)!.click();
    await settle();
    expect(api.partModule(host.design, id)!.module).toBe(want.cid);
    expect(host.undoLabel).toBe(T.label(want.name, 1));
    // The copy's module is a change from the library, as paint and shape are; the other copies' and the library's stay.
    expect(api.propOverrides(host.design, host.companion).get(id)?.module).toBe(true);
    await host.undo();
    await settle();
    expect(host.undoLabel).toBe(labelBefore);
    expect(api.saveDesign(host.design)).toEqual(before);
    expect(host.companionText).toBe(text);
    expect(api.allocations(host.design)).toEqual(volumes);
    expect(api.propOverrides(host.design, host.companion).get(id)?.module).toBeUndefined();
    row.dispose();
  });
});
