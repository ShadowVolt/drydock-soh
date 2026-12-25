// SPDX-License-Identifier: MIT
// Both Sides in the Item panel (renderer/view/both-sides-row.ts), over the real core: the box makes a part's linked mirror image and takes it away, one step each, and what a
// drag shows of the other side (view/turret-piece.ts showMoved).
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { addDefaults, addEdit } from '../src/renderer/model/add-shapes';
import { newShape } from '../src/renderer/model/form/form-shape';
import { BothSidesRow } from '../src/renderer/view/both-sides-row';
import { acrossOf } from '../src/renderer/view/drawn-forms';
import { ownBox } from '../src/renderer/view/part-rows';
import { dropMoved, showMoved } from '../src/renderer/view/turret-piece';
import { TEXT } from '../src/shared/text';
import { installFakeDom, type FakeEl } from './helpers/fake-dom';
import { loopHost, settle } from './helpers/loop-host';

const T = TEXT.model.form.card;
const AT: api.Vec3 = [20, 0, 0];
const shape = (at: api.Vec3): api.Edit => addEdit('box', addDefaults('box'), at);
const plain = (type: 'Hull' | 'Mesh', x: number): api.Edit => api.addPartOfType(type, { faces: api.box([x - 1, 0, 0], [x + 1, 4, 2]) });

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => void (dom = installFakeDom()));
afterEach(() => dom.restore());

async function open(edit: api.Edit, symmetryAt?: number) {
  const host = await loopHost(api.saveDesign(api.newDesign('spacecraft', 'Ship')));
  await host.edit('add', [edit]);
  await settle();
  const { id } = host.design.parts.at(-1)!;
  if (symmetryAt !== undefined) await host.companionEdit(api.setLiveSymmetry(id, { axis: 'x', at: symmetryAt, keep: 'positive' }));
  await settle();
  const said: string[] = [];
  const row = new BothSidesRow({ session: { host }, status: (s: string) => void said.push(s) } as never);
  row.show([id]);
  const root = row.element as unknown as FakeEl;
  const box = root.querySelector('input')!;
  return {
    host, id, row, root, box, said, ids: () => host.design.parts.map((p) => p.id),
    span: (part: number): number[] => [ownBox(host.design, part)!.min[0]!, ownBox(host.design, part)!.max[0]!].map((v) => +v.toFixed(4)),
    tick: async (on: boolean): Promise<void> => {
      box.checked = on;
      box.fire('change');
      await settle();
      row.show([id]);
    },
  };
}

describe('Both Sides under Item', () => {
  for (const [what, edit] of [['a new shape', shape(AT)], ['a plain Hull part', plain('Hull', 20)], ['a plain Mesh part', plain('Mesh', 20)], ['a form', api.addForm(newShape('block', 'y', AT))]] as const) {
    it(`puts ${what} on the other side and takes it away again, one step each`, async () => {
      const t = await open(edit);
      expect([t.root.hidden, t.box.checked, t.box.disabled]).toEqual([false, false, false]);
      await t.tick(true);
      const other = acrossOf(t.host.companion, t.id)!;
      expect([t.box.checked, t.host.undoLabel, t.ids()]).toEqual([true, TEXT.model.form.label.bothSides, [t.id, other]]);
      expect(t.span(other)).toEqual(t.span(t.id).map((x) => -x).reverse());
      await t.tick(false);
      expect([t.box.checked, t.ids()]).toEqual([false, [t.id]]);
      await t.host.undo();
      await t.host.undo();
      await settle();
      expect(t.ids()).toEqual([t.id]);
    });
  }

  it('turns off the Symmetry a new shape has about its own middle, in the same step, and the image follows a one-sided change', async () => {
    const t = await open(shape(AT), AT[0]);
    expect(Object.keys(t.host.companion.symmetry)).toEqual([String(t.id)]);
    await t.tick(true);
    expect(t.host.companion.symmetry).toEqual({});
    const [, out] = t.span(t.id);
    const corner = api.meshTopology(api.shownFaces(t.host.design, t.id)!.faces).points.find((p) => Math.abs(p[0] - out!) < 1e-3)!;
    await t.host.edit('pull', api.handEdits([api.moveElements(t.id, { points: [corner] }, api.translation([2, 0, 0]))], t.host.companion));
    await settle();
    const [inner, outer] = t.span(t.id);
    expect(+(outer! - out!).toFixed(3)).toBe(2);
    expect(t.span(acrossOf(t.host.companion, t.id)!)).toEqual([-outer!, -inner!]);
    await t.host.undo();
    await t.host.undo();
    await settle();
    expect([Object.keys(t.host.companion.symmetry), t.ids()]).toEqual([[String(t.id)], [t.id]]);
  });

  it('is gray with its reason for a part over the middle', async () => {
    const t = await open(plain('Hull', 0));
    expect([t.box.disabled, t.root.querySelector('.icheck')!.title]).toEqual([true, T.overMiddle]);
  });

  it('is there for one Hull or Mesh part alone', async () => {
    const t = await open(plain('Hull', 20));
    t.row.show([]);
    expect(t.root.hidden).toBe(true);
    await t.host.edit('two', [plain('Hull', 40), api.addPartOfType('Decal', { faces: api.box([19, 0, 3], [21, 4, 3.1]) })]);
    await settle();
    const [a, b, decal] = t.ids();
    for (const [ids, hidden] of [[[a!, b!], true], [[decal!], true], [[b!], false]] as const) {
      t.row.show(ids);
      expect(t.root.hidden).toBe(hidden);
    }
  });

  it('moving one moves the other, in the step and while it is dragged', async () => {
    const t = await open(plain('Mesh', 20));
    await t.tick(true);
    const other = acrossOf(t.host.companion, t.id)!;
    const drawn = new Map<number, api.Mat4>();
    const scene = { setPreview: (ids: readonly number[], m: api.Mat4 | ((id: number) => api.Mat4) | null) => ids.forEach((id) => (m ? drawn.set(id, typeof m === 'function' ? m(id) : m) : drawn.delete(id))) } as never;
    const by = api.translation([3, 5, 1]);
    const session = (ids: readonly number[]): never => ({ previewIds: ids, matrix: () => by, matrixOf: () => by }) as never;
    showMoved(scene, t.host.design, session([t.id]), t.host.companion);
    expect([...drawn.keys()]).toEqual([t.id, other]);
    expect(api.applyPoint(drawn.get(other)!, [0, 0, 0])).toEqual([-3, 5, 1]);
    dropMoved(scene, [t.id]);
    expect(drawn.size).toBe(0);
    // Both picked go as they are dragged.
    showMoved(scene, t.host.design, session([t.id, other]), t.host.companion);
    expect(drawn.get(other)).toEqual(by);
    await t.host.edit('Move', [api.transformParts([t.id], by)]);
    await settle();
    expect([t.span(t.id), t.span(other)]).toEqual([[22, 24], [-24, -22]]);
    await t.host.undo();
    await settle();
    expect([t.span(t.id), t.span(other)]).toEqual([[19, 21], [-21, -19]]);
  });
});
