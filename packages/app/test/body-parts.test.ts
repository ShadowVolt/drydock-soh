// SPDX-License-Identifier: MIT
// New shapes as bodies (renderer/model/add-shapes.ts, add-panel.ts), and what the Item panel and a tool's panel say of a body (renderer/model/body/body-parts.ts): its cuts,
// that another program changed it, and that its curves will be gone. Over the real core.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { shapeRun } from '../src/renderer/model/add-panel';
import { acrossMiddle, ADD_KINDS, addDefaults, addEdit, shapeNet } from '../src/renderer/model/add-shapes';
import { BodyParts, cutNames, linesLost } from '../src/renderer/model/body/body-parts';
import { newShape } from '../src/renderer/model/form/form-shape';
import { bodyOf, carriersOf } from '../src/renderer/view/drawn-forms';
import { formsFor } from '../src/renderer/view/stands-on-row';
import { FEET_PER_METER as M } from '../src/shared/grid-snap';
import { TEXT } from '../src/shared/text';
import { columnRig } from './helpers/column-rig';
import { installFakeDom, type FakeEl } from './helpers/fake-dom';
import { loopHost, settle } from './helpers/loop-host';

const T = TEXT.model.body.parts;
/** To starboard, clear of the ship's middle. */
const AT: api.Vec3 = [20, 0, 0];

let dom: ReturnType<typeof installFakeDom>;
const ends: (() => void)[] = [];
beforeEach(() => void (dom = installFakeDom()));
afterEach(() => {
  for (const end of ends.splice(0).reverse()) end();
  dom.restore();
});

const rounded = (b: { min: number[]; max: number[] }): number[] => [...b.min, ...b.max].map((v) => +v.toFixed(5));
const cut = (part: number, cutter: number): api.Edit => api.cutPart(part, { part: cutter }, { mode: 'pocket' });

/** A box with a pocket of a smaller box in its top, the panel on it, and what the panel opens. */
async function withPocket() {
  const small = { ...addDefaults('box'), sizeFt: [M, M, M] as api.Vec3 };
  const rig = await columnRig({ edits: [addEdit('box', small, [20, 0, M]), addEdit('box', addDefaults('box'), AT)] });
  const { host, part } = rig;
  const cutter = host.design.parts.find((p) => p.id !== part)!.id;
  const whole = rig.box();
  await host.edit('pocket', [cut(part, cutter)]);
  rig.body.follow(part);
  await settle();
  const opened: unknown[] = [];
  const real = rig.body.open.bind(rig.body);
  rig.body.open = (s) => (opened.push(s), real(s));
  const panel = new BodyParts(rig.ctx);
  ends.push(() => panel.dispose());
  panel.show([part]);
  const root = panel.element as unknown as FakeEl;
  return { ...rig, panel, root, opened, whole, rows: () => root.querySelectorAll('.body-cut'), show: () => panel.show([part]) };
}

describe('shapes and cuts of bodies', () => {
  it('a new box is a body', async () => {
    const host = await loopHost(api.saveDesign(api.newDesign('spacecraft', 'Ship')));
    await host.edit('add', [addEdit('box', addDefaults('box'), AT)]);
    await settle();
    const { id } = host.design.parts.at(-1)!;
    const net = bodyOf(host.companion, id)!;
    expect([net.points.length, net.lines.length, net.areas.length]).toEqual([8, 12, 6]);
    // It flows from the start, and looks like a box.
    expect(net.lines.some((l) => l.straight)).toBe(false);
    expect(api.facesOf(host.design, id).reduce((n, f) => n + f.tris.length, 0)).toBe(12);
    // Every shape of the menu is one, whatever stands beside it.
    for (const kind of ADD_KINDS) expect(addEdit(kind, addDefaults(kind), AT).op, kind).toBe('addBody');
    // Others can stand on it.
    expect([...carriersOf(host.companion)]).toEqual([id]);
    await host.edit('plate', [api.addPartOfType('Mesh', { faces: api.box([19, -1, M], [21, 1, M + 0.2]) })]);
    expect(formsFor(host.design, host.companion, host.design.parts.at(-1)!.id)).toEqual([id]);
  });

  it("the panel's numbers remake it in one step", async () => {
    const host = await loopHost(api.saveDesign(api.newDesign('spacecraft', 'Ship')));
    const run = shapeRun(host, 'box', AT, { closed: () => undefined, took: () => undefined });
    expect(await run.start()).toBe(true);
    await settle();
    const { id } = host.design.parts.at(-1)!;
    await run.set('sizeFt', [4, 6, 8]);
    await settle();
    expect(run.refusal).toBeNull();
    expect(host.design.parts).toHaveLength(1);
    const net = bodyOf(host.companion, id)!;
    const at = net.points.map((p) => api.applyPoint(net.frame, p.at));
    expect([0, 1, 2].map((k) => +(Math.max(...at.map((p) => p[k]!)) - Math.min(...at.map((p) => p[k]!))).toFixed(6))).toEqual([4, 6, 8]);
    await host.undo();
    await settle();
    expect(host.design.parts).toHaveLength(0);
    expect(host.companion.drawings?.parts ?? {}).toEqual({});
    run.close();
  });

  it('one across the middle begins alike on both halves', async () => {
    const alike = (kind: (typeof ADD_KINDS)[number], at: api.Vec3, more = {}): boolean => acrossMiddle(shapeNet(kind, { ...addDefaults(kind), ...more }, at));
    for (const kind of ADD_KINDS) expect(alike(kind, [0, 5, 2]), kind).toBe(true);
    // Beside the middle, over it to one side, or itself not the same on both sides.
    expect([alike('box', AT), alike('box', [1, 0, 0]), alike('wedge', [0, 0, 0], { slope: 'x+' }), alike('cone', [0, 0, 0], { axis: 'x' }), alike('cylinder', [0, 0, 0], { axis: 'x' })]).toEqual([false, false, false, false, true]);

    const host = await loopHost(api.saveDesign(api.newDesign('spacecraft', 'Ship')));
    await host.edit('add', [addEdit('box', addDefaults('box'), [0, 0, 0]), addEdit('box', addDefaults('box'), AT)]);
    await settle();
    const [middle, beside] = host.design.parts.map((p) => p.id) as [number, number];
    expect(host.companion.symmetry[String(middle)]).toMatchObject({ axis: 'x', at: 0 });
    expect(host.companion.symmetry[String(beside)]).toBeUndefined();
  });

  it('cuts are listed, opened and taken out', async () => {
    const x = await withPocket();
    expect(x.root.hidden).toBe(false);
    expect(x.rows()).toHaveLength(1);
    const [row] = x.rows();
    const [name] = row!.querySelectorAll('button');
    expect(name!.textContent).toBe(T.cut.pocket);
    expect((name as unknown as { disabled?: boolean }).disabled).toBe(false);
    const step = Number(row!.dataset.step);
    name!.click();
    expect(x.opened).toEqual([{ part: x.part, cut: step }]);
    // It is worked on now, and the list leads back to the part.
    expect(x.body.subject).toEqual({ part: x.part, cut: step });
    expect(x.rows()[0]!.classList.contains('on')).toBe(true);
    x.root.querySelector('[data-back]')!.click();
    expect(x.body.subject).toEqual({ part: x.part, cut: null });
    expect(x.root.querySelector('[data-back]')).toBeNull();
    // One that can't be opened after all says so.
    x.body.open = () => false;
    x.rows()[0]!.querySelector('[data-open]')!.click();
    expect(x.said.at(-1)).toEqual([T.cantOpen, 'problem']);

    const dug = api.facesOf(x.host.design, x.part).length;
    x.rows()[0]!.querySelector('[data-take-out]')!.click();
    await settle();
    x.show();
    expect(x.host.undoLabel).toBe(T.takeOutStep);
    expect(x.rows()).toHaveLength(0);
    expect(x.root.hidden).toBe(true);
    expect(api.facesOf(x.host.design, x.part).length).toBeLessThan(dug);
    expect(rounded(x.box())).toEqual(rounded(x.whole));
    // More than one of a kind are numbered, and subtract maps to T.cut.subtract.
    const rows = [{ mode: 'pocket' }, { mode: 'hole' }, { mode: 'pocket' }, { mode: 'subtract' }, { op: 'addPlates' }].map((r, i): api.CutRow => ({ step: i + 1, op: 'cutPart', open: true, fits: true, ...r }) as api.CutRow);
    expect(cutNames(rows)).toEqual([T.numbered(T.cut.pocket, 1), T.cut.hole, T.numbered(T.cut.pocket, 2), T.cut.subtract, T.cut.plates]);
  });

  it('Clear Cuts removes every recorded cut from a body in one undo step', async () => {
    const small = { ...addDefaults('box'), sizeFt: [M, M, M] as api.Vec3 };
    const rig = await columnRig({ edits: [addEdit('box', small, [20, -0.5 * M, M]), addEdit('box', small, [20, 0.5 * M, M]), addEdit('box', addDefaults('box'), AT)] });
    const { host, part } = rig;
    const cutters = host.design.parts.filter((p) => p.id !== part).map((p) => p.id);
    const whole = rig.box();
    await host.edit('cut1', [cut(part, cutters[0]!)]);
    await host.edit('cut2', [cut(part, cutters[1]!)]);
    await settle();
    const panel = new BodyParts(rig.ctx);
    ends.push(() => panel.dispose());
    panel.show([part]);
    const root = panel.element as unknown as FakeEl;
    expect(root.querySelectorAll('.body-cut')).toHaveLength(2);
    const clear = root.querySelector('[data-clear-cuts]')!;
    expect(clear.textContent).toBe(T.clearCuts);
    clear.click();
    await settle();
    panel.show([part]);
    expect(host.undoLabel).toBe(T.clearCutsStep);
    expect(root.querySelectorAll('.body-cut')).toHaveLength(0);
    expect(root.hidden).toBe(true);
    expect(rounded(rig.box())).toEqual(rounded(whole));
    // One undo brings both cuts back.
    await host.undo();
    await settle();
    panel.show([part]);
    expect(root.querySelectorAll('.body-cut')).toHaveLength(2);
  });

  it('lists and clears recorded cuts on a Form without showing body-only changed-elsewhere buttons', async () => {
    const small = { ...addDefaults('box'), sizeFt: [M, M, M] as api.Vec3 };
    const rig = await columnRig({ edits: [addEdit('box', small, [0, 0, 3 * M]), api.addForm(newShape('block', 'y', [0, 0, 0]))] });
    const { host, part } = rig;
    const cutter = host.design.parts.find((p) => p.id !== part)!.id;
    await host.edit('form-cut', [cut(part, cutter)]);
    await settle();
    expect(api.cutsOf(host.design, host.companion, part).length).toBe(1);
    const panel = new BodyParts(rig.ctx);
    ends.push(() => panel.dispose());
    panel.show([part]);
    const root = panel.element as unknown as FakeEl;
    expect(root.hidden).toBe(false);
    expect(root.querySelector('.body-changed')!.hidden).toBe(true);
    expect(root.querySelectorAll('.body-cut')).toHaveLength(1);
    root.querySelector('[data-clear-cuts]')!.click();
    await settle();
    panel.show([part]);
    expect(host.undoLabel).toBe(T.clearCutsStep);
    expect(api.cutsOf(host.design, host.companion, part).length).toBe(0);
    expect(root.hidden).toBe(true);
  });

  it('a cut that no longer fits says so', async () => {
    const x = await withPocket();
    expect(x.root.text()).not.toContain(T.notMade);
    const step = Number(x.rows()[0]!.dataset.step);
    // The body that made it, lifted off the hull.
    const lifted = api.cutShape(x.host.companion, x.part, step)!;
    await x.host.edit('lift', [api.setCutter(x.part, step, { ...lifted, frame: api.multiply(api.translation([0, 0, 50]), lifted.frame) })]);
    await settle();
    x.show();
    expect(x.rows()).toHaveLength(1);
    expect(x.root.text()).toContain(T.notMade);
    // Put back it is made again.
    await x.host.edit('back', [api.setCutter(x.part, step, lifted)]);
    await settle();
    x.show();
    expect(x.root.text()).not.toContain(T.notMade);
  });

  it("a pocket that would break through a loft made thinner isn't made, and the row says that", async () => {
    const loft = (top: number): api.SectionLoftSpec => ({ axis: 'y', sections: [-20, 20].map((at) => ({ at, profile: [[-5, -8], [top, -8], [top, 8], [-5, 8]] })) }) as unknown as api.SectionLoftSpec;
    const rig = await columnRig({ edits: [api.addSectionLoft(loft(5))] });
    const { host, part } = rig;
    await host.edit('pocket', [api.cutPart(part, { faces: api.box([-3, -3, 1], [3, 3, 7]) } as api.CutterSpec, { mode: 'pocket' })]);
    const panel = new BodyParts(rig.ctx);
    ends.push(() => panel.dispose());
    const words = async (): Promise<string> => {
      await settle();
      panel.show([part]);
      return (panel.element as unknown as FakeEl).text();
    };
    expect(await words()).not.toContain(T.notMade);
    await host.edit('thinner', [api.addSectionLoft(loft(-2), { replace: part })]);
    expect(await words()).toContain(T.notMade);
  });

  it('changed elsewhere offers both ways', async () => {
    for (const way of [T.keep, T.goBack]) {
      const x = await columnRig({ edits: [addEdit('box', addDefaults('box'), AT)] });
      const before = x.box();
      // As another program leaves it: other faces under the same notes.
      await x.host.edit('elsewhere', [api.replaceGeometry(x.part, api.box([18, -3, -3], [22, 3, 7]))]);
      await settle();
      expect(bodyOf(x.host.companion, x.part), way).not.toBeNull();
      const panel = new BodyParts(x.ctx);
      ends.push(() => panel.dispose());
      panel.show([x.part]);
      const root = panel.element as unknown as FakeEl;
      expect(root.text(), way).toContain(T.changed);
      expect(root.hidden, way).toBe(false);
      root.querySelectorAll('button').find((b) => b.textContent === way)!.click();
      await settle();
      panel.show([x.part]);
      expect(root.hidden, way).toBe(true);
      expect(x.host.undoLabel, way).toBe(way);
      if (way === T.goBack) expect(rounded(x.box())).toEqual(rounded(before));
      else {
        expect(x.box().max[2]).toBeCloseTo(7, 5);
        expect(bodyOf(x.host.companion, x.part)!.lines.every((l) => l.straight)).toBe(true);
      }
    }
  });

  it('subdivide warns first', async () => {
    const x = await columnRig({ edits: [api.addPartOfType('Hull', { faces: api.box([-14, -4, 0], [-10, 4, 4]) }), addEdit('box', addDefaults('box'), AT)] });
    const old = x.host.design.parts.find((p) => p.id !== x.part)!.id;
    for (const op of ['subdivideParts', 'decimateParts', 'filletParts', 'shellPart', 'deformPart', 'symmetrizePart', 'conformToSurface'] as const) expect(linesLost(x.host, op, [x.part]), op).toBe(T.linesLost);
    // Tools that work on the lines, parts without any, and a bridge within the one part say nothing.
    for (const op of ['loopCut', 'pushPull', 'slicePart', 'cutPart', 'bridge'] as const) expect(linesLost(x.host, op, [x.part]), op).toBeNull();
    expect(linesLost(x.host, 'bridge', [old, x.part])).toBe(T.linesLost);
    expect(linesLost(x.host, 'subdivideParts', [old])).toBeNull();
    expect(linesLost(x.host, 'subdivideParts', [])).toBeNull();
    // Straight lines are no loss.
    await x.host.edit('straight', [api.setLines(x.part, { areas: bodyOf(x.host.companion, x.part)!.areas.map((a) => a.id) }, { straight: true })]);
    await settle();
    expect(linesLost(x.host, 'subdivideParts', [x.part])).toBeNull();
  });
});
