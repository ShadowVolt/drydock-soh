// SPDX-License-Identifier: MIT
// Edit › Repeat Last (Shift+R, renderer/actions/repeat.ts): the last repeatable action runs again through the registry,
// or the last confirmed move, turn or resize of parts goes again on the parts selected now, about the pivot now.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { forgetRepeats, noteTransform, registerRepeatActions, repeatEdits, repeatMatrix, type LastTransform, type RepeatDeps } from '../src/renderer/actions/repeat';
import { TransformSession } from '../src/renderer/view/transform';
import { TEXT } from '../src/shared/text';

const close = (a: readonly number[], b: readonly number[]): void => a.forEach((v, i) => expect(v).toBeCloseTo(b[i]!, 9));

/** Two Hull parts, 1 and 2, side by side. */
const TWO = api.applyEdits(api.newDesign('spacecraft', 'R'), [
  api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [2, 2, 2]) }),
  api.addPartOfType('Hull', { faces: api.box([5, 0, 0], [7, 2, 2]) }),
]).design;

/** A turn of 90° about z, as a confirmed session's matrix before the pivot. */
const TURN: LastTransform = { mode: 'rotate', core: api.rotation([0, 0, 1], 90) };

/** Repeat's deps over a host that records each step, in `mode`, with `ids` selected and the pivot at their median. */
function deps(o: { mode?: 'object' | 'edit'; ids?: readonly number[]; last?: LastTransform | null; each?: Map<number, api.Vec3> } = {}) {
  const said: string[] = [];
  const steps: { label: string; edits: readonly api.Edit[] }[] = [];
  const d: RepeatDeps = {
    mode: () => o.mode ?? 'object',
    lastTransform: () => o.last ?? null,
    host: () => ({ design: TWO, edit: async (label: string, edits: readonly api.Edit[]) => (steps.push({ label, edits }), null) }) as never,
    selected: () => o.ids ?? [1, 2],
    plan: () => ({ center: [1, 0, 0], each: o.each ?? null }),
    status: (t) => void said.push(t),
  };
  return { d, said, steps };
}

describe('Repeat Last (plan E2 Task 15)', () => {
  it('repeatMatrix turns about the new pivot and moves by the same offset', () => {
    expect(repeatMatrix({ mode: 'move', core: api.translation([1, 0, 0]) }, [9, 9, 9])).toEqual(api.translation([1, 0, 0]));
    // rotate 90 about z, pivot [1, 0, 0]: [2, 0, 0] → [1, 1, 0]
    close(api.applyPoint(repeatMatrix(TURN, [1, 0, 0]), [2, 0, 0]), [1, 1, 0]);
    // a resize by 2 about 5 takes 6 to 7
    close(api.applyPoint(repeatMatrix({ mode: 'scale', core: api.scaling([2, 2, 2]) }, [5, 0, 0]), [6, 0, 0]), [7, 0, 0]);
  });

  it("a confirmed session's note keeps its mode and its matrix before the pivot, and comes after the last action", () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    r.register('object.duplicate', { repeatable: true, run: () => undefined }, 'object');
    r.run('object.duplicate', 'object');
    const s = new TransformSession({ mode: 'move', ids: [1], pivot: [3, 3, 3], viewRight: [1, 0, 0], viewUp: [0, 0, 1], viewToward: [0, -1, 0], ftPerPx: 0.1, pivotPx: [100, 100], startPx: [150, 100], units: 'ft', snapFt: 1 });
    expect(noteTransform(s, r)).toBeNull(); // it moved nothing: Shift+R keeps the duplicate
    expect(r.lastRepeatable).toBe('object.duplicate');
    s.pointer([170, 100], { ctrl: false, shift: false });
    const t = noteTransform(s, r)!;
    expect(t.mode).toBe('move');
    expect(t.core).toEqual(s.matrix());
    expect(r.lastRepeatable).toBeNull();
  });

  it('Shift+R with nothing done yet says so; after a repeatable action it runs that action again, through its again', () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    const { d, said, steps } = deps({ last: TURN });
    let mode: 'object' | 'edit' = 'object';
    registerRepeatActions(r, { ...d, mode: () => mode, lastTransform: () => null });
    r.run('repeat.last', 'object');
    expect(said).toEqual([TEXT.repeat.nothing]);
    const runs: string[] = [];
    r.register('object.paste', { repeatable: true, run: () => void runs.push('run') }, 'object');
    r.register('mesh.separate', { repeatable: true, run: () => void runs.push('menu'), again: () => void runs.push('again') }, 'edit');
    r.run('object.paste', 'object');
    r.run('repeat.last', 'object');
    expect(runs).toEqual(['run', 'run']);
    mode = 'edit';
    r.run('mesh.separate', 'edit');
    r.run('repeat.last', 'edit');
    expect(runs).toEqual(['run', 'run', 'menu', 'again']);
    expect(steps).toEqual([]);
    // Repeat Last itself is never what repeats.
    expect(r.lastRepeatable).toBe('mesh.separate');
  });

  it("an action of the other mode isn't run: the status bar names it", () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    const runs: string[] = [];
    r.register('object.paste', { repeatable: true, run: () => void runs.push('paste') }, 'object');
    r.run('object.paste', 'object');
    const { d, said } = deps({ mode: 'edit' });
    registerRepeatActions(r, d);
    r.run('repeat.last', 'edit');
    expect(runs).toEqual(['paste']);
    expect(said).toEqual([TEXT.repeat.otherMode(TEXT.actions['object.paste'])]);
  });

  it('the last move, turn or resize goes again on the parts selected now about the pivot now, as one step named as the first', async () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    const { d, steps } = deps({ last: TURN });
    registerRepeatActions(r, d);
    r.run('repeat.last', 'object');
    await Promise.resolve();
    expect(steps).toEqual([{ label: TEXT.transform.rotate, edits: [api.transformParts([1, 2], repeatMatrix(TURN, [1, 0, 0]))] }]);
  });

  it('with Individual Origins each part turns about its own pivot, still one step', () => {
    const each = new Map<number, api.Vec3>([[1, [1, 1, 1]], [2, [6, 1, 1]]]);
    expect(repeatEdits(TURN, [1, 2], { center: [3, 1, 1], each })).toEqual([
      api.withLinked([], [api.transformParts([1], repeatMatrix(TURN, [1, 1, 1])), api.transformParts([2], repeatMatrix(TURN, [6, 1, 1]))]),
    ]);
  });

  it("a move in edit mode, nothing selected, or no part that can move: no step, and the status bar says why", async () => {
    for (const [o, line] of [
      [{ mode: 'edit' as const }, TEXT.repeat.partsOnly],
      [{ ids: [] }, TEXT.menu.needsParts],
    ] as const) {
      const r = new ActionRegistry({ status: () => undefined, busy: () => false });
      const { d, said, steps } = deps({ ...o, last: TURN });
      registerRepeatActions(r, d);
      r.run('repeat.last', o.mode ?? 'object');
      await Promise.resolve();
      expect(steps).toEqual([]);
      expect(said).toEqual([line]);
    }
    // With only a part the design no longer holds selected, nothing can move (movableIds), so nothing to repeat on.
    const empty = api.newDesign('spacecraft', 'R');
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    const { d, said, steps } = deps({ ids: [1], last: TURN });
    registerRepeatActions(r, { ...d, host: () => ({ design: empty, edit: async () => null }) as never });
    r.run('repeat.last', 'object');
    expect(steps).toEqual([]);
    expect(said).toEqual([TEXT.repeat.cantMove]);
  });

  it('parts with no box to turn about: no step, and the status bar says why', async () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    const { d, said, steps } = deps({ last: TURN });
    registerRepeatActions(r, { ...d, plan: () => null });
    r.run('repeat.last', 'object');
    await Promise.resolve();
    expect(steps).toEqual([]);
    expect(said).toEqual([TEXT.repeat.cantMove]);
  });

  it('another design in the window forgets what came last, as Blender does on loading a file', () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    r.register('object.paste', { repeatable: true, run: () => undefined }, 'object');
    r.run('object.paste', 'object');
    const view: { lastTransform: LastTransform | null } = { lastTransform: TURN };
    forgetRepeats(r, view);
    expect(r.lastRepeatable).toBeNull();
    expect(view.lastTransform).toBeNull();
  });
});
