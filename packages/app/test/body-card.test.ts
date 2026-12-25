// SPDX-License-Identifier: MIT
// The group Shape in the right column (renderer/model/body/body-card.ts) with the directions of One Way (one-way.ts), and Size in the Item panel (body-parts.ts), over the
// real core.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { addDefaults, addEdit } from '../src/renderer/model/add-shapes';
import { BodyCard, bodyAct, type BodyAction } from '../src/renderer/model/body/body-card';
import { SizeRow } from '../src/renderer/model/body/body-parts';
import { directionFor, sidedAreas, wayLines, wayNow } from '../src/renderer/model/body/one-way';
import { topologyOf } from '../src/renderer/model/edit-selection';
import { bodyOf } from '../src/renderer/view/drawn-forms';
import { FEET_PER_METER as M } from '../src/shared/grid-snap';
import type { Topology } from '../src/shared/packed-topology';
import { TEXT } from '../src/shared/text';
import { columnRig, type ColumnRig } from './helpers/column-rig';
import { installFakeDom, type FakeEl } from './helpers/fake-dom';
import { settle } from './helpers/loop-host';

const T = TEXT.model.body.card;
const P = TEXT.model.body.parts;
/** To starboard, clear of the ship's middle, so that nothing is alike on both sides of it. */
const AT: api.Vec3 = [20, 0, 0];
const BOX = addEdit('box', addDefaults('box'), AT);
/** A box as a ship from before has it: faces and nothing else. */
const OLD = api.addPartOfType('Hull', { faces: api.box([10, -4, 0], [14, 4, 4]) });

let dom: ReturnType<typeof installFakeDom>;
const ends: (() => void)[] = [];
beforeEach(() => void (dom = installFakeDom()));
afterEach(() => {
  for (const end of ends.splice(0).reverse()) end();
  dom.restore();
});

/** The card on a part made by `edits`. */
async function open(edits: readonly api.Edit[] = [BOX], units: 'm' | 'ft' = 'm') {
  const rig = await columnRig({ edits, units });
  const shown: boolean[] = [];
  const card = new BodyCard(rig.ctx, (on) => void shown.push(on));
  ends.push(() => card.dispose());
  const root = card.element as unknown as FakeEl;
  const act = (a: BodyAction): FakeEl => root.querySelector(`[data-act="${a}"]`)!;
  return {
    ...rig, card, root, shown, act,
    half: (way: string): FakeEl => root.querySelector(`[data-way="${way}"]`)!,
    field: (name: string): FakeEl => root.querySelector(`[data-field="${name}"]`)!,
    lit: (): string[] => root.querySelectorAll('.on').filter((b) => !b.parent?.parent?.hidden && !b.parent?.hidden).map((b) => b.dataset.act ?? b.dataset.way ?? ''),
    press: async (b: FakeEl): Promise<void> => {
      b.click();
      await settle();
    },
  };
}
const top = (x: ColumnRig): ((p: api.Vec3) => boolean) => {
  const { max } = x.box();
  return (p) => Math.abs(p[2] - max[2]!) < 1e-6;
};
const all = (): boolean => true;

describe('what the pick is, in the column', () => {
  it('shows what the pick is', async () => {
    const x = await open();
    expect(x.root.hidden).toBe(true);
    expect(await x.pick('edges', top(x))).toBe(4);
    expect(x.shown.at(-1)).toBe(true);
    expect(x.root.text()).toContain(T.picked(4, 'edges'));
    expect(x.lit()).toEqual(['body.curved', 'body.hard']);
    expect(x.root.text()).toContain(T.triangles('12'));
    // Its lines have nothing to run on into, so each is drawn in one piece.
    expect(x.field('steps').placeholder).toBe(T.stepsAuto(1));

    expect(await x.pick('points', top(x))).toBe(4);
    expect(x.root.text()).toContain(T.picked(4, 'points'));
    await x.press(x.act('body.corner'));
    expect(x.lit()).toEqual(['body.corner']);
    await x.press(x.act('body.runsOn'));
    expect(x.lit()).toEqual(['body.runsOn']);

    expect(await x.pick('faces', top(x))).toBe(1);
    expect(x.root.text()).toContain(T.picked(1, 'faces'));
    await x.press(x.act('body.flat'));
    expect(x.lit()).toEqual(['body.flat']);
    // A level area has no diagonal to turn.
    expect(x.act('body.turnDiagonal').hidden).toBe(true);

    x.selection.none();
    await settle();
    expect(x.root.hidden).toBe(true);
    expect(x.shown.at(-1)).toBe(false);
  });

  it('a mixed pick lights nothing', async () => {
    const x = await open();
    const [side] = [x.box().max[0]!];
    expect(await x.pick('edges', (p) => top(x)(p) && Math.abs(p[0] - side) < 1e-6)).toBe(1);
    await x.press(x.act('body.straight'));
    expect(x.lit()).toEqual(['body.straight', 'body.hard']);
    await x.pick('edges', top(x));
    expect(x.lit()).toEqual(['body.hard']);
    expect(x.act('body.straight').getAttribute('aria-pressed')).toBe('false');
  });

  it('each button sends its one edit', async () => {
    const x = await open();
    const cases: readonly (readonly [BodyAction, 'points' | 'edges' | 'faces', string, unknown])[] = [
      ['body.corner', 'points', 'setPoints', { corner: true }],
      ['body.runsOn', 'points', 'setPoints', { corner: false }],
      ['body.straight', 'edges', 'setLines', { straight: true }],
      ['body.curved', 'edges', 'setLines', { straight: false, handles: null }],
      ['body.soft', 'edges', 'setLines', { hard: false }],
      ['body.hard', 'edges', 'setLines', { hard: true }],
      ['body.flat', 'faces', 'setAreas', { shape: 'flat' }],
      ['body.smooth', 'faces', 'setAreas', { shape: 'smooth' }],
    ];
    for (const [a, mode, op, to] of cases) {
      await x.pick(mode, top(x));
      x.sent.length = 0;
      await x.press(x.act(a));
      expect(x.sent.map((s) => s.label), a).toEqual([TEXT.actions[a]]);
      expect(x.sent[0]!.edits.map((e) => e.op), a).toEqual([op]);
      expect(x.sent[0]!.edits[0]!.args[0], a).toBe(x.part);
      expect(x.sent[0]!.edits[0]!.args[2], a).toEqual(to);
    }
    // One undo takes the last one back, by the button's own name.
    await x.pick('edges', top(x));
    await x.press(x.act('body.straight'));
    expect(x.host.undoLabel).toBe(TEXT.actions['body.straight']);
    // New lines, and the whole body by its box.
    x.sent.length = 0;
    const plain = x.root.querySelectorAll('input').find((i) => (i as unknown as { type?: string }).type === 'checkbox')! as FakeEl & { checked?: boolean };
    plain.checked = true;
    plain.fire('change');
    await settle();
    expect(x.sent[0]!.edits).toEqual([api.setBody(x.part, { plainLines: true })]);
    expect(bodyOf(x.host.companion, x.part)?.plainLines).toBe(true);
  });

  it('round is drawn as it is dragged and is one step when let go', async () => {
    const x = await open();
    const drawn: (readonly api.Edit[])[] = [];
    const ended: boolean[] = [];
    Object.assign(x.edit, { bodyDrag: { on: true, to: (edits: () => readonly api.Edit[]) => void drawn.push(edits()), end: (keep = false) => void ended.push(keep) } });
    const slider = x.field('round');
    const row = slider.parent!;
    await x.pick('faces', all);
    expect(row.hidden).toBe(true);
    await x.press(x.act('body.smooth'));
    expect(x.lit()).toEqual(['body.smooth']);
    expect(row.hidden).toBe(false);
    expect(row.text()).toContain(T.round);

    x.sent.length = 0;
    for (const value of ['20', '60']) {
      slider.value = value;
      slider.fire('input');
    }
    const to = (edits: readonly api.Edit[]): unknown => edits[0]!.args[2];
    expect(drawn.map(to)).toEqual([{ shape: 'smooth', round: 0.2 }, { shape: 'smooth', round: 0.6 }]);
    expect(row.text()).toContain('60%');
    expect(x.sent).toEqual([]);
    slider.fire('change');
    await settle();
    expect(x.sent.map((s) => [s.label, s.edits.map((e) => e.op), to(s.edits)])).toEqual([[T.round, ['setAreas'], { shape: 'smooth', round: 0.6 }]]);
    // What was drawn stays until the step has landed, and the slider starts again.
    expect(ended).toEqual([true, false]);
    expect(slider.value).toBe('0');

    // Back at 0 before it is let go is no step.
    slider.value = '30';
    slider.fire('input');
    slider.value = '0';
    slider.fire('input');
    slider.fire('change');
    await settle();
    expect(drawn.at(-1)).toEqual([]);
    expect(x.sent).toHaveLength(1);
  });

  it('turn diagonal goes to the other one and back', async () => {
    const x = await open();
    const { max } = x.box();
    // One corner of the top pulled up: the top is bent.
    await x.pick('points', (p) => p.every((v, k) => Math.abs(v - max[k]!) < 1e-6));
    await x.edit.stepWithPickBack(x.selection, 'pull', () => [api.moveElements(x.part, x.selection.elements()!, api.translation([0, 0, 1]))], [], (() => undefined) as never, undefined as never);
    await x.pick('edges', all);
    await x.press(x.act('body.straight'));
    await x.pick('faces', (p) => p[2] > max[2]! + 0.1);
    expect(x.act('body.turnDiagonal').hidden).toBe(false);
    x.sent.length = 0;
    await x.press(x.act('body.turnDiagonal'));
    await x.press(x.act('body.turnDiagonal'));
    const turned = x.sent.map((s) => (s.edits[0]!.args[2] as { turned: boolean }).turned);
    expect(turned).toHaveLength(2);
    expect(turned[0]).toBe(!turned[1]);
  });

  it('one way asks which way before it does anything', async () => {
    const x = await open();
    await x.pick('faces', top(x));
    x.actions.run('body.oneWay', 'edit');
    await settle();
    expect(x.sent).toEqual([]);
    expect(x.asked.map((a) => [a.title, a.choices.map((c) => c.label)])).toEqual([[T.whichWay, [T.along, T.across]]]);
    x.asked[0]!.pick('across');
    await settle();
    expect(x.sent).toHaveLength(1);
    const to = (i: number): { shape: string; across: api.Vec3 } => x.sent[i]!.edits[0]!.args[2] as never;
    expect(to(0).shape).toBe('oneWay');
    expect(Math.abs(to(0).across[0])).toBeGreaterThan(Math.abs(to(0).across[1]));

    // In the column the two halves are the question. Pointing at one shows its direction and does nothing.
    x.half('along').fire('pointerenter');
    expect(x.lines()).toBe(1);
    x.half('along').fire('pointerleave');
    expect(x.lines()).toBe(0);
    expect(x.sent).toHaveLength(1);
    await x.press(x.half('along'));
    expect(x.sent).toHaveLength(2);
    expect(Math.abs(to(1).across[1])).toBeGreaterThan(Math.abs(to(1).across[0]));
  });

  it('typed steps, handles and size take feet and meters', async () => {
    const x = await open([addEdit('cylinder', addDefaults('cylinder'), AT)]);
    // The lines of its upper ring bend; one of them alone has handles.
    expect(await x.pick('edges', top(x))).toBe(4);
    expect(x.field('handle-1-x').parent!.parent!.parent!.parent!.parent!.hidden).toBe(true);
    x.selection.setMany([x.selection.picked[0]!], 'replace');
    await settle();
    expect(x.lit()).toEqual(['body.curved', 'body.hard']);

    x.sent.length = 0;
    await x.type(x.field('steps'), '3');
    expect(x.sent.at(-1)!.edits[0]!.args[2]).toEqual({ steps: 3 });
    expect(x.field('steps').value).toBe('3');
    await x.type(x.field('steps'), '');
    expect(x.sent.at(-1)!.edits[0]!.args[2]).toEqual({ steps: null });
    x.sent.length = 0;
    for (const bad of ['0', '65', '2.5', 'many']) {
      await x.type(x.field('steps'), bad);
      expect(x.root.text(), bad).toContain(T.stepsRange(64));
    }
    expect(x.sent).toEqual([]);

    const handle = (i: number): api.Vec3 => (x.sent[i]!.edits[0]!.args[2] as { handles: [api.Vec3, api.Vec3] }).handles[0];
    await x.type(x.field('handle-1-x'), '0.5');
    await x.type(x.field('handle-1-y'), '2ft');
    expect(handle(0)[0]).toBeCloseTo(0.5 * M, 9);
    // The second number starts from the first.
    expect(handle(1)[0]).toBeCloseTo(0.5 * M, 6);
    expect(handle(1)[1]).toBeCloseTo(2, 9);
    expect(x.host.undoLabel).toBe(T.bend);

    const size = async (units: 'm' | 'ft') => {
      const rig = await columnRig({ edits: [BOX], units });
      const row = new SizeRow(rig.ctx);
      ends.push(() => row.dispose());
      row.show([rig.part]);
      const root = row.element as unknown as FakeEl;
      const type = (axis: string, text: string): Promise<void> => rig.type(root.querySelector(`[data-field="size-${axis}"]`)!, text);
      return { ...rig, root, type };
    };
    const m = await size('m');
    expect(m.root.hidden).toBe(false);
    expect(['x', 'y', 'z'].map((a) => m.root.querySelector(`[data-field="size-${a}"]`)!.value)).toEqual(['2', '2', '2']);
    const middle = [0, 1, 2].map((k) => (m.box().min[k]! + m.box().max[k]!) / 2);
    await m.type('x', '3');
    await m.type('z', '1ft');
    const now = m.box();
    expect(now.max[0]! - now.min[0]!).toBeCloseTo(3 * M, 4);
    expect(now.max[1]! - now.min[1]!).toBeCloseTo(2 * M, 4);
    expect(now.max[2]! - now.min[2]!).toBeCloseTo(1, 4);
    middle.forEach((v, k) => expect((now.min[k]! + now.max[k]!) / 2).toBeCloseTo(v, 4));
    expect(m.host.undoLabel).toBe(P.sizeStep);
    await m.type('y', '0');
    expect(m.root.text()).toContain(P.sizeRange);
    const ft = await size('ft');
    await ft.type('y', '10');
    expect(ft.box().max[1]! - ft.box().min[1]!).toBeCloseTo(10, 4);
  });

  it('steps go to the lines that are picked, however many there are', async () => {
    const x = await open([addEdit('cylinder', { ...addDefaults('cylinder'), sides: 64 } as never, AT)]);
    const t = x.selection.topology;
    x.selection.setMode('edges');
    const upright = t.edges.flatMap(([a, b], e) => (Math.abs(t.points[a]![2] - t.points[b]![2]) > 1 ? [e] : []));
    expect(upright).toHaveLength(64);
    x.selection.setMany(upright.slice(0, 41), 'replace');
    await settle();
    const last = upright[41]!;
    x.selection.setMany([...upright.slice(0, 40), last], 'replace');
    await settle();
    x.sent.length = 0;
    await x.type(x.field('steps'), '2');
    const { edges } = x.sent.at(-1)!.edits[0]!.args[1] as { edges: { a: api.Vec3 }[] };
    expect(edges).toHaveLength(41);
    expect(edges.at(-1)!.a).toEqual(t.points[t.edges[last]![0]]);
  });

  it('hard on an old part makes no net', async () => {
    const x = await open([OLD]);
    expect(await x.pick('edges', top(x))).toBe(4);
    await x.press(x.act('body.soft'));
    await x.press(x.act('body.hard'));
    expect(x.sent.map((s) => [s.label, s.edits[0]!.op])).toEqual([[TEXT.actions['body.soft'], 'markEdges'], [TEXT.actions['body.hard'], 'markEdges']]);
    expect(bodyOf(x.host.companion, x.part)).toBeNull();
    // The first act that needs lines gives it some.
    await x.press(x.act('body.curved'));
    expect(x.sent.at(-1)!.edits[0]!.op).toBe('setLines');
    expect(bodyOf(x.host.companion, x.part)?.lines.length).toBe(12);
    expect(x.lit()).toContain('body.curved');
  });

  it('a form keeps its sections: the group stays away', async () => {
    const section = (id: string, at: number): api.FormSection => ({ id, at, places: [[18, at, 0], [22, at, 0], [22, at, 4], [18, at, 4]], radii: [0, 0, 0, 0] });
    const x = await open([api.addForm({ axis: 'y', frame: api.identity(), corners: ['a', 'b', 'c', 'd'], half: false, smooth: false, ends: 'both', sections: [section('s1', 0), section('s2', 8)] })]);
    expect(await x.pick('edges', all)).toBeGreaterThan(0);
    expect(x.root.hidden).toBe(true);
    expect(x.host.companion.drawings?.parts[String(x.part)]?.kind).toBe('form');
  });

  it('an act on a path or with too little picked says why and does nothing', async () => {
    const x = await open();
    const view = { status: x.ctx.status };
    await x.pick('points', (p) => p.every((v, k) => Math.abs(v - x.box().max[k]!) < 1e-6));
    bodyAct(x.edit as never, 'body.flat', view);
    expect(x.said.at(-1)).toEqual([TEXT.edit.noWhole.faces, 'problem']);
    x.selection.none();
    bodyAct(x.edit as never, 'body.corner', view);
    expect(x.said.at(-1)).toEqual([TEXT.edit.nothingPicked, 'problem']);
    bodyAct({ ...x.edit, onEnds: true } as never, 'body.corner', view);
    expect(x.said.at(-1)).toEqual([TEXT.interior.gameParts.pathOnly, 'problem']);
    expect(x.sent).toEqual([]);
  });
});

describe('the two directions of an area', () => {
  /** A tube of eight sides along the ship, round enough that its sides face every way. */
  const tube = (): Topology => {
    const ring = Array.from({ length: 8 }, (_, i): readonly [number, number] => [5 * Math.cos((i * Math.PI) / 4 + 0.2), 5 * Math.sin((i * Math.PI) / 4 + 0.2)]);
    const quads = ring.map(([x, z], i): api.Vec3[] => {
      const [u, w] = ring[(i + 1) % 8]!;
      return [[x, 0, z], [u, 0, w], [u, 12, w], [x, 12, z]];
    });
    return topologyOf(api.mesh(quads.flat(), quads.map((_, i) => [4 * i, 4 * i + 1, 4 * i + 2, 4 * i + 3])));
  };

  it('one direction says across for sides that face every way', () => {
    const t = tube();
    const areas = sidedAreas(t, t.faces.map((_, i) => i));
    expect(areas).toHaveLength(8);
    for (const a of areas) expect([Math.abs(a.along[1]), Math.abs(a.across[1])]).toEqual([expect.closeTo(1, 9), expect.closeTo(0, 9)]);
    const across = directionFor(areas, 'across')!;
    const dot = (a: api.Vec3, b: api.Vec3): number => Math.abs(a[0] * b[0] + a[1] * b[1] + a[2] * b[2]);
    for (const a of areas) expect(dot(across, a.across)).toBeGreaterThan(dot(across, a.along) + 0.05);
    expect(dot(directionFor(areas, 'along')!, [0, 1, 0])).toBeCloseTo(1, 9);
    expect(directionFor([], 'along')).toBeNull();
  });

  it('on the end of a hull, along is up and down', () => {
    const t = topologyOf(api.box([-2, 0, 0], [2, 8, 3]));
    const end = t.faces.flatMap((c, f) => (c.every((p) => t.points[p]![1] === 0) ? [f] : []));
    const [a] = sidedAreas(t, end);
    expect(Math.abs(a!.along[2])).toBeCloseTo(1, 9);
    expect(Math.abs(a!.across[0])).toBeCloseTo(1, 9);
  });

  it('the lines that show a direction run between the other two sides, on their curves', () => {
    // One area, 4 ft across and 8 ft along, its two ends bent up by 1 ft in the middle.
    const points: api.Vec3[] = [[0, 0, 0], [4, 0, 0], [4, 8, 0], [0, 8, 0]];
    const t: Topology = {
      points, edges: [[0, 1], [1, 2], [3, 2], [0, 3]], faces: [[0, 1, 2, 3]], corners: [[[0, 1, 2], [0, 2, 3]]], face: [0], inner: [],
      curves: [[[0, 0, 0], [2, 0, 1], [4, 0, 0]], [[4, 0, 0], [4, 8, 0]], [[0, 8, 0], [2, 8, 1], [4, 8, 0]], [[0, 0, 0], [0, 8, 0]]],
    };
    const areas = sidedAreas(t, [0]);
    expect(wayNow(areas)).toBe('along');
    const middle = wayLines(areas, 'along')[1]!;
    expect(middle.map((p) => p.map((v) => +v.toFixed(6))).sort((a, b) => a[1]! - b[1]!)).toEqual([[2, 0, 1], [2, 8, 1]]);
    expect(wayLines(areas, 'across').every(([a, b]) => Math.abs(a[1] - b[1]) < 1e-9 && Math.abs(a[0] - b[0]) === 4)).toBe(true);
    // Straight on all sides it is neither.
    expect(wayNow(sidedAreas({ ...t, curves: undefined }, [0]))).toBeNull();
  });

  it('a side of two lines counts as one', () => {
    const points: api.Vec3[] = [[0, 0, 0], [4, 0, 0], [4, 3, 0.1], [4, 8, 0], [0, 8, 0]];
    const t: Topology = { points, edges: [[0, 1], [1, 2], [2, 3], [3, 4], [4, 0]], faces: [[0, 1, 2, 3, 4]], corners: [[[0, 1, 2], [0, 2, 3], [0, 3, 4]]], face: [0], inner: [] };
    const [a] = sidedAreas(t, [0]);
    expect(a!.sides).toHaveLength(4);
    expect(Math.abs(a!.along[1])).toBeCloseTo(1, 3);
  });
});
