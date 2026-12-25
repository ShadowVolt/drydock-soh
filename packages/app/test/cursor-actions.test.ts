// SPDX-License-Identifier: MIT
// The 3D cursor's actions (renderer/actions/cursor-actions.ts): Shift+right-click, Shift+C and the Snap menu. A cursor
// move adds no edit; Selection to Cursor is one step, and in edit mode it relights the faces it moves.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { cursorToGrid, pickMoveEdits, registerCursorActions, SNAP_ACTIONS, viewCursorDeps, type CursorDeps, type SnapEntry } from '../src/renderer/actions/cursor-actions';
import { ShipScene } from '../src/renderer/view/ship-scene';
import { CursorMark, followCursor } from '../src/renderer/view/cursor-mark';
import { TEXT } from '../src/shared/text';

/** A host that keeps its cursor and the edits it was sent. */
function fakeHost(cursor: api.Vec3 = [0, 0, 0]) {
  const h = {
    cursor,
    mark: 'm0',
    set: [] as api.Vec3[],
    edits: [] as { label: string; edits: readonly api.Edit[] }[],
    setCursor: async (at: api.Vec3) => {
      h.cursor = at;
      h.set.push(at);
      return true;
    },
    edit: async (label: string, edits: readonly api.Edit[]) => {
      h.edits.push({ label, edits });
      return { notes: [], warnings: [] };
    },
  };
  return h;
}

/** Deps over a fake host, with a selection center a test sets; the calls made are kept. */
function setup(o: { center?: api.Vec3 | null; movable?: { center: api.Vec3 | null; left: number }; cursor?: api.Vec3; land?: api.Vec3 | null } = {}) {
  const host = fakeHost(o.cursor);
  const said: string[] = [];
  const calls = { moves: [] as [string, api.Vec3][], framed: 0, menus: [] as { title: string; entries: readonly SnapEntry[] }[], ended: 0 };
  const sentinel = [api.transformParts([1], api.translation([0, 0, 0]))];
  const d: CursorDeps = {
    host: () => host as never,
    landAt: () => (o.land === undefined ? [1, 2, 3] : o.land),
    selected: () => (o.center === undefined || o.center === null ? 0 : 1),
    selectionCenter: () => (o.center === undefined ? null : o.center),
    movable: () => o.movable ?? { center: o.center ?? null, left: 0 },
    moveSelection: (mode, by) => {
      calls.moves.push([mode, by]);
      return sentinel;
    },
    moveEnded: () => void calls.ended++,
    gridFt: () => 1,
    frameAll: () => void calls.framed++,
    pickPlace: () => undefined,
    openMenu: (_at, title, entries) => void calls.menus.push({ title, entries }),
    status: (t) => void said.push(t),
  };
  const r = new ActionRegistry({ status: (t) => void said.push(t), busy: () => false });
  registerCursorActions(r, d);
  return { r, host, said, calls, sentinel };
}

const settle = () => new Promise((done) => setTimeout(done, 0));

describe('the 3D cursor', () => {
  it('cursorToGrid takes the nearest crossing on every axis, with no -0', () => {
    expect(cursorToGrid([1.2, -0.4, 2.6], 1)).toEqual([1, 0, 3]);
    expect(Object.is(cursorToGrid([1.2, -0.4, 2.6], 1)[1], 0)).toBe(true);
    expect(cursorToGrid([0.74, 0.76, 0], 0.5)).toEqual([0.5, 1, 0]);
  });

  it('Selection to Cursor moves the selection by cursor minus its center as one step; nothing selected is refused', async () => {
    const s = setup({ center: [1, 1, 0], cursor: [4, 5, 0] });
    expect(s.r.run('selection.toCursor', 'object')).toBe(true);
    await settle();
    expect(s.calls.moves).toEqual([['object', [3, 4, 0]]]);
    expect(s.host.edits).toEqual([{ label: TEXT.cursor.selectionToCursor, edits: s.sentinel }]);
    expect(s.host.set).toEqual([]);
    expect(s.calls.ended).toBe(1);
    // Already on the cursor: no step.
    const there = setup({ center: [4, 5, 0], cursor: [4, 5, 0] });
    there.r.run('selection.toCursor', 'object');
    await settle();
    expect(there.host.edits).toEqual([]);
    // Nothing selected: refused with the menu's reason, in each mode its own.
    const none = setup({ center: null });
    expect(none.r.run('selection.toCursor', 'object')).toBe(false);
    expect(none.said).toEqual([TEXT.menu.needsParts]);
    expect(none.r.run('selection.toCursor', 'edit')).toBe(false);
    expect(none.said[1]).toBe(TEXT.edit.nothingPicked);
    expect(none.host.edits).toEqual([]);
  });

  it('Shift+C puts the cursor at the origin and frames all; the cursor moves add no edit', async () => {
    const s = setup({ cursor: [7, 8, 9] });
    expect(s.r.run('view.cursorCenterFrame', 'object')).toBe(true);
    await settle();
    expect(s.host.set).toEqual([[0, 0, 0]]);
    expect(s.calls.framed).toBe(1);
    // Shift+right-click: the cursor goes where the press lands, at the press.
    expect(s.r.run('cursor.place', 'edit', [10, 20])).toBe(true);
    await settle();
    expect(s.host.set).toEqual([[0, 0, 0], [1, 2, 3]]);
    expect(s.host.edits).toEqual([]);
    // Nowhere to land: the status bar says so and the cursor stays.
    const lost = setup({ land: null });
    lost.r.run('cursor.place', 'object', [10, 20]);
    expect(lost.said).toEqual([TEXT.cursor.nowhere]);
    expect(lost.host.set).toEqual([]);
  });

  it('Cursor to Selected, to Origin and to Grid call setCursor only', async () => {
    const s = setup({ center: [2, 3, 4], cursor: [1.4, -0.2, 5.6] });
    s.r.run('cursor.toGrid', 'object');
    await settle();
    s.r.run('cursor.toSelected', 'object');
    await settle();
    s.r.run('cursor.toOrigin', 'edit');
    await settle();
    expect(s.host.set).toEqual([[1, 0, 6], [2, 3, 4], [0, 0, 0]]);
    expect(s.host.edits).toEqual([]);
    expect(s.calls.moves).toEqual([]);
    // With nothing selected, Cursor to Selected is grayed with the reason; the others are not.
    const none = setup({ center: null });
    expect(none.r.available('cursor.toSelected', 'object')).toBe(TEXT.menu.needsParts);
    expect(none.r.available('cursor.toOrigin', 'object')).toBe(true);
  });

  it('a part that cannot be moved, alone: Cursor to Selected takes its center; Selection to Cursor is offered and says the parts cannot be moved', async () => {
    // A part can be selected and not movable (core's canTransform): the menus offer both entries, as the actions do.
    const s = setup({ center: [5, 6, 7], movable: { center: null, left: 1 }, cursor: [0, 0, 0] });
    expect(s.r.available('cursor.toSelected', 'object')).toBe(true);
    expect(s.r.available('selection.toCursor', 'object')).toBe(true);
    s.r.run('cursor.toSelected', 'object');
    await settle();
    expect(s.host.set).toEqual([[5, 6, 7]]);
    expect(s.r.run('selection.toCursor', 'object')).toBe(true);
    await settle();
    expect(s.said).toEqual([TEXT.cursor.cantMoveSelected]);
    expect(s.said[0]).not.toBe(TEXT.menu.needsParts);
    expect(s.host.edits).toEqual([]);
    expect(s.calls.moves).toEqual([]);
  });

  it('a hull and a part that cannot be moved: Selection to Cursor moves the hull by the cursor minus its own center, one step, and says the other stayed', async () => {
    const s = setup({ center: [3, 3, 3], movable: { center: [1, 1, 0], left: 1 }, cursor: [4, 5, 0] });
    s.r.run('selection.toCursor', 'object');
    await settle();
    expect(s.calls.moves).toEqual([['object', [3, 4, 0]]]);
    expect(s.host.edits).toEqual([{ label: TEXT.cursor.selectionToCursor, edits: s.sentinel }]);
    expect(s.said).toEqual([TEXT.cursor.someStayed(1)]);
    // Cursor to Selected takes every selected part's center, the other one's included.
    s.r.run('cursor.toSelected', 'object');
    await settle();
    expect(s.host.set).toEqual([[3, 3, 3]]);
  });

  it("the view's side reads a real turret: it counts for Cursor to Selected and moves with Selection to Cursor", () => {
    const d = api.applyEdits(api.newDesign('spacecraft', 'T'), [
      api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [2, 2, 2]) }),
      api.addPartOfType('Turret', { faces: api.box([10, 0, 0], [12, 2, 2]) }),
    ]).design;
    const scene = new ShipScene({ texture: () => null, clear: () => {} });
    scene.load(d);
    let ids = [2];
    const view = { selection: { get ids() { return ids; }, get moving() { return ids; } }, scene, edit: { selection: null } } as never;
    const deps = viewCursorDeps(view, { host: () => ({ design: d }) as never, run: () => undefined, status: () => undefined, gridFt: () => 1 });
    // The turret alone.
    expect(deps.selected('object')).toBe(1);
    expect(deps.selectionCenter('object')).toEqual([11, 1, 1]);
    expect(deps.movable('object')).toEqual({ center: [11, 1, 1], left: 0 });
    expect(deps.moveSelection('object', [1, 0, 0])).toEqual([api.transformParts([2], api.translation([1, 0, 0]))]);
    // The hull with it: the box of both, for the cursor and for the move.
    ids = [1, 2];
    expect(deps.selectionCenter('object')).toEqual([6, 1, 1]);
    expect(deps.movable('object')).toEqual({ center: [6, 1, 1], left: 0 });
    expect(deps.moveSelection('object', [1, 0, 0])).toEqual([api.transformParts([1, 2], api.translation([1, 0, 0]))]);
    // An id the design doesn't hold can't move. Alone, nothing moves; beside the hull, the hull moves and one stays.
    ids = [99];
    expect(deps.selected('object')).toBe(1);
    expect(deps.movable('object')).toEqual({ center: null, left: 1 });
    expect(deps.moveSelection('object', [1, 0, 0])).toBeNull();
    ids = [1, 99];
    expect(deps.movable('object')).toEqual({ center: [1, 1, 1], left: 1 });
    expect(deps.moveSelection('object', [1, 0, 0])).toEqual([api.transformParts([1], api.translation([1, 0, 0]))]);
  });

  it('Shift+S opens the Snap menu with its four entries, grayed with the reason', () => {
    const none = setup({ center: null });
    none.r.run('snap.menu', 'edit');
    expect(none.calls.menus).toHaveLength(1);
    expect(none.calls.menus[0]!.title).toBe(TEXT.cursor.snap);
    expect(none.calls.menus[0]!.entries.map((e) => [e.id, e.enabled, e.why])).toEqual([
      [SNAP_ACTIONS[0], false, TEXT.edit.nothingPicked],
      [SNAP_ACTIONS[1], true, undefined],
      [SNAP_ACTIONS[2], true, undefined],
      [SNAP_ACTIONS[3], false, TEXT.edit.nothingPicked],
    ]);
  });

  it('Selection to Cursor in edit mode moves the pick and leaves no stale normals', () => {
    const d = api.applyEdits(api.newDesign('spacecraft', 'T'), [api.addPartOfType('Hull', { faces: api.box([-1, -1, -1], [1, 1, 1]) })]).design;
    const id = d.parts[0]!.id;
    // The box's top face picked (its four corners), the cursor 2 ft above its center.
    const top: api.Vec3[] = [[-1, -1, 1], [1, -1, 1], [1, 1, 1], [-1, 1, 1]];
    const edits = pickMoveEdits(id, { points: top }, [0, 0, 2], {}, 'keep');
    const after = api.applyEdits(d, edits).design;
    const part = api.getPart(after, id)!;
    const faces = part.faces as readonly api.Face[];
    expect(api.staleNormalCorners(faces)).toBe(0);
    // The top went up 2 ft: the box now reaches z 3.
    expect(Math.max(...faces.flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos[2]))))).toBeCloseTo(3, 9);
  });

  it('the mark follows the cursor of the design open, and every design opened after', () => {
    const mark = new CursorMark();
    const hosts = [fakeHost([1, 2, 3]), fakeHost([4, 5, 6])].map((h) => {
      const fns = new Set<() => void>();
      return Object.assign(h, { onCursor: (fn: () => void) => (fns.add(fn), () => void fns.delete(fn)), tellCursor: () => fns.forEach((f) => f()) });
    });
    let open = 0;
    const stateFns = new Set<() => void>();
    const session = { get host() { return hosts[open] as never; }, onState: (fn: () => void) => (stateFns.add(fn), () => void stateFns.delete(fn)) };
    const shown: api.Vec3[] = [];
    followCursor(session, mark, (at) => void shown.push(at));
    expect(mark.object.position.toArray()).toEqual([1, 2, 3]);
    hosts[0]!.cursor = [0, 0, 1];
    hosts[0]!.tellCursor();
    expect(mark.object.position.toArray()).toEqual([0, 0, 1]);
    open = 1;
    stateFns.forEach((f) => f());
    expect(mark.object.position.toArray()).toEqual([4, 5, 6]);
    // The first design's cursor moves no more reach the mark.
    hosts[0]!.tellCursor();
    expect(shown).toEqual([[1, 2, 3], [0, 0, 1], [4, 5, 6]]);
    // Sized to its pixels where it stands.
    mark.fit(() => 0.25);
    expect(mark.object.scale.x).toBe(0.25);
    mark.dispose();
  });
});
