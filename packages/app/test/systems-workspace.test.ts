// SPDX-License-Identifier: MIT
// The Systems workspace (Systems S1 Task 5): its sliders, typed fields, proposals, warning and preview, over a real
// document worker in this thread and a stand-in for the page's DOM.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Selection } from '../src/renderer/view/picking';
import { takeTyped, typedNow } from '../src/renderer/typed-field';
import { TEXT } from '../src/shared/text';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { loopDoc, settle } from './helpers/loop-host';
import type { LoopDoc } from './helpers/loop-host';
import type { DocumentHost } from '../src/renderer/worker-host';

vi.mock('../src/renderer/model/model-workspace', async (load) => {
  const real = await load<typeof import('../src/renderer/model/model-workspace')>();
  return { ...real, viewFrame: () => new FakeEl('div') };
});

const hullBox = (big = false): api.Edit =>
  api.addPartOfType('Hull', { faces: big ? api.box([-400, -400, -200], [400, 400, 200]) : api.box([-10, -20, -5], [10, 20, 5]) });

/** A design whose hull holds 227 m³ (7.3 million when `big`), with the volumes `more` leaves. */
function designBytes(more: api.Edit[] = [], big = false): Uint8Array {
  const hull = api.applyEdits(api.newDesign('spacecraft', 'Numbers'), [hullBox(big)]).design;
  return api.saveDesign(api.applyEdits(hull, more).design);
}
/** A figure that says from what to what, at the start of a line: two numbers as TEXT.systems.fromTo puts them, then "%". */
const fromToFigures = new RegExp(`^${TEXT.systems.fromTo('\u0001', '\u0001').replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replaceAll('\u0001', '\\d+')}%`);
const given = [api.setVolumes([{ key: 'armor', m3: 50 }, { key: 'fuel', m3: 20 }])];

const amounts = (d: api.Design): Record<string, number> => Object.fromEntries(api.allocations(d).map((a) => [a.key, a.m3]));
const bytes = (h: { design: api.Design }): Uint8Array => api.saveDesign(h.design);

/** The pointer rests: the preview's delay passes. */
const rest = async (): Promise<void> => {
  const { PREVIEW_DELAY_MS } = await import('../src/renderer/systems/systems-workspace');
  await new Promise<void>((r) => setTimeout(r, PREVIEW_DELAY_MS + 30));
  await settle();
};

/** Crew has taken longer than the working mark's delay. */
const pastMark = async (): Promise<void> => {
  const { CREW_WORKING_MS } = await import('../src/renderer/systems/systems-workspace');
  await new Promise<void>((r) => setTimeout(r, CREW_WORKING_MS + 40));
  await settle();
};

/** The frame's switch, as much of it as the tab uses. */
function fakeJobs() {
  const told = new Set<() => void>();
  return {
    element: new FakeEl('div'),
    now: 'volumes',
    set(job: string): void {
      this.now = job;
      for (const fn of [...told]) fn();
    },
    onChange: (fn: () => void) => (told.add(fn), () => void told.delete(fn)),
  };
}

describe('the Systems workspace', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  async function setup(b: Uint8Array = designBytes(given)) {
    const { systemsWorkspace } = await import('../src/renderer/systems/systems-workspace');
    const doc: LoopDoc = loopDoc();
    const { host } = await doc.open(b, null);
    const said: string[] = [];
    const listeners = new Set<() => void>();
    const session = { host: host as DocumentHost, onState: (fn: () => void) => (listeners.add(fn), () => void listeners.delete(fn)) };
    const ran: string[] = [];
    const selection = new Selection();
    const jobs = fakeJobs();
    const layout = { now: { reportWidth: 700 }, change(part: { reportWidth: number }): void { this.now = { ...this.now, ...part }; } };
    const ctx = { session, selection, status: (t: string) => void said.push(t), units: () => 'ft' as const, keymap: () => [], view: { element: new FakeEl('div'), mode: 'object' }, actions: { run: (id: string) => void ran.push(id) }, row: { put: () => () => undefined }, jobs: { systems: jobs }, layout };
    const el = new FakeEl('main');
    systemsWorkspace.mount(el as never, ctx as never);
    await settle();
    const key = (code: string): boolean => systemsWorkspace.key!({ code } as KeyboardEvent);
    const row = (k: string): FakeEl => el.querySelector(`[data-key="${k}"]`)!;
    const slider = (k: string): FakeEl => row(k).querySelector('.slider')!;
    const field = (k: string): FakeEl => row(k).querySelector('.field')!;
    const sw = async (to: DocumentHost): Promise<void> => {
      session.host = to;
      for (const fn of [...listeners]) fn();
      await settle();
    };
    /** Starts a drag on `k` and moves it through `values`, one request at a time; does not let go. */
    const dragTo = async (k: string, ...values: number[]): Promise<void> => {
      slider(k).fire('pointerdown');
      for (const v of values) {
        slider(k).value = String(v);
        slider(k).fire('input');
        await settle();
      }
    };
    const letGo = async (k: string): Promise<void> => {
      slider(k).fire('change');
      await settle();
    };
    const active = (): unknown => (globalThis as unknown as { document: { activeElement: unknown } }).document.activeElement;
    /** An update from outside the panel: another step that moves figures in the rows, as Claude's or the user's edit does. */
    const update = async (fuel = 15, edit?: api.Edit): Promise<void> => {
      await host.edit('Set Fuel volume', api.handEdits([edit ?? api.setVolumes([{ key: 'fuel', m3: fuel }], { rebalance: false })], host.companion));
      await settle();
    };
    return { layout, jobs, ran, selection, ws: systemsWorkspace, active, update, doc, host, el, said, key, row, slider, field, dragTo, letGo, sw };
  }

  it("the Ship section shows the design's fields; a kind that doesn't suit the ship says why, and a click is one step", async () => {
    const t = await setup();
    const name = t.el.querySelector('.ship-name')!;
    expect(name.value).toBe('Numbers');
    // A new ship is a Starship, and this one has no FTL drive.
    const ship = t.el.querySelector('.ship')!;
    expect(ship.text()).toContain(TEXT.shipPage.unfit.noFtlDrive);
    t.el.querySelector('.ship-instead')!.click();
    await settle();
    expect(api.designProperties(t.host.design).structure).toBe('Spaceship');
    expect(t.host.undoLabel).toBe(TEXT.shipPage.label.structure('Spaceship'));
    // The Starship's own line still says what it lacks; what goes is the offer to change.
    expect(t.el.querySelector('.ship-instead')!.hidden).toBe(true);
    t.ws.unmount();
  });

  it('a description typed and not left counts as unsaved, and a save takes it in', async () => {
    const t = await setup();
    const field = t.el.querySelector('.ship-description')!;
    // As a page does it: a field left with another text says so first.
    const blur = field.blur.bind(field);
    field.blur = () => (field.fire('change'), blur());
    field.focus();
    expect(typedNow()).toBe(false);
    field.value = 'A courier.';
    field.fire('input');
    expect(typedNow()).toBe(true);
    takeTyped();
    expect(typedNow()).toBe(false);
    await settle();
    expect(api.designProperties(t.host.design).description).toBe('A courier.');
    t.ws.unmount();
  });

  it('a name the game would refuse is told while it is typed and never stored', async () => {
    const t = await setup();
    const name = t.el.querySelector('.ship-name')!;
    name.value = 'Kes/trel';
    name.fire('input');
    expect(t.el.querySelector('.ship-name-trouble')!.hidden).toBe(false);
    name.fire('change');
    await settle();
    expect(t.host.design.name).toBe('Numbers');
    name.value = 'Kestrel';
    name.fire('input');
    name.fire('change');
    await settle();
    expect(t.el.querySelector('.ship-name-trouble')!.hidden).toBe(true);
    expect(t.host.design.name).toBe('Kestrel');
    t.ws.unmount();
  });

  it('is the tab after Interior and before Launch', () => {
    const app = readFileSync(fileURLToPath(new URL('../src/renderer/app.ts', import.meta.url)), 'utf8');
    const order = [...app.matchAll(/^registerWorkspace\((\w+)\);\r?$/gm)].map((m) => m[1]);
    expect(order).toEqual(['modelWorkspace', 'surfaceWorkspace', 'interiorWorkspace', 'systemsWorkspace', 'launchWorkspace']);
  });

  it('shows the hull volume, the rows in the game\'s order and the report at the chosen quality', async () => {
    const t = await setup();
    const keys = t.el.querySelectorAll('.vrow').map((r) => r.dataset.key);
    expect(keys.slice(0, 3)).toEqual(['framework', 'armor', 'capacitor']);
    expect(t.el.querySelector('.hull-volume')!.text()).toContain('227');
    expect(t.field('armor').value).toBe('50');
    expect(t.el.querySelector('.report-title')!.text()).toBe(TEXT.systems.report(String(api.DEFAULT_QUALITY)));
    // The report is behind its button, beside the sliders.
    expect(t.el.querySelector('.report')!.hidden).toBe(true);
    t.el.querySelector('.report-open')!.click();
    expect(t.el.querySelector('.report')!.hidden).toBe(false);
    expect(t.el.querySelectorAll('.report-section').length).toBeGreaterThan(0);
    t.el.querySelector('.report-open')!.click();
    t.ws.unmount();
  });

  it('a drag out and back is one step and restores every row', async () => {
    const t = await setup();
    const before = bytes(t.host);
    await t.dragTo('armor', 150, 90, 50);
    await t.letGo('armor');
    expect(bytes(t.host)).toEqual(before);
    expect(t.host.undoLabel).toBeNull();
    expect(t.slider('armor').value).toBe('50');
    expect(t.field('framework').value).toBe(String(amounts(t.host.design).framework));
    // Out and back and out again is still one step.
    await t.dragTo('armor', 150, 50, 120);
    await t.letGo('armor');
    expect(amounts(t.host.design).armor).toBe(120);
    await t.host.undo();
    expect(t.host.undoLabel).toBeNull();
    expect(bytes(t.host)).toEqual(before);
    t.ws.unmount();
  });

  it('undo during a drag ends it, and the next drag starts from what is shown', async () => {
    const t = await setup();
    const before = bytes(t.host);
    await t.dragTo('armor', 150);
    expect(t.ws.busy!()).toBe(true);
    await t.ws.beforeUndo!();
    await t.host.undo();
    await t.dragTo('armor', 200);
    expect(t.ws.busy!()).toBe(false);
    expect(bytes(t.host)).toEqual(before);
    await settle();
    expect(t.slider('armor').value).toBe('50');
    await t.dragTo('armor', 100);
    await t.letGo('armor');
    expect(amounts(t.host.design).armor).toBe(100);
    await t.host.undo();
    expect(bytes(t.host)).toEqual(before);
    t.ws.unmount();
  });

  it('two drags in a row are two steps', async () => {
    const t = await setup();
    const before = bytes(t.host);
    await t.dragTo('armor', 100);
    await t.letGo('armor');
    await t.dragTo('armor', 140);
    await t.letGo('armor');
    expect(amounts(t.host.design).armor).toBe(140);
    await t.host.undo();
    expect(amounts(t.host.design).armor).toBe(100);
    await t.host.undo();
    expect(bytes(t.host)).toEqual(before);
    t.ws.unmount();
  });

  it("Claude's edit during a drag isn't overwritten", async () => {
    const t = await setup();
    await t.dragTo('armor', 150);
    // The first call is told what the user did by hand; the second is Claude's edit.
    await t.doc.server.tool('set_volumes', { volumes: { fuel: 30 } }).catch(() => undefined);
    await t.doc.server.tool('set_volumes', { volumes: { fuel: 30 } });
    await settle();
    await t.dragTo('armor', 160);
    expect(t.ws.busy!()).toBe(false);
    const now = amounts(t.host.design);
    expect(now.fuel).toBe(30);
    expect(now.armor).toBe(150);
    t.ws.unmount();
  });

  it('Esc during a drag puts the start value back and leaves no step', async () => {
    const t = await setup();
    const before = bytes(t.host);
    expect(t.key('Escape')).toBe(false);
    await t.dragTo('armor', 150, 190);
    expect(t.key('Escape')).toBe(true);
    await settle();
    expect(bytes(t.host)).toEqual(before);
    expect(t.host.undoLabel).toBeNull();
    expect(t.ws.busy!()).toBe(false);
    expect(t.slider('armor').value).toBe('50');
    t.ws.unmount();
  });

  it('typing 1,250,000 sets it, "abc" restores it, and a value past the hull is held to it', async () => {
    const t = await setup(designBytes([], true));
    const hull = api.hullVolume(t.host.design)!;
    expect(hull).toBeGreaterThan(1_250_000);
    t.field('armor').value = '1,250,000';
    t.field('armor').fire('change');
    await settle();
    expect(amounts(t.host.design).armor).toBe(1_250_000);
    expect(t.field('armor').value).toBe('1,250,000');
    t.field('armor').value = 'abc';
    t.field('armor').fire('change');
    await settle();
    expect(t.field('armor').value).toBe('1,250,000');
    expect(amounts(t.host.design).armor).toBe(1_250_000);
    t.field('fuel').value = '999,999,999,999';
    t.field('fuel').fire('change');
    await settle();
    expect(amounts(t.host.design).fuel).toBe(hull);
    expect(t.host.undoLabel).toBe(TEXT.systems.label.volume('Fuel'));
    t.ws.unmount();
  });

  it('opening a design with spare volume shows the proposal and changes nothing; Apply is one step', async () => {
    const t = await setup(designBytes([api.setVolumes([{ key: 'armor', m3: 50 }], { rebalance: false })]));
    const before = bytes(t.host);
    expect(amounts(t.host.design).framework).toBe(0);
    expect(t.el.querySelectorAll('.proposal')[1]!.hidden).toBe(false);
    expect(t.el.querySelector('.spare')!.text()).toContain('177');
    expect(t.host.undoLabel).toBeNull();
    expect(bytes(t.host)).toEqual(before);
    t.el.querySelector('.apply')!.click();
    await settle();
    expect(amounts(t.host.design).framework).toBe(177);
    expect(t.el.querySelectorAll('.proposal')[1]!.hidden).toBe(true);
    expect(t.host.undoLabel).toBe(TEXT.systems.label.apply);
    await t.host.undo();
    expect(t.host.undoLabel).toBeNull();
    expect(bytes(t.host)).toEqual(before);
    t.ws.unmount();
  });

  it('a design over its hull shows both figures, and Fit clears it', async () => {
    const t = await setup(designBytes([api.setDesignProperties({ props: { armor: 400 } })]));
    const over = t.el.querySelectorAll('.proposal')[1]!;
    expect(over.hidden).toBe(false);
    expect(over.classList.contains('over')).toBe(true);
    expect(over.querySelector('.over-figures')!.text()).toBe(TEXT.systems.over('400', '227'));
    expect(over.querySelector('.over-why')!.text()).toBe(TEXT.systems.overWhy);
    over.querySelector('.fit')!.click();
    await settle();
    const now = amounts(t.host.design);
    expect(Object.values(now).reduce((a, b) => a + b, 0)).toBe(227);
    expect(t.el.querySelectorAll('.proposal')[1]!.hidden).toBe(true);
    t.ws.unmount();
  });

  it('shows sensors only with a station or a volume in them', async () => {
    const without = await setup();
    expect(without.el.querySelector('[data-key="sensors"]')).toBeNull();
    without.ws.unmount();
    const withVolume = await setup(designBytes([api.setVolumes([{ key: 'sensors', m3: 10 }])]));
    expect(withVolume.field('sensors').value).toBe('10');
    withVolume.ws.unmount();
  });

  it('the warning lists what minimum quality refuses, and Show at minimum quality changes no setting', async () => {
    const t = await setup();
    const real = t.host.systems.bind(t.host);
    const asked: number[] = [];
    const refuse = { id: 'ftl-capacitor-inadequate', title: 'FTL capacitor inadequate', detail: 'The capacitor is too small to engage.' } as unknown as api.Problem;
    t.host.systems = async (q, p) => {
      asked.push(q);
      const a = await real(q, p);
      return a.ok && q !== a.view.minQuality ? { ok: true, view: { ...a.view, gap: [refuse] } } : a;
    };
    await t.host.companionEdit(api.setQuality(252));
    await settle();
    const w = t.el.querySelector('.warning')!;
    expect(w.hidden).toBe(false);
    expect(w.text()).toContain('FTL capacitor inadequate');
    expect(w.text()).toContain(TEXT.systems.gapHead('252', '1'));
    const label = t.host.undoLabel;
    const quality = api.qualityOf(t.host.companion);
    w.querySelector('.show-min')!.click();
    await settle();
    expect(asked.at(-1)).toBe(1);
    expect(api.qualityOf(t.host.companion)).toBe(quality);
    expect(t.host.undoLabel).toBe(label);
    expect(t.el.querySelector('.warning')!.hidden).toBe(true);
    expect(t.el.querySelector('.show-chosen')).not.toBeNull();
    t.el.querySelector('.show-chosen')!.click();
    await settle();
    expect(asked.at(-1)).toBe(252);
    t.ws.unmount();
  });

  it('a preview answered late is dropped', async () => {
    const t = await setup();
    const real = t.host.systems.bind(t.host);
    const held: { q: number; p: readonly api.Edit[]; go: () => void }[] = [];
    t.host.systems = (q, p) => (p ? new Promise((done) => held.push({ q, p, go: () => void real(q, p).then(done) })) : real(q, p));
    const move = (x: number): void => t.slider('armor').fire('pointermove', { clientX: x });
    move(20);
    await rest();
    expect(held).toHaveLength(1);
    move(80);
    held[0]!.go();
    await settle();
    // The first answer belongs to a pointer that has moved on: it isn't shown.
    expect(t.el.querySelector('.preview')!.hidden).toBe(true);
    await rest();
    expect(held).toHaveLength(2);
    held[1]!.go();
    await settle();
    expect(t.el.querySelector('.preview')!.hidden).toBe(false);
    expect(t.el.querySelector('.preview')!.text()).toContain(TEXT.systems.previewHead);
    // Leaving the slider drops what shows, and an answer that comes after it.
    move(60);
    await rest();
    t.slider('armor').fire('pointerleave');
    await settle();
    held.at(-1)!.go();
    await settle();
    expect(t.el.querySelector('.preview')!.hidden).toBe(true);
    // A preview makes no step.
    expect(t.host.undoLabel).toBeNull();
    t.ws.unmount();
  });

  it('a press on the slider before the pointer rests asks the worker for no preview, so the first drag edit waits for nothing', async () => {
    const t = await setup();
    const real = t.host.systems.bind(t.host);
    let asked = 0;
    t.host.systems = (q, p) => (p ? (asked++, real(q, p)) : real(q, p));
    t.slider('armor').fire('pointermove', { clientX: 20 });
    t.slider('armor').fire('pointermove', { clientX: 40 });
    await t.dragTo('armor', 150); // the press
    await rest();
    expect(asked).toBe(0);
    // The box shows what the drag itself changes, not a preview of what the pointer is on.
    expect(t.el.querySelector('.preview')!.text()).not.toContain(TEXT.systems.previewHead);
    expect(t.el.querySelector('.preview')!.text()).toContain(TEXT.systems.changesHead);
    // Once the drag is let go, resting on the slider does ask, once.
    await t.letGo('armor');
    t.slider('armor').fire('pointermove', { clientX: 60 });
    await rest();
    expect(asked).toBe(1);
    t.ws.unmount();
  });

  describe('the preview waits for the pointer to rest', () => {
    // Only the timers are faked: the worker's own messages run on real ones.
    beforeEach(() => void vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] }));
    afterEach(() => void vi.useRealTimers());
    const wait = async (ms: number): Promise<void> => {
      vi.advanceTimersByTime(ms);
      await settle();
    };

    async function watched() {
      const { PREVIEW_DELAY_MS } = await import('../src/renderer/systems/systems-workspace');
      const t = await setup();
      const real = t.host.systems.bind(t.host);
      const held: { go: () => void }[] = [];
      let asked = 0;
      t.host.systems = (q, p) => (p ? (asked++, new Promise((done) => held.push({ go: () => void real(q, p).then(done) }))) : real(q, p));
      const move = (x: number): void => t.slider('armor').fire('pointermove', { clientX: x });
      return { t, move, held, asked: () => asked, D: PREVIEW_DELAY_MS };
    }

    it('asks nothing before the delay of rest and one thing after it', async () => {
      const { t, move, asked, D } = await watched();
      move(20);
      // A rest worth the name: a delay of a few milliseconds would pass the pointer-has-stopped check by accident.
      expect(D).toBeGreaterThanOrEqual(50);
      await wait(D - 1);
      expect(asked()).toBe(0);
      await wait(1);
      expect(asked()).toBe(1);
      t.ws.unmount();
    });

    it('a move during the wait starts the rest again', async () => {
      const { t, move, asked, D } = await watched();
      move(20);
      await wait(D - 1);
      move(40);
      await wait(D - 1);
      expect(asked()).toBe(0);
      await wait(1);
      expect(asked()).toBe(1);
      t.ws.unmount();
    });

    it('moves while an ask is out send nothing until a new full rest, then one', async () => {
      const { t, move, held, asked, D } = await watched();
      move(20);
      await wait(D);
      expect(asked()).toBe(1);
      move(40);
      await wait(D - 1);
      move(60);
      held[0]!.go(); // the first answer arrives in the middle of the second rest
      await settle();
      expect(asked()).toBe(1);
      await wait(D - 1);
      expect(asked()).toBe(1);
      await wait(1);
      expect(asked()).toBe(2);
      t.ws.unmount();
    });

    it('a rest that ends while an ask is out asks again when it answers', async () => {
      const { t, move, held, asked, D } = await watched();
      move(20);
      await wait(D);
      move(40);
      await wait(D);
      expect(asked()).toBe(1);
      held[0]!.go();
      await settle();
      expect(asked()).toBe(2);
      t.ws.unmount();
    });

    it('a press during the wait asks nothing', async () => {
      const { t, move, asked, D } = await watched();
      move(20);
      await wait(D - 1);
      await t.dragTo('armor', 150);
      await wait(D * 3);
      expect(asked()).toBe(0);
      await t.letGo('armor');
      t.ws.unmount();
    });

    it('a press while an ask is out sends no further one', async () => {
      const { t, move, held, asked, D } = await watched();
      move(20);
      await wait(D);
      expect(asked()).toBe(1);
      await t.dragTo('armor', 150);
      // The ask is still the newest and the pointer has not left: only the press itself stops it showing.
      held[0]!.go();
      await settle();
      await wait(D * 3);
      expect(asked()).toBe(1);
      expect(t.el.querySelector('.preview')!.text()).not.toContain(TEXT.systems.previewHead);
      await t.letGo('armor');
      t.ws.unmount();
    });
  });

  it('switching designs mid-drag leaves both designs right', async () => {
    const t = await setup();
    const other = await loopDoc().open(designBytes(given), null);
    const otherBefore = bytes(other.host);
    const before = bytes(t.host);
    await t.dragTo('armor', 150);
    await t.sw(other.host);
    expect(t.ws.busy!()).toBe(false);
    expect(amounts(t.host.design).armor).toBe(150);
    expect(bytes(other.host)).toEqual(otherBefore);
    await t.host.undo();
    expect(bytes(t.host)).toEqual(before);
    // The panel now shows the other design.
    expect(t.field('armor').value).toBe('50');
    t.ws.unmount();
  });

  it('leaving the tab mid-drag finishes the drag where it is', async () => {
    const t = await setup();
    await t.dragTo('armor', 150);
    t.ws.unmount();
    await settle();
    expect(amounts(t.host.design).armor).toBe(150);
    await t.host.undo();
    expect(t.host.undoLabel).toBeNull();
  });

  describe('an update keeps what the user is in', () => {
    it('a half-typed field keeps its focus, text and caret', async () => {
      const t = await setup();
      const f = t.field('armor');
      f.focus();
      f.value = '1,2';
      f.setSelectionRange(1, 1);
      await t.update();
      expect(t.field('fuel').value).toBe('15');
      expect(t.active()).toBe(f);
      expect(f.value).toBe('1,2');
      expect([f.selectionStart, f.selectionEnd]).toEqual([1, 1]);
      // The same for the rows that are not the one typed in, and for the framework that moved.
      await t.update(10);
      expect(t.active()).toBe(f);
      expect(f.value).toBe('1,2');
      t.ws.unmount();
    });

    it('a held slider drag goes on across the updates its own steps bring', async () => {
      const t = await setup();
      const s = t.slider('armor');
      await t.dragTo('armor', 120);
      s.setPointerCapture(1);
      await t.dragTo('armor', 130, 140);
      expect(s.hasPointerCapture(1)).toBe(true);
      expect(t.ws.busy!()).toBe(true);
      // It is still the same slider in the same place, and the drag still works.
      expect(t.row('armor').parent).not.toBeNull();
      await t.dragTo('armor', 150);
      await t.letGo('armor');
      expect(amounts(t.host.design).armor).toBe(150);
      t.ws.unmount();
    });

    it('keyboard focus stays on a module option, Apply and Fit', async () => {
      const t = await setup();
      const slot = (): FakeEl => t.el.querySelector('[data-slot="cnc"]')!;
      slot().querySelector('.module-open')!.click();
      const option = slot().querySelector('.option')!;
      option.focus();
      await t.update();
      expect(t.active()).toBe(option);
      expect(slot().querySelector('.option')).toBe(option);
      t.ws.unmount();

      const spare = await setup(designBytes([api.setVolumes([{ key: 'armor', m3: 50 }], { rebalance: false })]));
      const apply = spare.el.querySelector('.apply')!;
      apply.focus();
      await spare.update();
      expect(spare.el.querySelectorAll('.proposal')[1]!.hidden).toBe(false);
      expect(spare.active()).toBe(apply);
      expect(spare.el.querySelector('.apply')).toBe(apply);
      spare.ws.unmount();

      const over = await setup(designBytes([api.setDesignProperties({ props: { armor: 400 } })]));
      const fit = over.el.querySelector('.fit')!;
      fit.focus();
      await over.update(0, api.setDesignProperties({ props: { armor: 390 } }));
      expect(over.el.querySelectorAll('.proposal')[1]!.hidden).toBe(false);
      expect(over.active()).toBe(fit);
      over.ws.unmount();
    });

    it('keyboard focus stays on Show at minimum quality', async () => {
      const t = await setup();
      const real = t.host.systems.bind(t.host);
      const refuse = { id: 'ftl-capacitor-inadequate', title: 'FTL capacitor inadequate', detail: 'Too small.' } as unknown as api.Problem;
      t.host.systems = async (q, p) => {
        const a = await real(q, p);
        return a.ok && q !== a.view.minQuality ? { ok: true, view: { ...a.view, gap: [refuse] } } : a;
      };
      await t.host.companionEdit(api.setQuality(252));
      await settle();
      const show = t.el.querySelector('.show-min')!;
      show.focus();
      await t.update();
      expect(t.active()).toBe(show);
      expect(t.el.querySelector('.show-min')).toBe(show);
      t.ws.unmount();
    });

    it('the scroll position and the panel stay put', async () => {
      const t = await setup();
      const aside = t.el.querySelector('#systems')!;
      const parts = [...aside.children];
      aside.scrollTop = 240;
      await t.update();
      await t.dragTo('armor', 120);
      await t.letGo('armor');
      t.field('fuel').value = '12';
      t.field('fuel').fire('change');
      await settle();
      expect(aside.scrollTop).toBe(240);
      expect(t.el.querySelector('#systems')).toBe(aside);
      expect(aside.children).toEqual(parts);
      t.ws.unmount();
    });
  });

  it('after Esc with the pointer still down, the next move does not start a new drag until it is pressed again', async () => {
    const t = await setup();
    const before = bytes(t.host);
    await t.dragTo('armor', 150);
    expect(t.key('Escape')).toBe(true);
    await settle();
    expect(bytes(t.host)).toEqual(before);
    t.slider('armor').value = '170';
    t.slider('armor').fire('input');
    await settle();
    expect(t.ws.busy!()).toBe(false);
    expect(bytes(t.host)).toEqual(before);
    expect(t.host.undoLabel).toBeNull();
    // Pressed again, it drags as before.
    await t.dragTo('armor', 90);
    await t.letGo('armor');
    expect(amounts(t.host.design).armor).toBe(90);
    t.ws.unmount();
  });

  it('after a stale end with the pointer still down, the next move starts nothing', async () => {
    const t = await setup();
    await t.dragTo('armor', 150);
    await t.ws.beforeUndo!();
    await t.host.undo();
    await t.dragTo('armor', 160);
    expect(t.ws.busy!()).toBe(false);
    const label = t.host.undoLabel;
    t.slider('armor').value = '170';
    t.slider('armor').fire('input');
    await settle();
    expect(t.ws.busy!()).toBe(false);
    expect(t.host.undoLabel).toBe(label);
    expect(amounts(t.host.design).armor).toBe(50);
    t.ws.unmount();
  });

  it('Esc and a drag let go at its start leave Redo as it was before the drag', async () => {
    const t = await setup();
    await t.host.edit('Set Fuel volume', api.handEdits([api.setVolumes([{ key: 'fuel', m3: 33 }])], t.host.companion));
    await t.host.undo();
    await settle();
    const redo = t.host.redoLabel;
    const bytesBefore = bytes(t.host);
    expect(redo).toBe('Set Fuel volume');
    await t.dragTo('armor', 150, 190);
    expect(t.key('Escape')).toBe(true);
    await settle();
    expect(t.host.redoLabel).toBe(redo);
    expect(bytes(t.host)).toEqual(bytesBefore);
    await t.dragTo('armor', 150, 50);
    await t.letGo('armor');
    expect(t.host.redoLabel).toBe(redo);
    expect(bytes(t.host)).toEqual(bytesBefore);
    t.ws.unmount();
  });

  it('a typed value with a decimal comma or dots as thousands is read as meant, and an unclear one is refused with a message', async () => {
    const t = await setup(designBytes([], true));
    const type = async (k: string, v: string): Promise<void> => {
      t.field(k).value = v;
      t.field(k).fire('change');
      await settle();
    };
    await type('armor', '1.250.000');
    expect(amounts(t.host.design).armor).toBe(1_250_000);
    await type('fuel', '12,5');
    expect(amounts(t.host.design).fuel).toBe(13);
    t.said.length = 0;
    const label = t.host.undoLabel;
    await type('fuel', '1.250');
    expect(amounts(t.host.design).fuel).toBe(13);
    expect(t.field('fuel').value).toBe('13');
    expect(t.host.undoLabel).toBe(label);
    expect(t.said).toEqual([TEXT.systems.typedUnclear]);
    t.ws.unmount();
  });

  it('an invalid quality or minimum quality committed with Enter puts the old value back at once', async () => {
    const t = await setup();
    for (const [cls, now] of [['quality-input', String(api.qualityOf(t.host.companion))], ['minq-input', '1']] as const) {
      const input = t.el.querySelector(`.${cls}`)!;
      expect(input.value).toBe(now);
      input.focus();
      for (const bad of ['0', '300', '', '2.5']) {
        input.value = bad;
        input.fire('change');
        expect(input.value).toBe(now);
        expect(t.active()).toBe(input);
      }
    }
    expect(t.host.undoLabel).toBeNull();
    t.ws.unmount();
  });

  it('Enter in the quality fields leaves the field, so Ctrl+Z is the window\'s and the undone value shows', async () => {
    // The final fix wave's smoke finding: Enter left the keys in the field, so the next Ctrl+Z was the field's own and the
    // quality stayed. Enter leaves the field, as in the volume rows (typing.ts: Enter and Esc leave a field).
    const t = await setup();
    const was = String(api.qualityOf(t.host.companion));
    for (const cls of ['quality-input', 'minq-input']) {
      const input = t.el.querySelector(`.${cls}`)!;
      input.focus();
      input.value = '200';
      input.fire('change');
      input.fire('keydown', { key: 'Enter' });
      expect(t.active(), cls).not.toBe(input);
    }
    await settle();
    expect(String(api.qualityOf(t.host.companion))).toBe('200');
    await t.host.undo();
    await t.host.undo();
    await settle();
    expect(t.el.querySelector('.quality-input')!.value).toBe(was);
    // Any other key stays the field's.
    const q = t.el.querySelector('.quality-input')!;
    q.focus();
    q.fire('keydown', { key: '5' });
    expect(t.active()).toBe(q);
    t.ws.unmount();
  });

  /** A design with the stations a ship needs for FTL drives: `n` engineer stations holding a Warp 1 drive. */
  function withDrives(n: number): Uint8Array {
    let d = api.applyEdits(api.newDesign('spacecraft', 'Drives'), [hullBox(true)]).design;
    for (let i = 0; i < n; i++) d = api.applyEdits(d, [api.addPartOfType('StationEngineer', { at: [i * 6, 0, 3], facing: [0, -1, 0] }, { module: 260 })]).design;
    return api.saveDesign(d);
  }

  it('an FTL drive row reads like the others: its kind, with no part id and no brackets; the station is in its tip', async () => {
    const t = await setup(withDrives(1));
    const key = t.el.querySelectorAll('.vrow').map((r) => r.dataset.key!).find((k) => k.startsWith('ftl:'))!;
    expect(key).toBeDefined();
    const name = t.row(key).querySelector('.name')!;
    expect(name.textContent).toBe(TEXT.systems.rowName.ftl);
    expect(name.textContent).not.toMatch(/\d|\(|#/);
    expect(name.title).toBe(`Engineer Station, ${TEXT.parts.side[1]}`);
    expect(t.row(key).querySelector('.where')!.textContent).toBe('');
    t.ws.unmount();
  });

  it('two FTL drives are numbered by place, and the second line says which station each is on', async () => {
    const t = await setup(withDrives(2));
    const keys = t.el.querySelectorAll('.vrow').map((r) => r.dataset.key!).filter((k) => k.startsWith('ftl:'));
    expect(keys).toHaveLength(2);
    expect(keys.map((k) => t.row(k).querySelector('.name')!.textContent)).toEqual([TEXT.systems.rowNumbered(TEXT.systems.rowName.ftl, 1), TEXT.systems.rowNumbered(TEXT.systems.rowName.ftl, 2)]);
    for (const k of keys) {
      const where = t.row(k).querySelector('.where')!.textContent;
      expect(where).toBe(TEXT.systems.rowStation(t.row(k).querySelector('.name')!.title));
      expect(where).not.toMatch(/\(/);
    }
    t.ws.unmount();
  });

  it('the quality of the figures stands over the sliders, the minimum quality with the ship', async () => {
    const t = await setup();
    const [volumes, ship] = t.el.querySelectorAll('.half');
    expect(volumes!.querySelector('.quality-name')!.textContent).toBe(TEXT.systems.quality);
    expect(volumes!.querySelector('.minq-input')).toBeNull();
    expect(ship!.querySelector('.minq-input')).not.toBeNull();
    expect(ship!.querySelector('.quality-help')!.textContent).toBe(TEXT.systems.minQualityHelp);
    t.ws.unmount();
  });

  it('shows one half at a time, and Ship Properties opens the half with the name', async () => {
    const t = await setup();
    const [volumes, ship] = t.el.querySelectorAll('.half');
    expect([volumes!.hidden, ship!.hidden]).toEqual([false, true]);
    const { showShipProperties } = await import('../src/renderer/systems/systems-workspace');
    showShipProperties();
    expect(t.jobs.now).toBe('ship');
    expect([volumes!.hidden, ship!.hidden]).toEqual([true, false]);
    expect(t.active()).toBe(t.el.querySelector('.ship-name'));
    t.ws.unmount();
  });

  it('a ship without a name says so over the sliders, and a click goes to the field', async () => {
    const named = await setup();
    expect(named.el.querySelector('.no-name')!.hidden).toBe(true);
    named.ws.unmount();
    const d = api.applyEdits(api.newDesign('spacecraft', ''), [hullBox()]).design;
    const t = await setup(api.saveDesign(d));
    const line = t.el.querySelector('.no-name')!;
    expect(line.hidden).toBe(false);
    line.click();
    expect(t.jobs.now).toBe('ship');
    expect(t.active()).toBe(t.el.querySelector('.ship-name'));
    t.ws.unmount();
  });

  it('while a slider is dragged every row that changes shows from what to what, until another change', async () => {
    const t = await setup();
    const framework = amounts(t.host.design).framework!;
    await t.dragTo('armor', 90);
    expect(t.row('armor').classList.contains('changed')).toBe(true);
    expect(t.row('framework').classList.contains('changed')).toBe(true);
    expect(t.row('fuel').classList.contains('changed')).toBe(false);
    expect(t.row('framework').querySelector('.figure')!.textContent).toMatch(fromToFigures);
    expect(amounts(t.host.design).framework).toBe(framework - 40);
    await t.letGo('armor');
    expect(t.row('armor').classList.contains('changed')).toBe(true);
    await t.host.undo();
    await settle();
    expect(t.row('armor').classList.contains('changed')).toBe(false);
    t.ws.unmount();
  });

  it('with Shift held a slider moves a tenth of the way', async () => {
    const t = await setup();
    await t.dragTo('armor', 60);
    t.slider('armor').fire('pointermove', { clientX: 0, shiftKey: true });
    t.slider('armor').value = '110';
    t.slider('armor').fire('input');
    await settle();
    expect(amounts(t.host.design).armor).toBe(65);
    await t.letGo('armor');
    t.ws.unmount();
  });

  it('a new ship is offered starter volumes, which one click stores as one step and the ship checks take', async () => {
    const t = await setup(designBytes([], true));
    expect(t.el.querySelector('.starter')!.hidden).toBe(false);
    expect(t.host.undoLabel).toBeNull();
    const before = bytes(t.host);
    t.el.querySelector('.set-starter')!.click();
    await settle();
    expect(t.host.undoLabel).toBe(TEXT.systems.label.starter);
    const now = amounts(t.host.design);
    expect(Object.values(now).reduce((a, b) => a + b, 0)).toBe(api.hullVolume(t.host.design));
    const named = api.systemChecks(t.host.design).map((p) => p.id);
    for (const id of ['no-maneuver-drive', 'no-power-plant', 'no-capacitor', 'no-fuel', 'no-life-support', 'power-plant-inadequate', 'capacitor-inadequate']) expect(named, id).not.toContain(id);
    expect(t.el.querySelector('.starter')!.hidden).toBe(true);
    await t.host.undo();
    expect(bytes(t.host)).toEqual(before);
    t.ws.unmount();
  });

  it('the hull volume leads with its figure; how it was counted is in its tip and over the report', async () => {
    const t = await setup();
    const line = t.el.querySelector('.hull-lines')!.children[0]!;
    expect(line.className).toBe('hull-volume');
    expect(line.querySelector('.hull-figure')!.textContent).toBe(TEXT.systems.hullFigure('227'));
    expect(line.querySelector('.hull-label')!.textContent).toBe(TEXT.systems.hullVolume);
    const how = t.el.querySelector('.report-hull')!.children.map((l) => l.textContent);
    expect([TEXT.systems.byGrid, TEXT.systems.byOutlines, TEXT.systems.byBox, TEXT.systems.byOldPlan]).toContain(how[0]);
    expect(line.title).toBe(how.join('\n'));
    t.ws.unmount();
  });

  it('the full report has a figure column, and its left edge is dragged to a width that is kept', async () => {
    const t = await setup();
    t.el.querySelector('.report-open')!.click();
    const lines = t.el.querySelector('.report-lines')!.querySelectorAll('.line');
    const volume = lines.find((l) => l.dataset.key === 'hull.volume')!;
    expect([volume.querySelector('.figure')!.textContent, volume.querySelector('.words')!.textContent]).toEqual(['227m³', ' Volume']);
    const armor = lines.find((l) => l.dataset.key === 'hull.armor')!;
    expect([armor.querySelector('.figure')!.textContent, armor.text().startsWith('Armor')]).toEqual(['', true]);
    const frame = t.el.querySelector('.report-frame')!;
    const handle = frame.querySelector('.splitter')!;
    handle.fire('pointerdown', { button: 0, pointerId: 1 });
    handle.fire('pointermove', { clientX: -800 }); // the fake frame ends at 100
    expect([frame.style['--report-width'], t.layout.now.reportWidth]).toEqual(['900px', 900]);
    handle.fire('pointerup', {});
    t.ws.unmount();
  });

  it('every module stands in one section under the sliders, in their order, and none between them', async () => {
    const t = await setup();
    for (const row of t.el.querySelectorAll('.vrow')) expect(row.querySelector('.module'), row.dataset.key).toBeNull();
    expect(t.el.querySelector('.modules')!.querySelectorAll('.module').map((m) => m.dataset.slot)).toEqual(['capacitor', 'lifeSupport', 'maneuverDrive', 'powerPlant', 'hull', 'cnc']);
    t.ws.unmount();
  });

  it('a slider whose module is missing says so, and a click there opens its choices under Modules', async () => {
    const t = await setup(crewed(['StationShield']).bytes);
    // The game shows the shields' slider for a station with a module, or for a volume that is left there.
    await t.host.edit('Volume', [api.setVolumes([{ key: 'shields', m3: 5 }], { rebalance: false })]);
    await settle();
    const lack = t.row('shields').querySelector('.lack')!;
    expect([lack.hidden, lack.textContent]).toEqual([false, TEXT.systems.lacksModule]);
    expect(t.row('capacitor').querySelector('.lack')!.hidden).toBe(true);
    lack.click();
    const at = t.el.querySelector('.modules')!.querySelectorAll('.module').find((m) => m.dataset.slot === 'shields')!;
    expect(t.active()).toBe(at.querySelector('.module-open'));
    at.querySelector('.option')!.click();
    await settle();
    expect(t.row('shields').querySelector('.lack')!.hidden).toBe(true);
    t.ws.unmount();
  });

  it('a shield or sensor station without a module has its slider, which says so and leads to the choices', async () => {
    const t = await setup(crewed(['StationShield', 'StationSensor']).bytes);
    for (const key of ['shields', 'sensors']) {
      const lack = t.row(key).querySelector('.lack')!;
      expect([lack.hidden, lack.textContent], key).toEqual([false, TEXT.systems.lacksModule]);
      lack.click();
      const at = t.el.querySelector('.modules')!.querySelectorAll('.module').find((m) => m.dataset.slot === key)!;
      expect(t.active(), key).toBe(at.querySelector('.module-open'));
    }
    t.ws.unmount();
  });

  it('with the full report open a drag opens no box of what changes, which the report shows already', async () => {
    const t = await setup();
    const report = t.el.querySelector('.report-open')!;
    // The report stays open while the window is: an earlier case may have left it so.
    if (t.el.querySelector('.report-frame')!.hidden) report.click();
    await t.dragTo('armor', 150);
    expect(t.el.querySelector('.preview')!.hidden).toBe(true);
    // Closed in the middle of the drag, the box has it to say again.
    report.click();
    expect(t.el.querySelector('.preview')!.text()).toContain(TEXT.systems.changesHead);
    await t.letGo('armor');
    t.ws.unmount();
  });

  it('every module row and every option in the module menu shows the game\'s picture for it', async () => {
    const t = await setup();
    for (const slot of api.DESIGN_MODULE_SLOTS) {
      const row = t.el.querySelector(`[data-slot="${slot}"]`)!;
      const open = row.querySelector('.module-open')!;
      const icon = open.querySelector('.module-icon')!;
      expect(icon.hidden, slot).toBe(false);
      expect(api.modulesFor(slot).map((m) => `../assets/pictures/${api.moduleIconFile(m.cid)!}`), slot).toContain(icon.src);
      open.click();
      const options = row.querySelectorAll('.option');
      expect(options.map((o) => o.dataset.cid), slot).toEqual(api.modulesFor(slot).map((m) => String(m.cid)));
      for (const o of options) {
        const pic = o.querySelector('.module-icon')!;
        expect(pic.hidden, `${slot} ${o.dataset.cid}`).toBe(false);
        expect(pic.src).toBe(`../assets/pictures/${api.moduleIconFile(Number(o.dataset.cid))!}`);
      }
      open.click();
    }
    t.ws.unmount();
  });

  it("a width handle sets this tab's own width, between 360 and 720 px and under half the window, and leaves the page's alone", async () => {
    const page: string[] = [];
    (globalThis.document as unknown as { documentElement: unknown }).documentElement = { style: { setProperty: (k: string) => void page.push(k) } };
    const t = await setup();
    const space = t.el.querySelector('#systemsspace')!;
    const set = space.style;
    const handle = space.children.find((c) => c.className.includes('splitter'))!;
    expect(handle).toBeDefined();
    handle.fire('pointerdown', { button: 0, pointerId: 1 });
    // The fake workspace's right edge is at 100: a pointer at x gives a panel of 100 - x.
    for (const [x, width] of [[0, '360px'], [-300, '400px'], [-620, '720px'], [-900, '720px']] as const) {
      handle.fire('pointermove', { clientX: x });
      expect(set['--right-width'], String(x)).toBe(`min(${width}, 48vw)`);
    }
    handle.fire('pointerup', {});
    handle.fire('pointermove', { clientX: -200 });
    expect(set['--right-width'], 'after the pointer is let go').toBe('min(720px, 48vw)');
    expect(page).toEqual([]);
    t.ws.unmount();
  });

  it('the style fits the narrowest column: the handle outside the grid, no fixed-height button, no track wider than the name', () => {
    const read = (f: string): { sel: string; body: string }[] =>
      [...readFileSync(fileURLToPath(new URL(f, import.meta.url)), 'utf8').matchAll(/^\s*([#.][^{}\n]*)\{([^}]*)\}/gm)].map((m) => ({ sel: m[1]!.trim(), body: m[2]! }));
    const page = read('../index.html');
    const own = read('../src/renderer/systems/systems.css');
    const rule = (from: typeof page, sel: string): string => {
      const r = from.find((x) => x.sel === sel);
      expect(r, `the rule "${sel}" exists`).toBeDefined();
      return r!.body;
    };
    expect(rule(page, '#systemsspace > .splitter')).toMatch(/position:\s*absolute/);
    expect(rule(own, '#systemsspace > .beside')).toMatch(/position:\s*absolute/);
    expect(rule(own, '#systems.sys')).toMatch(/overflow-x:\s*hidden/);
    expect(rule(own, '.sys button')).toMatch(/height:\s*auto/);
    expect(rule(own, '.sys button')).toMatch(/white-space:\s*normal/);
    expect(rule(own, '.sys .module-icon')).toMatch(/flex:\s*none/);
    // The report stands beside the column, with a width of its own.
    for (const r of own.filter((x) => !x.sel.startsWith('.report'))) for (const g of r.body.matchAll(/grid-template-columns:\s*([^;]*)/g)) for (const px of g[1]!.matchAll(/(\d+)px/g)) expect(Number(px[1]), `${r.sel}: ${g[0]}`).toBeLessThanOrEqual(84);
  });

  // ---------------------------------------------------------------- Systems S2 Task 3: the Crew section and the module row

  /** A hull with the named stations, in order, each in the Bridge; the ids of the stations follow. */
  function crewed(names: readonly string[]): { bytes: Uint8Array; ids: number[] } {
    let d = api.applyEdit(api.newDesign('spacecraft', 'Crew'), api.addPartOfType('Hull', { faces: api.reverseFacing(api.box([-60, -60, -20], [60, 60, 20])) })).design;
    const ids: number[] = [];
    names.forEach((name, i) => {
      d = api.applyEdit(d, api.addPartOfType(name, { at: [i * 6 - 12, 12, 2.4], facing: [0, 1, 0] }, {}, { group: 'Bridge' })).design;
      ids.push(d.parts[d.parts.length - 1]!.id);
    });
    return { bytes: api.saveDesign(d), ids };
  }

  it('with one of several turrets picked, a module goes into that one alone, and All is there beside it', async () => {
    const { bytes: b, ids } = crewed(['StationShield', 'StationShield', 'StationShield']);
    const t = await setup(b);
    const fitted = (): number[] => ids.map((id) => api.partModule(t.host.design, id)!.module);
    const place = (): FakeEl => t.el.querySelector('[data-slot="shields"]')!;
    const other = api.partModule(t.host.design, ids[1]!)!.fits.find((m) => !fitted().includes(m.cid))!;
    const was = fitted();
    t.selection.set([ids[1]!]);
    place().querySelector('.module-open')!.click();
    expect(place().querySelectorAll('.module-kind').filter((k) => k.classList.contains('on')).map((k) => k.textContent)).toEqual([TEXT.systems.kindPicked(1)]);
    place().querySelector(`.option[data-cid="${other.cid}"]`)!.click();
    await settle();
    expect(fitted()).toEqual([was[0], other.cid, was[2]]);
    // All of them, once the user says so.
    place().querySelector('.module-open')!.click();
    place().querySelectorAll('.module-kind').find((k) => k.textContent === TEXT.systems.kindAll(3))!.click();
    place().querySelector(`.option[data-cid="${other.cid}"]`)!.click();
    await settle();
    expect(fitted()).toEqual([other.cid, other.cid, other.cid]);
    t.ws.unmount();
  });

  it("a picked transporter's pads are told of under the sliders, and a click goes to them in Ship", async () => {
    const { bytes: b, ids } = crewed(['StationTransporter', 'StationHelm']);
    const t = await setup(b);
    const way = t.el.querySelector('.in-ship')!;
    expect(way.hidden).toBe(true);
    t.selection.set([ids[0]!]);
    expect([way.hidden, way.textContent]).toEqual([false, TEXT.systems.padsInShip]);
    way.click();
    expect([t.jobs.now, way.hidden]).toEqual(['ship', true]);
    t.jobs.set('volumes');
    t.selection.set([ids[1]!]);
    expect(way.hidden).toBe(true);
    t.ws.unmount();
  });

  it('each Crew row selects and frames its part, and a deleted part\'s row goes', async () => {
    const { bytes: b, ids } = crewed(['StationHelm', 'StationNavigator', 'StationShield']);
    const t = await setup(b);
    const rows = (): FakeEl[] => t.el.querySelectorAll('.crew-row');
    // The rows are core's, in its order.
    expect(rows().map((r) => r.dataset.part)).toEqual(api.crewRoles(t.host.design)!.rows.map((r) => String(r.part)));
    for (const id of ids) {
      t.ran.length = 0;
      t.el.querySelector(`.crew-row[data-part="${id}"]`)!.click();
      expect(t.selection.ids).toEqual([id]);
      expect(t.ran).toEqual(['view.frameSelected']);
    }
    await t.host.edit('Claude deletes', [api.deletePart(ids[0]!)]);
    await settle();
    expect(rows().map((r) => r.dataset.part)).not.toContain(String(ids[0]));
    expect(rows().length).toBe(2);
    t.ws.unmount();
  });

  it('a missing flight job names the station to add, and no officer reads as optional', async () => {
    const { bytes: b } = crewed(['StationHelm']);
    const t = await setup(b);
    const c = TEXT.systems.crew;
    const flies = t.el.querySelector('.flies')!.text();
    expect(flies).toContain(c.jobPart.navigator);
    expect(flies).toContain(c.jobPart.engineer);
    expect(flies).not.toContain(c.jobPart.helm);
    expect(t.el.querySelector('.flies')!.dataset.state).toBe('no');
    // No officer: plain information, marked optional, never a fault, and nothing asks for berths or beds.
    const officer = t.el.querySelector('.officer')!;
    expect(officer.dataset.state).toBe('optional');
    expect(officer.text()).toBe(c.officerNone(0, 0));
    expect(officer.classList.contains('bad')).toBe(false);
    const all = JSON.stringify([c.officerNone(0, 0), c.officerReady, c.fliesYes, c.fliesReach, c.fliesMissing(['helm'], 'a Helm Station')]);
    expect(all).not.toMatch(/\b(add|more|extra|need)\b[^"]{0,24}\b(berths?|beds?)\b/i);
    t.ws.unmount();
  });

  it('the Crew section follows the design: a station added shows, and the two lines change', async () => {
    const { bytes: b } = crewed(['StationHelm']);
    const t = await setup(b);
    expect(t.el.querySelectorAll('.crew-row').length).toBe(1);
    await t.host.edit('Claude adds', [api.addPartOfType('StationNavigator', { at: [6, 12, 2.4], facing: [0, 1, 0] }, {}, { group: 'Bridge' })]);
    await settle();
    expect(t.el.querySelectorAll('.crew-row').length).toBe(2);
    expect(t.el.querySelector('.flies')!.text()).not.toContain(TEXT.systems.crew.jobPart.navigator);
    t.ws.unmount();
  });

  it('the report is drawn at once and the Crew section says it is working until its checks are in', async () => {
    const { bytes: b } = crewed(['StationHelm']);
    const t = await setup(b);
    const c = TEXT.systems.crew;
    const rows = (): string[] => t.el.querySelectorAll('.crew-row').map((r) => r.dataset.part!);
    expect(t.el.querySelector('.flies')!.text()).not.toBe(c.working);
    t.doc.checker.hold();
    await t.host.edit('Claude adds', [api.addPartOfType('StationNavigator', { at: [6, 12, 2.4], facing: [0, 1, 0] }, {}, { group: 'Bridge' })]);
    await settle();
    // The checks of the new design are held: the report is drawn, and once Crew is late the working mark replaces the old rows.
    await pastMark();
    expect(t.el.querySelector('.crew')!.dataset.state).toBe('working');
    expect(t.el.querySelector('.flies')!.text()).toBe(c.working);
    expect(t.el.querySelector('.crew-rows')!.hidden).toBe(true);
    expect(t.el.querySelector('.report')!.children.length).toBeGreaterThan(0);
    for (let i = 0; i < 4; i++) {
      t.doc.checker.release();
      await settle();
    }
    expect(t.el.querySelector('.crew')!.dataset.state).toBe('ready');
    expect(t.el.querySelector('.crew-rows')!.hidden).toBe(false);
    expect(rows()).toEqual(api.crewRoles(t.host.design)!.rows.map((r) => String(r.part)));
    t.ws.unmount();
  });

  it('an edit made while the checks run never shows the old design\'s crew', async () => {
    const { bytes: b, ids } = crewed(['StationHelm', 'StationNavigator']);
    const t = await setup(b);
    const rows = (): string[] => t.el.querySelectorAll('.crew-row').map((r) => r.dataset.part!);
    t.doc.checker.hold();
    await t.host.edit('Claude renames', [api.setDesignProperties({ name: 'Moved' })]);
    await settle();
    await t.host.edit('Claude deletes', [api.deletePart(ids[1]!)]);
    await settle();
    await pastMark();
    expect(t.el.querySelector('.crew')!.dataset.state).toBe('working');
    for (let i = 0; i < 8; i++) {
      t.doc.checker.release();
      await settle();
      // At no point do the deleted station's row or the old design's lines come back.
      expect(t.el.querySelector('.crew-rows')!.hidden ? [] : rows()).not.toContain(String(ids[1]));
    }
    expect(t.el.querySelector('.crew')!.dataset.state).toBe('ready');
    expect(rows()).toEqual(api.crewRoles(t.host.design)!.rows.map((r) => String(r.part)));
    expect(rows()).toEqual([String(ids[0])]);
    t.ws.unmount();
  });

  it('a Crew answer for a view that has been replaced is dropped, whatever it holds', async () => {
    const { bytes: b, ids } = crewed(['StationHelm', 'StationNavigator']);
    const t = await setup(b);
    const asked: ((a: Awaited<ReturnType<typeof t.host.systemsCrew>>) => void)[] = [];
    (t.host as unknown as { systemsCrew: () => Promise<unknown> }).systemsCrew = () => new Promise((r) => void asked.push(r as never));
    const rows = (): string[] => (t.el.querySelector('.crew-rows')!.hidden ? [] : t.el.querySelectorAll('.crew-row').map((r) => r.dataset.part!));
    await t.host.edit('Claude deletes', [api.deletePart(ids[1]!)]);
    await settle();
    const first = api.crewRoles(t.host.design)!;
    await t.host.edit('Claude renames', [api.setDesignProperties({ name: 'Moved' })]);
    await settle();
    expect(asked).toHaveLength(2);
    // The first view's answer comes in after the second view was drawn: it is of no design on show.
    asked[0]!({ ok: true, crew: first });
    await pastMark();
    expect(t.el.querySelector('.crew')!.dataset.state).toBe('working');
    expect(rows()).toEqual([]);
    asked[1]!({ ok: true, crew: api.crewRoles(t.host.design)! });
    await settle();
    expect(rows()).toEqual([String(ids[0])]);
    t.ws.unmount();
  });

  it('the working mark shows only when Crew takes longer than 250 ms after the answer', async () => {
    const { CREW_WORKING_MS } = await import('../src/renderer/systems/systems-workspace');
    expect(CREW_WORKING_MS).toBe(250);
    const { CrewView } = await import('../src/renderer/systems/crew-view');
    const note = vi.spyOn(CrewView.prototype, 'note');
    try {
      const { bytes: b } = crewed(['StationHelm']);
      const t = await setup(b);
      // Crew arrives within the delay (small ship): the mark is never shown, edit after edit.
      for (let i = 0; i < 3; i++) {
        await t.host.edit('Claude renames', [api.setDesignProperties({ name: `Quick ${i}` })]);
        await settle();
      }
      await pastMark();
      expect(note.mock.calls.filter((c) => c[0] === 'working')).toEqual([]);
      expect(t.el.querySelector('.crew')!.dataset.state).toBe('ready');
      // Crew late: nothing at first, the mark once the delay has passed, until Crew arrives.
      t.doc.checker.hold();
      await t.host.edit('Claude renames', [api.setDesignProperties({ name: 'Slow' })]);
      await settle();
      expect(note.mock.calls.filter((c) => c[0] === 'working')).toEqual([]);
      await pastMark();
      expect(t.el.querySelector('.crew')!.dataset.state).toBe('working');
      expect(t.el.querySelector('.flies')!.text()).toBe(TEXT.systems.crew.working);
      for (let i = 0; i < 4; i++) {
        t.doc.checker.release();
        await settle();
      }
      expect(t.el.querySelector('.crew')!.dataset.state).toBe('ready');
      // The mark was shown for that edit only: the next quick edit shows none.
      const shown = note.mock.calls.filter((c) => c[0] === 'working').length;
      await t.host.edit('Claude renames', [api.setDesignProperties({ name: 'Quick again' })]);
      await pastMark();
      expect(note.mock.calls.filter((c) => c[0] === 'working')).toHaveLength(shown);
      expect(t.el.querySelector('.crew')!.dataset.state).toBe('ready');
      t.ws.unmount();
    } finally {
      note.mockRestore();
    }
  });

  it('shows what happened when Crew cannot be worked out: a refused answer and a failed ask both say so, and the mark goes', async () => {
    const { bytes: b } = crewed(['StationHelm']);
    const t = await setup(b);
    const host = t.host as unknown as { systemsCrew: () => Promise<unknown> };
    const flies = (): string => t.el.querySelector('.flies')!.text();
    // The worker refuses (no check worker): the line says why, in place of the rows and the mark.
    host.systemsCrew = () => Promise.resolve({ ok: false, refused: 'no checks here' });
    await t.host.edit('Claude renames', [api.setDesignProperties({ name: 'Refused' })]);
    await pastMark();
    expect(t.el.querySelector('.crew')!.dataset.state).toBe('failed');
    expect(flies()).toBe(TEXT.systems.crew.failed('no checks here'));
    expect(t.el.querySelector('.crew-rows')!.hidden).toBe(true);
    // The ask itself fails.
    host.systemsCrew = () => Promise.reject(new Error('the link broke'));
    await t.host.edit('Claude renames', [api.setDesignProperties({ name: 'Failed' })]);
    await pastMark();
    expect(t.el.querySelector('.crew')!.dataset.state).toBe('failed');
    expect(flies()).toBe(TEXT.systems.crew.failed('the link broke'));
    t.ws.unmount();
  });

  describe('the working mark\'s delay, on faked timers', () => {
    // Only setTimeout is faked: the worker's messages and checks run on setImmediate, so settle() still lets them through.
    afterEach(() => void vi.useRealTimers());

    /** A workspace whose Crew answers wait until the test lets them go (or makes them fail). */
    async function heldCrew() {
      const { bytes: b } = crewed(['StationHelm']);
      const t = await setup(b);
      vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
      const real = t.host.systemsCrew.bind(t.host);
      const held: { go: () => Promise<void>; fail: (why: string) => Promise<void> }[] = [];
      t.host.systemsCrew = (q) =>
        new Promise((done, no) =>
          void held.push({
            go: async () => {
              done(await real(q));
              await settle();
            },
            fail: async (why) => {
              no(new Error(why));
              await settle();
            },
          }),
        );
      const wait = async (ms: number): Promise<void> => {
        vi.advanceTimersByTime(ms);
        await settle();
      };
      const state = (): string | undefined => t.el.querySelector('.crew')!.dataset.state;
      const flies = (): string => t.el.querySelector('.flies')!.text();
      const edit = async (name: string): Promise<void> => {
        await t.host.edit('Claude renames', [api.setDesignProperties({ name })]);
        await settle();
      };
      return { t, held, wait, state, flies, edit };
    }

    it('Crew late by 100 ms never shows the mark; late by 250 ms it does, and not a moment sooner', async () => {
      const { CREW_WORKING_MS } = await import('../src/renderer/systems/systems-workspace');
      const { t, held, wait, state, flies, edit } = await heldCrew();
      await edit('Late by 100');
      expect(held).toHaveLength(1);
      await wait(100);
      expect(state()).toBe('ready');
      expect(flies()).not.toBe(TEXT.systems.crew.working);
      await held[0]!.go();
      expect(state()).toBe('ready');
      // Once Crew is in, the timer's moment passing brings no mark.
      await wait(CREW_WORKING_MS);
      expect(state()).toBe('ready');
      // A slower Crew: nothing up to the last millisecond of the delay, the mark at the delay.
      await edit('Late by more');
      expect(held).toHaveLength(2);
      await wait(CREW_WORKING_MS - 1);
      expect(state()).toBe('ready');
      await wait(1);
      expect(state()).toBe('working');
      expect(flies()).toBe(TEXT.systems.crew.working);
      await held[1]!.go();
      expect(state()).toBe('ready');
      t.ws.unmount();
    });

    it('after a failure that followed the mark, the next Crew late by 100 ms shows the rows, never the mark', async () => {
      const { CREW_WORKING_MS } = await import('../src/renderer/systems/systems-workspace');
      const { CrewView } = await import('../src/renderer/systems/crew-view');
      const note = vi.spyOn(CrewView.prototype, 'note');
      try {
        const { t, held, wait, state, flies, edit } = await heldCrew();
        // The mark shows, then the ask fails: the failed line replaces it.
        await edit('Slow');
        await wait(CREW_WORKING_MS + 10);
        expect(state()).toBe('working');
        await held[0]!.fail('the link broke');
        expect(state()).toBe('failed');
        expect(flies()).toBe(TEXT.systems.crew.failed('the link broke'));
        // The next edit's Crew comes 100 ms late, as a small ship's does: no mark at any point, then the rows.
        const marks = note.mock.calls.filter((c) => c[0] === 'working').length;
        await edit('Next');
        expect(held).toHaveLength(2);
        expect(note.mock.calls.filter((c) => c[0] === 'working')).toHaveLength(marks);
        await wait(100);
        expect(note.mock.calls.filter((c) => c[0] === 'working')).toHaveLength(marks);
        expect(state()).toBe('failed');
        await held[1]!.go();
        expect(state()).toBe('ready');
        expect(t.el.querySelector('.crew-rows')!.hidden).toBe(false);
        expect(t.el.querySelectorAll('.crew-row').length).toBe(1);
        await wait(CREW_WORKING_MS);
        expect(note.mock.calls.filter((c) => c[0] === 'working')).toHaveLength(marks);
        expect(state()).toBe('ready');
        t.ws.unmount();
      } finally {
        note.mockRestore();
      }
    });
  });

  it('shows the module row for the selected station and swaps it as one step; the hull has none', async () => {
    const { bytes: b, ids } = crewed(['StationFireControl']);
    const t = await setup(b);
    const row = t.el.querySelector('.module-row')!;
    expect(row.hidden).toBe(true);
    t.selection.set([ids[0]!]);
    await settle();
    expect(row.hidden).toBe(false);
    const want = api.partModule(t.host.design, ids[0]!)!.fits[1]!;
    row.querySelector(`[data-cid="${want.cid}"]`)!.click();
    await settle();
    expect(api.partModule(t.host.design, ids[0]!)!.module).toBe(want.cid);
    expect(t.host.undoLabel).toBe(TEXT.systems.partModule.label(want.name, 1));
    // The Crew row now says the module, and one undo takes it back.
    expect(t.el.querySelector(`.crew-row[data-part="${ids[0]}"]`)!.text()).toContain(want.name);
    await t.host.undo();
    await settle();
    expect(api.partModule(t.host.design, ids[0]!)!.module).toBe(0);
    t.selection.set([t.host.design.parts.find((p) => p.type === api.PART_TYPES.Hull)!.id]);
    await settle();
    expect(row.hidden).toBe(true);
    t.ws.unmount();
  });

  it("a hover on a module of the row shows the report lines and the checks it would change, and makes no step", async () => {
    const { bytes: b, ids } = crewed(['StationFireControl']);
    const t = await setup(b);
    t.selection.set([ids[0]!]);
    await settle();
    const row = t.el.querySelector('.module-row')!;
    const label = t.host.undoLabel;
    const want = api.partModule(t.host.design, ids[0]!)!.fits[0]!;
    row.querySelector(`[data-cid="${want.cid}"]`)!.fire('pointerenter');
    await rest();
    expect(row.querySelector('.row-preview')!.hidden).toBe(false);
    expect(t.host.undoLabel).toBe(label);
    t.ws.unmount();
  });

  it('a volume typed as 0.500.000 is refused with the reason, and changes nothing', async () => {
    const t = await setup(designBytes(given, true));
    const before = bytes(t.host);
    const shown = t.field('hold').value;
    t.field('hold').value = '0.500.000';
    t.field('hold').fire('change');
    await settle();
    expect(t.said).toContain(TEXT.systems.typedUnclear);
    expect(t.field('hold').value).toBe(shown);
    expect(bytes(t.host)).toEqual(before);
    expect(t.host.undoLabel).toBeNull();
    t.ws.unmount();
  });
});
