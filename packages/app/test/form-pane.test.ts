// SPDX-License-Identifier: MIT
// The form pane and the form's card over the real core (renderer/model/form/): Loft and a pick open it, a drag is one step, and what the Loft panel did before:
// clicks, rings and dots in the view, the table of numbers, the ellipse and the rounded box, the ends.
import * as api from '@drydock-soh/core/api';
import * as THREE from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TEXT } from '../src/shared/text';
import { FormCard } from '../src/renderer/model/form/form-card';
import { FormTools, type FormPane } from '../src/renderer/model/form/form-pane';
import { newShape, sizeOf } from '../src/renderer/model/form/form-shape';
import type { FormState } from '../src/renderer/model/form/form-state';
import { resetUvSplitWidth } from '../src/renderer/surface/uv-split';
import type { LoftInput } from '../src/renderer/view/loft-input';
import { Selection } from '../src/renderer/view/picking';
import { PaintedMaterial } from '../src/renderer/view/painted-material';
import { sidePane } from '../src/renderer/view/side-pane';
import type { WorkspaceContext } from '../src/renderer/workspaces';
import { FEET_PER_METER as M } from '../src/shared/grid-snap';
import { questions } from '../src/shared/questions';
import { KEYMAP } from '../src/shared/keys';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { loopHost, settle } from './helpers/loop-host';

const strips = vi.hoisted(() => ({ centre: null as unknown }));
vi.mock('../src/renderer/model/model-workspace', () => ({ frameStrips: () => strips }));

const T = TEXT.model.form;
type Px = readonly [number, number];
const SIZE: Readonly<Record<string, Px>> = { 'form-side': [800, 200], 'form-section': [800, 600] };

let dom: ReturnType<typeof installFakeDom>;
const ends: (() => void)[] = [];
beforeEach(() => {
  dom = installFakeDom();
  // Keys ask whether they were typed in a field.
  (globalThis as Record<string, unknown>).HTMLElement = FakeEl;
  resetUvSplitWidth();
});
afterEach(() => {
  for (const end of ends.splice(0).reverse()) end();
  delete (globalThis as Record<string, unknown>).HTMLElement;
  resetUvSplitWidth();
  dom.restore();
});

/** The form's half of the page on Model, on a ship with `edits` made. */
async function page(edits: readonly api.Edit[] = []) {
  const host = await loopHost(api.saveDesign(api.newDesign('spacecraft', 'Ship')));
  if (edits.length) await host.edit('ship', [...edits]);
  await settle();
  const row = new FakeEl('div'), centre = new FakeEl('div');
  row.append(centre);
  strips.centre = centre;
  const selection = new Selection();
  const said: string[] = [];
  const ran: string[] = [];
  let input: LoftInput | null = null;
  let hidden: readonly number[] | null = null;
  const overlays = new THREE.Group();
  const none = (): (() => void) => () => undefined;
  const ctx = {
    session: { host, onState: none }, selection, units: () => 'm', status: (text: string) => void said.push(text), keymap: () => KEYMAP, emulate: () => false,
    gridSnap: () => ({ gridFt: M, snapFt: 0.5 * M }), keyTip: (e: { title: string }, text: () => string) => ((e.title = text()), () => undefined), goTo: () => undefined,
    actions: { available: () => (host.undoLabel === null ? 'nothing' : true), run: (id: string) => void ran.push(id) },
    slot: { now: null, onChange: none },
    view: {
      element: new FakeEl('div'), mode: 'object', edit: { on: false, onChange: none }, shown: { putAway: () => new Set<number>(), onLocal: none },
      scene: { overlays, hideParts: (ids: readonly number[] | null) => void (hidden = ids) },
      // From the left at 10 px a foot: along the ship to the right, up the screen.
      viewport: { invalidate: () => undefined, project: (p: api.Vec3) => [500 + p[1] * 10, 500 - p[2] * 10] as [number, number] },
      onDraw: none, onUnits: none, pickStations: (i: LoftInput | null) => void (input = i),
    },
  } as unknown as WorkspaceContext;
  const tools = new FormTools(ctx);
  const card = new FormCard(ctx, () => undefined, tools);
  ends.push(() => card.dispose(), () => tools.close(), () => tools.view.dispose(), () => tools.acts.dispose(), () => tools.state.dispose());
  const place = sidePane(centre as never);
  tools.tab('model');
  const pane = (): FakeEl | undefined => row.querySelector('.form-pane') ?? undefined;
  /** The two drawings get their sizes, as a page lays them out. */
  const laid = async (): Promise<void> => {
    for (const [cls, [width, height]] of Object.entries(SIZE)) {
      const area = pane()?.querySelector(`.${cls}`);
      for (const e of area ? [area, area.querySelector('canvas')!] : []) e.getBoundingClientRect = () => ({ left: 0, top: 0, right: width, bottom: height, width, height });
    }
    // Its place beside the view tells it so when it gets a width.
    (tools as unknown as { readonly pane: FormPane | null }).pane?.resized();
    await settle();
  };
  const fire = (cls: string, type: string, [x, y]: Px, more: object = {}): void => pane()!.querySelector(`.${cls}`)!.querySelector('canvas')!.fire(type, { button: 0, buttons: 1, pointerId: 1, clientX: x, clientY: y, shiftKey: false, ctrlKey: false, metaKey: false, altKey: false, ...more });
  const drag = (cls: string, from: Px, to: Px, more: object = {}): void => {
    fire(cls, 'pointermove', from);
    fire(cls, 'pointerdown', from, more);
    fire(cls, 'pointermove', [(from[0] + to[0]) / 2, (from[1] + to[1]) / 2], more);
    fire(cls, 'pointermove', to, more);
  };
  const buttons = (root: FakeEl | undefined): FakeEl[] => (root?.querySelectorAll('button') ?? []).filter((b) => !b.hidden && !b.parent?.hidden);
  const cardEl = card.element as unknown as FakeEl;
  return {
    host, tools, state: tools.state as FormState, selection, said, ran, row, place, pane, laid, fire, drag, card: cardEl,
    input: () => input, hidden: () => hidden,
    /** What the skin of a drag is drawn with: its faces' material, and whether their edges are drawn. */
    skin: (): { readonly material: THREE.Material; readonly edges: boolean } | null => {
      const faces = overlays.getObjectByName('loft preview')!.children[0]!;
      const mesh = faces.children.find((o): o is THREE.Mesh => o instanceof THREE.Mesh);
      return mesh ? { material: mesh.material as THREE.Material, edges: faces.children.some((o) => o instanceof THREE.LineSegments) } : null;
    },
    /** Whether each part is in one flat color with no texture. */
    plain: () => host.design.parts.map((p) => questions.finishValues({ design: host.design, companion: host.companion }, [{ part: p.id }]).plain),
    button: (words: string, root = pane()) => buttons(root).find((b) => b.textContent === words),
    choice: (value: string, root = pane()) => buttons(root).find((b) => b.dataset.value === value),
    /** A place of the section's drawing by meters, for a form that is 4 by 3 m at most, standing on 0. */
    section: (u: number, v: number): Px => [400 + u * 170, 300 - (v - 1.5) * 170],
    /** A place of the drawing from the side for a block of 12 m that is alone in the ship. */
    side: (along: number, up: number): Px => {
      const scale = (200 - 76) / 3;
      return [400 + along * scale, 100 - (up - 1.5) * scale];
    },
    key: (code: string, more: object = {}): boolean => tools.key({ code, key: code, target: null, ctrlKey: false, shiftKey: false, altKey: false, metaKey: false, preventDefault: () => undefined, ...more } as never),
    enter: () => pane()!.fire('pointerenter'),
    /** Types in a field of the card: the section in hand's, or that of a row of the table. */
    type: async (field: string, text: string, at?: number): Promise<void> => {
      const root = at === undefined ? cardEl : cardEl.querySelectorAll('.form-row').filter((r) => !r.classList.contains('form-head'))[at]!;
      const input = root.querySelector(`[data-field="${field}"]`)!;
      input.value = text;
      input.fire('input');
      input.fire('change');
      await settle();
    },
    /** Width, height and lowest point of a section in meters, as the companion has it. */
    meters: (i: number): readonly number[] => {
      const s = sizeOf(tools.state.stored!, i);
      return [s.width / M, s.height / M, s.low / M].map((v) => +v.toFixed(4));
    },
    along: (): readonly number[] => tools.state.stored!.sections.map((s) => +(s.at / M).toFixed(4)),
    /** The part's own box, so that the mesh is asked and not the record. */
    box: (part: number): readonly number[] => {
      const all = api.facesOf(host.design, part).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos)));
      return [0, 1, 2].flatMap((k) => [Math.min(...all.map((p) => p[k]!)), Math.max(...all.map((p) => p[k]!))]).map((v) => +(v / M).toFixed(3) + 0);
    },
  };
}
type Page = Awaited<ReturnType<typeof page>>;
/** A page with a new form begun by Loft. */
async function begun(): Promise<Page> {
  const t = await page();
  t.tools.begin();
  await settle();
  await t.laid();
  return t;
}
/** A page whose ship has a block, not picked. */
const withBlock = (): Promise<Page> => page([api.addForm(newShape('block', 'y', [0, 0, 0]))]);

describe('Loft', () => {
  it('begins a block at the 3D cursor as one step, picked, with its pane open and the view\'s clicks for it', async () => {
    const t = await begun();
    expect(t.host.undoLabel).toBe(T.label.add);
    expect(t.host.design.parts).toHaveLength(1);
    const { id } = t.host.design.parts[0]!;
    expect([t.selection.ids, t.state.part]).toEqual([[id], id]);
    expect(t.state.name).toContain(T.start.name(1));
    expect(t.box(id)).toEqual([-2, 2, -6, 6, 0, 3]);
    expect(t.place.shown).toBe('form');
    expect([t.tools.drawing, t.input() !== null]).toEqual([true, true]);
    expect(t.said.at(-1)).toBe(T.did.begun);
    expect(t.pane()!.querySelector('.draw-line')!.textContent).toBe(T.view.taking);
    await t.host.undo();
    await settle();
    expect(t.host.design.parts).toHaveLength(0);
    expect([t.state.part, t.tools.drawing]).toEqual([null, false]);
  });

  it('begins it otherwise in the same step: an ellipse, a rounded box, another way, its points', async () => {
    const t = await begun();
    t.choice('ellipse')!.click();
    await settle();
    expect(t.meters(0)).toEqual([3, 3, 0]);
    expect(t.state.stored!.corners).toHaveLength(9);
    const [points] = t.pane()!.querySelectorAll('input').filter((i) => i.getAttribute('aria-label') === T.start.points);
    points!.value = '24';
    points!.fire('input');
    points!.fire('change');
    await settle();
    expect(t.state.stored!.corners).toHaveLength(13);
    t.choice('roundedBox')!.click();
    await settle();
    expect(t.state.stored!.sections[0]!.radii.map((r) => +(r / M).toFixed(4))).toEqual([0.75, 0.75]);
    t.choice('x')!.click();
    await settle();
    const { id } = t.host.design.parts[0]!;
    expect(t.box(id)).toEqual([-6, 6, -2, 2, 0, 3]);
    expect(t.state.name).toContain(T.start.name(1));
    // All of it is the one step.
    await t.host.undo();
    await settle();
    expect(t.host.design.parts).toHaveLength(0);
    expect(t.host.undoLabel).toBeNull();
  });

  it('begins it plain, whatever it begins as, and it stays so on both sides of the ship', async () => {
    const t = await begun();
    expect(t.plain()).toEqual([true]);
    for (const start of ['ellipse', 'roundedBox', 'block', 'x']) {
      t.choice(start)!.click();
      await settle();
      expect(t.plain(), start).toEqual([true]);
    }
    const { acts } = t.tools;
    const steps: readonly (readonly [string, () => Promise<boolean>])[] = [
      ['a section more', () => acts.addHalfway()], ['one moved', () => acts.placeAt(1 * M)], ['wider', () => acts.size('width', 6 * M)], ['a corner more', () => acts.addCorner(t.state.shape!.corners[0]!, 0.5)],
      ['smooth', () => acts.smooth(true)], ['a corner less', () => (t.state.pickCorner(t.state.shape!.corners[2]!), acts.deleteCorner())], ['a section less', () => acts.deleteSection(1)],
      ['open', () => acts.ends('none')], ['closed', () => acts.ends('both')],
    ];
    for (const [what, step] of steps) {
      expect(await step(), `${what}: ${t.said.at(-1)}`).toBe(true);
      await settle();
      expect(t.plain(), what).toEqual([true]);
    }
    const away = await page([api.addForm(newShape('block', 'y', [5 * M, 0, 0]), { flatColor: true })]);
    away.selection.click(away.host.design.parts[0]!.id);
    await away.tools.acts.bothSides(true);
    await away.type('width', '3');
    expect(away.plain()).toEqual([true, true]);
  });

  it('is drawn as it will be while it is dragged: plain when it is plain, and as before when it has a texture', async () => {
    const top: [number, number] = [500 + 6 * M * 10, 500 - 3 * M * 10];
    const drag = async (t: Page): Promise<void> => {
      t.input()!.grab(top);
      t.input()!.drag([top[0], top[1] - 10 * M], { shift: false, ctrl: false });
      await settle();
    };
    const t = await begun();
    const paint = questions.drawPart({ design: t.host.design, companion: t.host.companion }, t.state.part!)!.paint.slice(0, 4);
    await drag(t);
    const { material, edges } = t.skin()!;
    expect(material).toBeInstanceOf(PaintedMaterial);
    expect([...(material as PaintedMaterial).color.getHexString().matchAll(/../g)].map(([v]) => parseInt(v, 16))).toEqual([...paint.slice(0, 3)].map((v) => Math.round(v * 255)));
    expect([paint[3], edges]).toEqual([1, false]);
    t.input()!.drop(true);
    await settle();
    expect([t.skin(), ...t.plain()]).toEqual([null, true]);

    const old = await page([api.addForm(newShape('block', 'y', [0, 0, 0]), { flatColor: false })]);
    old.selection.click(old.host.design.parts[0]!.id);
    old.tools.view.take();
    await drag(old);
    expect([old.skin()!.material.type, old.skin()!.edges]).toEqual(['MeshLambertMaterial', true]);
    old.input()!.drop(true);
    await settle();
    expect(old.plain()).toEqual([false]);
  });

  it('refuses a count of points that can\'t be, and offers the choices no more after another step', async () => {
    const t = await begun();
    t.choice('ellipse')!.click();
    await settle();
    const points = t.pane()!.querySelectorAll('input').find((i) => i.getAttribute('aria-label') === T.start.points)!;
    points.value = '7';
    points.fire('input');
    points.fire('change');
    await settle();
    expect(t.pane()!.text()).toContain(T.start.pointsRange(8, 64));
    expect(t.state.stored!.corners).toHaveLength(9);
    await t.type('width', '4');
    expect(t.pane()!.querySelector('.form-begun')!.hidden).toBe(true);
    expect(t.tools.acts.begun).toBeNull();
  });

  it('while it is on, a click in the view adds a section, past the ends too, and Esc ends that', async () => {
    const t = await begun();
    const click = async (y: number): Promise<void> => {
      t.input()!.click(new THREE.Ray(new THREE.Vector3(-50, y * M, 1 * M), new THREE.Vector3(1, 0, 0)));
      await settle();
    };
    await click(2);
    expect(t.along()).toEqual([-6, 2, 6]);
    expect(t.state.section).toBe(1);
    expect(t.host.undoLabel).toBe(T.label.addSection);
    await click(9);
    expect(t.along()).toEqual([-6, 2, 6, 9]);
    expect(t.meters(3)).toEqual([4, 3, 0]);
    await click(2);
    expect(t.said.at(-1)).toBe(T.pane.tooClose('0.01 m'));
    // A ray along the form gives no place.
    t.input()!.click(new THREE.Ray(new THREE.Vector3(0, -50, 0), new THREE.Vector3(0, 1, 0)));
    expect(t.said.at(-1)).toBe(T.view.noPlace);
    t.input()!.cancel();
    expect([t.input(), t.tools.drawing, t.state.part !== null]).toEqual([null, false, true]);
  });

  it('while it is on, its rings and dots are dragged in the view, one step each, and X takes a ring out', async () => {
    const t = await begun();
    // Seen from the left: the middle of the second section's top.
    const top: [number, number] = [500 + 6 * M * 10, 500 - 3 * M * 10];
    expect(t.input()!.grab(top)).toBe(true);
    t.input()!.drag([top[0], top[1] - 10 * M], { shift: false, ctrl: false });
    expect(sizeOf(t.state.shape!, 1).height / M).toBeCloseTo(5, 6);
    // The page draws it; nothing is made yet.
    await settle();
    expect(t.hidden()).toEqual([t.state.part]);
    expect(t.meters(1)).toEqual([4, 3, 0]);
    t.input()!.drop(true);
    await settle();
    expect(t.meters(1)).toEqual([4, 5, -1]);
    expect([t.host.undoLabel, t.hidden()]).toEqual([T.label.size, null]);
    // Put back, it is as it was.
    const ring: [number, number] = [500 + 6 * M * 10, 500 - 2.5 * M * 10];
    expect(t.input()!.grab(ring)).toBe(true);
    t.input()!.drag([ring[0] + 10 * M, ring[1]], { shift: false, ctrl: true });
    expect(t.state.shape!.sections[1]!.at / M).toBeCloseTo(7, 6);
    t.input()!.drop(false);
    await settle();
    expect(t.along()).toEqual([-6, 6]);
    expect(t.host.undoLabel).toBe(T.label.size);
    // Two are the least; of three one goes.
    expect(t.input()!.remove(ring)).toBe(true);
    await settle();
    expect(t.said.at(-1)).toBe(T.pane.lastSections);
    await t.tools.acts.addHalfway();
    expect(t.input()!.remove(ring)).toBe(true);
    await settle();
    expect(t.along()).toEqual([-6, 0]);
    expect(t.input()!.remove([5, 5])).toBe(false);
  });

  it('gives the view\'s clicks back once the form is changed in its pane', async () => {
    const t = await begun();
    t.drag('form-section', t.section(2, 3), t.section(2.5, 3));
    expect(t.tools.drawing).toBe(false);
    t.fire('form-section', 'pointerup', t.section(2.5, 3));
    await settle();
    expect(t.host.undoLabel).toBe(T.label.corner);
  });
});

describe('the pane', () => {
  it('opens with a pick, shows the whole ship without one, and a click there picks', async () => {
    const t = await withBlock();
    const { id } = t.host.design.parts[0]!;
    expect(t.place.shown).toBeNull();
    t.selection.click(id);
    expect(t.place.shown).toBe('form');
    await t.laid();
    expect(t.pane()!.classList.contains('ship')).toBe(false);
    t.selection.click(null);
    await settle();
    expect([t.place.shown, t.pane()!.classList.contains('ship')]).toEqual(['form', true]);
    expect(t.pane()!.querySelector('.draw-line')!.textContent).toBe(T.pane.pick);
    expect(t.pane()!.querySelector('.draw-figures')!.textContent).toBe(T.pane.all(1, 2));
    t.fire('form-side', 'pointermove', [400, 100], { buttons: 0 });
    expect(t.state.hot).toEqual({ form: id });
    t.fire('form-side', 'pointerdown', [400, 100]);
    t.fire('form-side', 'pointerup', [400, 100]);
    expect(t.state.part).toBe(id);
  });

  it('put away it stays so for this form, until its card or another pick opens it', async () => {
    const t = await withBlock();
    const { id } = t.host.design.parts[0]!;
    t.selection.click(id);
    t.button(T.pane.close)!.click();
    expect([t.place.shown, t.state.part]).toEqual([null, id]);
    await settle();
    t.button(T.card.open, t.card)!.click();
    expect(t.place.shown).toBe('form');
    t.tools.close();
    t.selection.click(null);
    t.selection.click(id);
    expect(t.place.shown).toBe('form');
  });

  it('goes away on other tabs and comes back; on Interior only the card opens it', async () => {
    const t = await withBlock();
    const { id } = t.host.design.parts[0]!;
    t.selection.click(id);
    t.tools.tab('surface');
    expect(t.place.shown).toBeNull();
    t.tools.tab('model');
    expect(t.place.shown).toBe('form');
    t.tools.tab('interior');
    expect(t.place.shown).toBeNull();
    t.selection.click(null);
    t.selection.click(id);
    expect(t.place.shown).toBeNull();
    t.tools.open();
    expect(t.place.shown).toBe('form');
  });

  it('a drag of a corner is one step, drawn by the page until it is let go, in whole centimeters', async () => {
    const t = await withBlock();
    const { id } = t.host.design.parts[0]!;
    t.selection.click(id);
    await t.laid();
    const steps = t.host.undoLabel;
    t.drag('form-section', t.section(2, 3), t.section(2.503, 3.2));
    expect(sizeOf(t.state.shape!, 0).width / M).toBeCloseTo(5, 6);
    await settle();
    expect(t.hidden()).toEqual([id]);
    expect(t.host.undoLabel).toBe(steps);
    t.fire('form-section', 'pointerup', t.section(2.503, 3.2));
    await settle();
    expect(t.host.undoLabel).toBe(T.label.corner);
    expect(t.said.at(-1)).toContain(T.did.corner.one);
    expect([t.meters(0), t.meters(1)]).toEqual([[5, 3.2, 0], [4, 3, 0]]);
    expect(t.box(id)).toEqual([-2.5, 2.5, -6, 6, 0, 3.2]);
    expect([t.hidden(), t.state.isAhead, t.state.corner]).toEqual([null, false, 'c2']);
    await t.host.undo();
    await settle();
    expect(t.box(id)).toEqual([-2, 2, -6, 6, 0, 3]);
  });

  it('on the image a corner goes the other way, and with All in every section', async () => {
    const t = await withBlock();
    t.selection.click(t.host.design.parts[0]!.id);
    await t.laid();
    t.button(T.pane.reach.all)!.click();
    t.drag('form-section', t.section(-2, 3), t.section(-3, 3));
    t.fire('form-section', 'pointerup', t.section(-3, 3));
    await settle();
    expect([t.meters(0), t.meters(1)]).toEqual([[6, 3, 0], [6, 3, 0]]);
    expect(t.said.at(-1)).toContain(T.did.corner.all);
  });

  it('Esc in a drag leaves everything as it was, and so does a line that crosses itself', async () => {
    const t = await withBlock();
    t.selection.click(t.host.design.parts[0]!.id);
    await t.laid();
    const steps = t.host.undoLabel;
    t.drag('form-section', t.section(2, 3), t.section(2.5, 3));
    expect(t.tools.busy).toBe(true);
    expect(t.key('Escape')).toBe(true);
    await settle();
    expect([t.state.isAhead, t.host.undoLabel, t.hidden()]).toEqual([false, steps, null]);
    await t.tools.acts.addCorner('c1', 0.5);
    const made = t.host.undoLabel;
    // The new corner pulled down through the floor and past the middle.
    t.drag('form-section', t.section(2, 1.5), t.section(1, -1));
    await settle();
    expect(t.pane()!.querySelector('.draw-line')!.textContent).toBe(T.pane.crosses);
    t.fire('form-section', 'pointerup', t.section(1, -1));
    await settle();
    expect([t.said.at(-1), t.host.undoLabel, t.state.isAhead]).toEqual([T.pane.crosses, made, false]);
  });

  it('a section is dragged along, and a double click between two adds one that changes nothing', async () => {
    const t = await withBlock();
    const { id } = t.host.design.parts[0]!;
    t.selection.click(id);
    await t.laid();
    t.fire('form-side', 'dblclick', t.side(2, 1));
    await settle();
    expect(t.along()).toEqual([-6, 2, 6]);
    expect([t.state.section, t.host.undoLabel, t.box(id)]).toEqual([1, T.label.addSection, [-2, 2, -6, 6, 0, 3]]);
    t.drag('form-side', t.side(2, 1), t.side(4, 1));
    t.fire('form-side', 'pointerup', t.side(4, 1));
    await settle();
    expect(t.along()[1]).toBeCloseTo(4, 1);
    expect(t.host.undoLabel).toBe(T.label.section);
    // A click alone picks it.
    t.fire('form-side', 'pointerdown', t.side(6, 1));
    t.fire('form-side', 'pointerup', t.side(6, 1));
    expect(t.state.section).toBe(2);
  });

  it('a double click on an edge adds a corner in every section, and the radius slides as one step', async () => {
    const t = await withBlock();
    t.selection.click(t.host.design.parts[0]!.id);
    await t.laid();
    t.fire('form-section', 'dblclick', t.section(2, 1.5));
    await settle();
    expect(t.state.stored!.corners).toEqual(['c1', 'c3', 'c2']);
    expect(t.state.corner).toBe('c3');
    t.state.pickCorner('c2');
    const slider = t.pane()!.querySelectorAll('input').find((i) => i.type === 'range')!;
    for (const r of [0.2, 0.5]) {
      slider.value = String(r * M);
      slider.fire('input');
    }
    expect(t.state.shape!.sections[0]!.radii[2]! / M).toBeCloseTo(0.5, 6);
    slider.fire('change');
    await settle();
    expect(t.host.undoLabel).toBe(T.label.radius);
    await t.host.undo();
    await settle();
    expect(t.host.undoLabel).toBe(T.label.addCorner);
    t.fire('form-section', 'dblclick', t.section(0.5, 1));
    await settle();
    expect(t.host.undoLabel).toBe(T.label.addCorner);
  });

  it('an edge pulled out brings a new corner along, in every section, as one step', async () => {
    const t = await withBlock();
    const { id } = t.host.design.parts[0]!;
    t.selection.click(id);
    await t.laid();
    const before = t.host.undoLabel;
    // From the dot halfway up the side.
    t.drag('form-section', t.section(2, 1.5), t.section(2.6, 1.5));
    expect(t.state.corner).toBe('c3');
    t.fire('form-section', 'pointerup', t.section(2.6, 1.5));
    await settle();
    expect([t.host.undoLabel, t.state.stored!.corners]).toEqual([T.label.addCorner, ['c1', 'c3', 'c2']]);
    expect([t.meters(0)[0], t.meters(1)[0]]).toEqual([5.2, 4]);
    // Switching to section 1 and dragging at the rail's position (at the refitted 5.2 m scale) grabs existing `c3` instead of spawning `c4`.
    t.state.pickSection(1);
    const scale = (800 - 120) / 5.2;
    const atSec = (u: number, v: number): Px => [400 + u * scale, 300 - (v - 1.5) * scale];
    t.drag('form-section', atSec(2, 1.5), atSec(2.4, 1.5));
    expect(t.state.corner).toBe('c3');
    t.fire('form-section', 'pointerup', atSec(2.4, 1.5));
    await settle();
    expect(t.state.stored!.corners).toEqual(['c1', 'c3', 'c2']);
    expect(t.meters(1)[0]).toBeCloseTo(4.8, 2);
    await t.host.undo();
    await settle();
    await t.host.undo();
    await settle();
    expect([t.host.undoLabel, t.state.stored!.corners, t.box(id)]).toEqual([before, ['c1', 'c2'], [-2, 2, -6, 6, 0, 3]]);
  });

  it('from the side, a section is pulled up by its end, and a dot between two brings another section along; Esc leaves no trace', async () => {
    const t = await withBlock();
    const { id } = t.host.design.parts[0]!;
    t.selection.click(id);
    await t.laid();
    t.drag('form-side', t.side(6, 3), t.side(6, 3.5));
    t.fire('form-side', 'pointerup', t.side(6, 3.5));
    await settle();
    expect(t.host.undoLabel).toBe(T.label.edge);
    expect([t.meters(0), t.along()]).toEqual([[4, 3, 0], [-6, 6]]);
    expect(t.meters(1)[1]).toBeCloseTo(3.5, 1);
    expect(t.meters(1)[2]).toBeCloseTo(0, 6);
    await t.host.undo();
    await settle();
    const steps = t.host.undoLabel;
    t.drag('form-side', t.side(0, 0), t.side(1, -0.5));
    expect(t.state.shape!.sections).toHaveLength(3);
    t.enter();
    expect(t.key('Escape')).toBe(true);
    await settle();
    expect([t.host.undoLabel, t.along(), t.state.isAhead]).toEqual([steps, [-6, 6], false]);
    t.fire('form-side', 'pointerup', t.side(1, -0.5));
    t.drag('form-side', t.side(0, 0), t.side(1, -0.5));
    t.fire('form-side', 'pointerup', t.side(1, -0.5));
    await settle();
    expect([t.host.undoLabel, t.state.section]).toEqual([T.label.addSection, 1]);
    expect(t.along()[1]).toBeCloseTo(1, 1);
    // The top stays, the bottom went down.
    expect(t.meters(1)[1]! + t.meters(1)[2]!).toBeCloseTo(3, 6);
    expect(t.meters(1)[2]).toBeCloseTo(-0.5, 1);
  });

  it('has its keys only while the pointer is over it', async () => {
    const t = await withBlock();
    const { id } = t.host.design.parts[0]!;
    t.selection.click(id);
    await t.laid();
    for (const code of ['Delete', 'PageUp', 'Home', 'Escape']) expect(t.key(code)).toBe(false);
    t.enter();
    expect(t.key('PageUp')).toBe(true);
    expect(t.state.section).toBe(1);
    expect(t.key('PageDown')).toBe(true);
    expect(t.state.section).toBe(0);
    // Delete never takes the part.
    expect(t.key('Delete')).toBe(true);
    await settle();
    expect(t.said.at(-1)).toBe(T.pane.lastSections);
    t.state.pickCorner('c2');
    expect(t.key('Delete')).toBe(true);
    await settle();
    expect(t.said.at(-1)).toBe(T.pane.lastCorners);
    expect(t.host.design.parts).toHaveLength(1);
    expect(t.key('KeyG')).toBe(false);
    expect(t.key('Escape')).toBe(true);
    expect([t.state.corner, t.state.part]).toEqual([null, id]);
    expect(t.key('Escape')).toBe(true);
    expect(t.state.part).toBeNull();
  });

  it('a form shaped by hand has no handles, and goes back to its sections when the user says so', async () => {
    const t = await withBlock();
    const { id } = t.host.design.parts[0]!;
    await t.host.edit('by hand', [api.moveElements(id, { points: [[2 * M, -6 * M, 3 * M]] }, [1, 0, 0, 0.5 * M, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1])]);
    t.selection.click(id);
    await t.laid();
    expect([t.state.state, t.state.free]).toEqual(['byHand', false]);
    expect(t.pane()!.querySelector('.draw-line')!.textContent).toBe(T.card.byHand);
    t.drag('form-section', t.section(2, 3), t.section(2.5, 3));
    t.fire('form-section', 'pointerup', t.section(2.5, 3));
    await settle();
    expect(t.host.undoLabel).toBe('by hand');
    let answer = 1;
    (window as unknown as { drydock: object }).drydock = { ask: async () => answer };
    t.button(T.card.redraw)!.click();
    await settle();
    expect(t.host.undoLabel).toBe('by hand');
    answer = 0;
    t.button(T.card.redraw)!.click();
    await settle();
    expect([t.host.undoLabel, t.state.state]).toEqual([T.label.redraw, 'drawn']);
    expect(t.box(id)).toEqual([-2, 2, -6, 6, 0, 3]);
  });
});

describe('halves, and a section moved whole', () => {
  /** The card's box for Both Halves Alike, or for On Both Sides. */
  const box = (t: Page, which: 'alike' | 'both'): FakeEl => t.card.querySelectorAll('input').filter((i) => i.type === 'checkbox')[which === 'alike' ? 1 : 2]!;
  const tick = async (t: Page, which: 'alike' | 'both', on: boolean): Promise<void> => {
    box(t, which).checked = on;
    box(t, which).fire('change');
    await settle();
  };

  it('unticked, each half has its own corners in the same shape; ticked, the starboard half counts for both, in one step', async () => {
    const t = await withBlock();
    const { id } = t.host.design.parts[0]!;
    t.selection.click(id);
    await t.laid();
    expect(box(t, 'alike').checked).toBe(true);
    await tick(t, 'alike', false);
    expect([t.host.undoLabel, t.state.stored!.half, t.state.state]).toEqual([T.label.apart, false, 'drawn']);
    expect(t.box(id)).toEqual([-2, 2, -6, 6, 0, 3]);
    expect(t.said.at(-1)).toContain(T.did.apart);
    t.drag('form-section', t.section(-2, 3), t.section(-2.5, 3));
    t.fire('form-section', 'pointerup', t.section(-2.5, 3));
    await settle();
    expect(t.box(id)).toEqual([-2.5, 2, -6, 6, 0, 3]);
    const steps = t.host.undoLabel;
    await tick(t, 'alike', true);
    expect([t.host.undoLabel, t.state.stored!.half]).toEqual([T.label.alike, true]);
    expect(t.box(id)).toEqual([-2, 2, -6, 6, 0, 3]);
    expect(t.said.at(-1)).toContain(T.did.alikeNow.starboard);
    await t.host.undo();
    await settle();
    expect([t.host.undoLabel, t.box(id)]).toEqual([steps, [-2.5, 2, -6, 6, 0, 3]]);
    expect(box(t, 'alike').checked).toBe(false);
  });

  it('a form begun across the ship has them apart from the start', async () => {
    const t = await begun();
    t.choice('x')!.click();
    await settle();
    expect([t.state.stored!.half, t.state.stored!.corners.length, box(t, 'alike').checked]).toEqual([false, 4, false]);
  });

  it('a drag from inside a section moves it whole: up and down with both halves alike, any way without', async () => {
    const t = await withBlock();
    const { id } = t.host.design.parts[0]!;
    t.selection.click(id);
    await t.laid();
    t.drag('form-section', t.section(0.5, 1.5), t.section(1, 2));
    t.fire('form-section', 'pointerup', t.section(1, 2));
    await settle();
    expect([t.host.undoLabel, t.meters(0), t.meters(1)]).toEqual([T.label.shift, [4, 3, 0.5], [4, 3, 0]]);
    expect(t.said.at(-1)).toContain(T.did.whole.one);
    await t.host.undo();
    await settle();
    await tick(t, 'alike', false);
    t.button(T.pane.reach.all)!.click();
    t.drag('form-section', t.section(0.5, 1.5), t.section(1, 2));
    t.fire('form-section', 'pointerup', t.section(1, 2));
    await settle();
    expect(t.box(id)).toEqual([-1.5, 2.5, -6, 6, 0.5, 3.5]);
    // Esc calls one off, and a click inside only lets go of the corner.
    t.state.pickCorner('c2');
    const steps = t.host.undoLabel;
    t.fire('form-section', 'pointerdown', t.section(0.5, 1.5));
    t.fire('form-section', 'pointerup', t.section(0.5, 1.5));
    await settle();
    expect([t.state.corner, t.host.undoLabel]).toEqual([null, steps]);
  });

  it('has a number for it, which stands there only while the halves differ', async () => {
    const t = await withBlock();
    t.selection.click(t.host.design.parts[0]!.id);
    await settle();
    const numbers = t.card.querySelector('.form-numbers')!;
    expect(numbers.classList.contains('apart')).toBe(false);
    await tick(t, 'alike', false);
    expect(numbers.classList.contains('apart')).toBe(true);
    await t.type('across', '1.5', 1);
    expect(t.host.undoLabel).toBe(T.label.shift);
    expect([sizeOf(t.state.stored!, 0).center / M, sizeOf(t.state.stored!, 1).center / M].map((v) => +v.toFixed(4))).toEqual([0, 1.5]);
  });

  it('Both Sides stays while one side is moved, and puts the copy back across after both were moved one way', async () => {
    const t = await page([api.addForm(newShape('block', 'y', [5 * M, 0, 0]), { bothSides: true })]);
    const parts = t.host.design.parts.map((p) => p.id);
    expect(parts).toHaveLength(2);
    const id = parts.find((p) => t.box(p)[0]! > 0)!, other = parts.find((p) => p !== id)!;
    t.selection.click(id);
    await settle();
    expect([box(t, 'both').checked, t.state.strayed]).toEqual([true, null]);
    // As G moves it: the picked one, and the other goes along on its side.
    const by = api.translation([1 * M, 0, 0]);
    await t.host.edit('G', api.handEdits([api.transformParts([id], by)], t.host.companion));
    await settle();
    expect([box(t, 'both').checked, t.state.strayed, t.box(id).slice(0, 2), t.box(other).slice(0, 2)]).toEqual([true, null, [4, 8], [-8, -4]]);
    await t.host.undo();
    await t.host.edit('G', api.handEdits([api.transformParts([id, other], by)], t.host.companion));
    await settle();
    expect([box(t, 'both').checked, t.state.bothSides, t.state.strayed]).toEqual([false, false, other]);
    const told = t.card.querySelectorAll('p').find((p) => p.textContent === T.card.strayed)!;
    expect(told.hidden).toBe(false);
    await tick(t, 'both', true);
    expect(t.host.undoLabel).toBe(T.label.bothSides);
    expect(t.host.design.parts).toHaveLength(2);
    expect([t.box(id).slice(0, 2), t.box(other).slice(0, 2)]).toEqual([[4, 8], [-8, -4]]);
    expect([box(t, 'both').checked, t.state.strayed, told.hidden]).toEqual([true, null, true]);
    await tick(t, 'both', false);
    expect(t.host.design.parts.map((p) => p.id)).toEqual([id]);
    expect(box(t, 'both').checked).toBe(false);
  });
});

describe('the card', () => {
  it('is there while a form is picked, and has the section in hand and all of them in numbers', async () => {
    const t = await withBlock();
    expect(t.card.hidden).toBe(true);
    t.selection.click(t.host.design.parts[0]!.id);
    await settle();
    expect(t.card.hidden).toBe(false);
    const rows = t.card.querySelectorAll('.form-row').filter((r) => !r.classList.contains('form-head'));
    expect(rows.map((r) => r.querySelectorAll('input').map((i) => i.value))).toEqual([['-6', '4', '3', '0', '1.5'], ['6', '4', '3', '0', '1.5']]);
    expect(rows.map((r) => r.classList.contains('on'))).toEqual([true, false]);
    t.state.hot = { section: 1 };
    expect(rows.map((r) => r.classList.contains('hot'))).toEqual([false, true]);
  });

  it('takes typed numbers, each one step: along, width, height and center height, for any section', async () => {
    const t = await withBlock();
    t.selection.click(t.host.design.parts[0]!.id);
    await settle();
    await t.type('width', '6');
    expect(t.host.undoLabel).toBe(T.label.size);
    await t.type('height', '2', 1);
    expect(t.state.section).toBe(1);
    await t.type('center', '3', 1);
    expect(t.host.undoLabel).toBe(T.label.shift);
    expect([t.meters(0), t.meters(1)]).toEqual([[6, 3, 0], [4, 2, 2]]);
    await t.type('along', '8', 1);
    expect(t.along()).toEqual([-6, 8]);
    // Past its neighbor, the last one makes a dish. As high as it stands it would come out through the skin round it, which is refused.
    await t.tools.acts.addSection(5 * M);
    const [added, words] = [t.host.undoLabel, t.said.length];
    await t.type('along', '1', 2);
    expect([t.along(), t.host.undoLabel, t.said.length]).toEqual([[-6, 5, 8], added, words + 1]);
    await t.type('center', '2.25', 2);
    await t.type('along', '1', 2);
    expect(t.along()).toEqual([-6, 5, 1]);
    const steps = t.host.undoLabel;
    await t.type('width', '0', 0);
    await t.type('height', 'tall', 0);
    expect(t.host.undoLabel).toBe(steps);
    expect(t.card.text()).toContain(TEXT.units.notALength('tall'));
  });

  it('adds a section halfway and past either end repeatedly, including on reversed forms, and takes one out', async () => {
    const t = await withBlock();
    t.selection.click(t.host.design.parts[0]!.id);
    await settle();
    t.button(T.card.addSection, t.card)!.click();
    await settle();
    expect([t.along(), t.state.section]).toEqual([[-6, 0, 6], 1]);
    t.button(T.card.addPast, t.card)!.click();
    await settle();
    expect(t.along()).toEqual([-6, 0, 6, 8]);
    // Clicking Add End Section a second time extends further outward, never in between.
    t.button(T.card.addPast, t.card)!.click();
    await settle();
    expect(t.along()).toEqual([-6, 0, 6, 8, 10]);
    t.button(T.pane.deleteSection, t.card)!.click();
    await settle();
    expect(t.along()).toEqual([-6, 0, 6, 8]);
    // Picking section 0 extends past the start end repeatedly.
    t.state.pickSection(0);
    t.button(T.card.addPast, t.card)!.click();
    await settle();
    t.button(T.card.addPast, t.card)!.click();
    await settle();
    expect(t.along()).toEqual([-10, -8, -6, 0, 6, 8]);
    // On a decreasing/reversed form, Add End Section extends outward (negative), never inward.
    const blk = newShape('block', 'y', [0, 0, 0]);
    const rev: api.FormShape = { ...blk, sections: [blk.sections[1]!, blk.sections[0]!] };
    const r = await page([api.addForm(rev)]);
    r.selection.click(r.host.design.parts[0]!.id);
    await settle();
    r.state.pickSection(1);
    r.button(T.card.addPast, r.card)!.click();
    await settle();
    r.button(T.card.addPast, r.card)!.click();
    await settle();
    expect(r.along()).toEqual([6, -6, -8, -10]);
  });

  it('closes its ends, runs smooth, and stands on both sides of the ship', async () => {
    const t = await page([api.addForm(newShape('block', 'y', [5 * M, 0, 0]))]);
    const { id } = t.host.design.parts[0]!;
    t.selection.click(id);
    await settle();
    const closed = api.facesOf(t.host.design, id).length;
    t.choice('none', t.card)!.click();
    await settle();
    expect([t.host.undoLabel, t.state.stored!.ends]).toEqual([T.label.ends, 'none']);
    expect(api.facesOf(t.host.design, id).length).toBeLessThan(closed);
    const [smooth, , both] = t.card.querySelectorAll('input').filter((i) => i.type === 'checkbox');
    smooth!.checked = true;
    smooth!.fire('change');
    await settle();
    expect(t.state.stored!.smooth).toBe(true);
    both!.checked = true;
    both!.fire('change');
    await settle();
    expect([t.host.undoLabel, t.state.bothSides, t.host.design.parts.length]).toEqual([T.label.bothSides, true, 2]);
    // What is changed on one side is on the other, and it is drawn on both meanwhile.
    expect(t.state.copies).toHaveLength(2);
    await t.type('width', '6');
    const other = t.host.design.parts.find((p) => p.id !== id)!.id;
    expect([t.box(id).slice(0, 2), t.box(other).slice(0, 2)]).toEqual([[2, 8], [-8, -2]]);
  });

  it('toggles Symmetry directly from the form pane toolbar in sync with the card', async () => {
    const t = await withBlock();
    t.selection.click(t.host.design.parts[0]!.id);
    await settle();
    const symBtn = t.button(T.card.alike, t.pane())!;
    expect(symBtn).toBeDefined();
    expect(symBtn.getAttribute('aria-pressed')).toBe('true');
    expect(t.state.stored!.half).toBe(true);
    symBtn.click();
    await settle();
    expect(t.state.stored!.half).toBe(false);
    expect(symBtn.getAttribute('aria-pressed')).toBe('false');
    symBtn.click();
    await settle();
    expect(t.state.stored!.half).toBe(true);
    expect(symBtn.getAttribute('aria-pressed')).toBe('true');
  });

  it('shows recorded cuts count and Clear Cuts on the form card and removes them in one undo step', async () => {
    const t = await page([
      api.addForm(newShape('block', 'y', [0, 0, 0])),
      api.addPartOfType('Hull', { faces: api.box([-0.5 * M, -0.5 * M, 2.5 * M], [0.5 * M, 0.5 * M, 4 * M]) }),
    ]);
    const [formId, cutterId] = t.host.design.parts.map((p) => p.id) as [number, number];
    t.selection.click(formId);
    await settle();
    const clearBtn = () => t.card.querySelector('[data-clear-cuts]');
    expect(clearBtn()!.parent!.hidden).toBe(true);
    await t.host.edit('pocket', [api.cutPart(formId, { part: cutterId }, { mode: 'pocket' })]);
    await settle();
    expect(api.cutsOf(t.host.design, t.host.companion, formId)).toHaveLength(1);
    expect(clearBtn()!.parent!.hidden).toBe(false);
    expect(clearBtn()!.parent!.text()).toContain(`${T.card.cuts}: 1`);
    clearBtn()!.click();
    await settle();
    expect(t.host.undoLabel).toBe(T.card.clearCutsStep);
    expect(api.cutsOf(t.host.design, t.host.companion, formId)).toHaveLength(0);
    expect(clearBtn()!.parent!.hidden).toBe(true);
    await t.host.undo();
    await settle();
    expect(api.cutsOf(t.host.design, t.host.companion, formId)).toHaveLength(1);
  });
});
